//! Cards and rows that show a collection, Flow and its moods, or a queued track.

use super::art::cover;
use super::menu::queue_menu;
use super::named::{all_said, button_named, choice_named};
use super::text::{artist_links, text_left};
use crate::model::{ArtistRef, GENRE_FLOW, Item, Track};
use crate::ui::covers::Covers;
use crate::ui::format::mmss;
use crate::ui::state::{Coll, PlayMode};
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, metrics, radius, typography as ty};
use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};

/// What the listener did with a card.
pub enum CardClick {
    None,
    Open,
    Play(PlayMode),
}

/// Home card: artwork (round for artists), title, subtitle; a play button on hover
/// and a right-click queue menu.
pub fn card(ui: &mut Ui, covers: &mut Covers, coll: &Coll) -> CardClick {
    let w = metrics::HOME_CARD;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w + metrics::CARD_TEXT), Sense::click());
    button_named(&resp, &all_said(&[&coll.title, &coll.subtitle]));
    let art = Rect::from_min_size(rect.min, Vec2::splat(w));
    let corner = if coll.round() { (w / 2.0) as u8 } else { radius::CARD };
    cover(ui, covers, coll.picture.as_ref(), metrics::HOME_CARD_PX, art, corner);
    let mut click = if resp.clicked() { CardClick::Open } else { CardClick::None };
    if resp.hovered() {
        ui.painter().rect_filled(art, CornerRadius::same(corner), colors().veil);
        let knob = pos2(art.right() - 28.0, art.bottom() - 28.0);
        let over_knob = resp.hover_pos().is_some_and(|p| p.distance(knob) < 22.0);
        play_knob(ui, knob, if over_knob { 22.0 } else { 20.0 });
        if resp.clicked() && over_knob {
            click = CardClick::Play(PlayMode::Now);
        }
    }
    if let Some(mode) = queue_menu(&resp) {
        click = CardClick::Play(mode);
    }
    text_left(ui.painter(), pos2(rect.left(), art.bottom() + 15.0), &coll.title, ty::ITEM.strong(), colors().text, w);
    text_left(ui.painter(), pos2(rect.left(), art.bottom() + 34.0), &coll.subtitle, ty::SMALL, colors().dim, w);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    click
}

/// A channel's card (a genre, a mood, the charts): its picture and name, opening
/// its page; nothing to play from it directly. Returns whether it was clicked.
pub fn channel_card(ui: &mut Ui, covers: &mut Covers, item: &Item) -> bool {
    let w = metrics::HOME_CARD;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, w + metrics::CARD_TEXT), Sense::click());
    button_named(&resp, &item.title);
    let art = Rect::from_min_size(rect.min, Vec2::splat(w));
    cover(ui, covers, item.picture.as_ref(), metrics::HOME_CARD_PX, art, radius::CARD);
    if resp.hovered() {
        ui.painter().rect_filled(art, CornerRadius::same(radius::CARD), colors().veil);
        // Inside the artwork: outside it, a scrolling row clips the first card's edge.
        ui.painter().rect_stroke(art, CornerRadius::same(radius::CARD), egui::Stroke::new(1.5, colors().accent), egui::StrokeKind::Inside);
    }
    text_left(ui.painter(), pos2(rect.left(), art.bottom() + 15.0), &item.title, ty::ITEM.strong(), colors().text, w);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// Lime play button drawn over artwork; `half` is half its side.
pub fn play_knob(ui: &Ui, center: egui::Pos2, half: f32) {
    let p = colors();
    ui.painter().rect_filled(Rect::from_center_size(center, Vec2::splat(half * 2.0)), CornerRadius::same(radius::CONTROL), p.accent_fill);
    icons::paint(ui.painter(), Rect::from_center_size(center, Vec2::splat(half * 0.75)), Icon::Play, p.on_accent);
}

/// Height of [`flow_panel`] and [`now_playing_card`].
pub const FLOW_PANEL: f32 = 152.0;
/// A mood's chip on it: its height, the room around its name and the gap to the next.
const CHIP_HEIGHT: f32 = 28.0;
const CHIP_PADDING: f32 = 20.0;
const CHIP_GAP: f32 = 4.0;

/// The Flow panel: title, a lime play button for plain Flow and the moods as a
/// segmented row (`moods` are (id, label); the playing one is lit). Deezer's genre
/// Flows ([`GENRE_FLOW`]) get their own row, picked with *moods / genres* next to
/// the title. Returns the Flow to play when one was picked: plain (None) or tuned
/// to a mood or genre. With `radio`, it's a music server's Radio and the moods are
/// genres.
pub fn flow_panel(ui: &mut Ui, moods: &[(&str, &str)], playing: Option<&str>, radio: bool) -> Option<Option<String>> {
    let (line, name) = if radio { ("radio · endless, from your library", "Radio") } else { ("flow · endless, just for you", "Flow") };
    let p = colors();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FLOW_PANEL), Sense::hover());
    let painter = ui.painter_at(rect);
    let corner = CornerRadius::same(radius::PANEL);
    painter.rect_filled(rect, corner, p.surface);
    painter.rect_stroke(rect, corner, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    let left = rect.left() + 20.0;
    text_left(&painter, pos2(left, rect.top() + 26.0), line, ty::META, p.dim, rect.width() - 100.0);
    let mut pick = None;
    let title_end = text_left(&painter, pos2(left, rect.top() + 62.0), name, ty::HERO_SMALL, p.text, 200.0).right();

    let (genres, moods): (Vec<_>, Vec<_>) = moods.iter().copied().partition(|(id, _)| !radio && id.starts_with(GENRE_FLOW));
    let tab_id = ui.scope_id().with("flow-tab");
    let on_genres = ui.data(|d| d.get_temp::<bool>(tab_id)).unwrap_or_else(|| playing.is_some_and(|m| m.starts_with(GENRE_FLOW)));
    let mut x = title_end + 22.0;
    let on_genres = if genres.is_empty() || moods.is_empty() {
        !genres.is_empty()
    } else {
        let mut chosen = on_genres;
        for (label, is_genres) in [("moods", false), ("genres", true)] {
            let font = ty::META.font();
            let size = painter.layout_no_wrap(label.into(), font.clone(), p.text).size();
            let tab = Rect::from_min_size(pos2(x - 4.0, rect.top() + 50.0), vec2(size.x + 8.0, 28.0));
            let resp = ui.interact(tab, ui.scope_id().with(("flow-tab", label)), Sense::click());
            let on = chosen == is_genres;
            choice_named(&resp, label, on);
            let color = if on || resp.hovered() { p.text } else { p.dim };
            painter.text(pos2(x, tab.center().y), Align2::LEFT_CENTER, label, font, color);
            if on {
                let line = Rect::from_min_size(pos2(x, tab.center().y + size.y / 2.0 + 3.0), vec2(size.x, 2.0));
                painter.rect_filled(line, CornerRadius::same(radius::BAR), p.accent);
            }
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                chosen = is_genres;
                ui.data_mut(|d| d.insert_temp(tab_id, is_genres));
            }
            x += size.x + 18.0;
        }
        chosen
    };
    let moods = if on_genres { genres } else { moods };

    let play = Rect::from_min_size(pos2(rect.right() - 68.0, rect.top() + 20.0), Vec2::splat(48.0));
    // Between the title and the play button, over the moods.
    let bars = Rect::from_min_max(pos2(rect.center().x.max(x), rect.top() + 16.0), pos2(play.left() - 12.0, rect.bottom() - 64.0));
    sound_bars(&painter, bars);
    let resp = ui.interact(play, ui.scope_id().with("flow-play"), Sense::click());
    button_named(&resp, &format!("Play {name}"));
    let resp = resp.on_hover_text(format!("Play {name}"));
    let fill = if resp.hovered() { p.accent_hover() } else { p.accent_fill };
    painter.rect_filled(play, CornerRadius::same(radius::CONTROL), fill);
    icons::paint(&painter, Rect::from_center_size(play.center(), Vec2::splat(20.0)), Icon::Play, p.on_accent);
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        pick = Some(None);
    }

    // Moods: chips in a tray along the bottom, which scrolls when they don't all fit.
    if moods.is_empty() {
        return pick;
    }
    let chips: Vec<_> = moods
        .iter()
        .map(|&(id, label)| (id, painter.layout_no_wrap(label.to_lowercase(), ty::META.font(), egui::Color32::PLACEHOLDER)))
        .collect();
    let wanted = chips.iter().map(|(_, label)| label.size().x + CHIP_PADDING + CHIP_GAP).sum::<f32>() - CHIP_GAP + 6.0;
    let size = vec2(wanted.min(rect.width() - 40.0), CHIP_HEIGHT + 6.0);
    let tray = Rect::from_min_size(pos2(left, rect.bottom() - 20.0 - size.y), size);
    painter.rect_filled(tray, CornerRadius::same(radius::CONTROL), p.bg);
    painter.rect_stroke(tray, CornerRadius::same(radius::CONTROL), egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    // Its own Ui, for the panel to keep its height in the page's layout.
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(tray.shrink(3.0)));
    super::sideways(&mut row, ("flow-moods", on_genres), 24.0, CHIP_HEIGHT / 2.0, |ui| {
        ui.spacing_mut().item_spacing.x = CHIP_GAP;
        for (id, label) in chips {
            let (chip, resp) = ui.allocate_exact_size(vec2(label.size().x + CHIP_PADDING, CHIP_HEIGHT), Sense::click());
            let on = playing == Some(id);
            choice_named(&resp, label.text(), on);
            let (bg, fg) = match (on, resp.hovered()) {
                (true, _) => (Some(p.accent_fill), p.on_accent),
                (false, true) => (Some(p.raised), p.text),
                (false, false) => (None, p.dim),
            };
            if let Some(bg) = bg {
                ui.painter().rect_filled(chip, CornerRadius::same(radius::SEGMENT), bg);
            }
            ui.painter().galley(chip.center() - label.size() / 2.0, label, fg);
            if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                pick = Some(Some(id.to_string()));
            }
        }
    });
    pick
}

/// Faint lime bars, like a still of a level meter, on the Flow panel.
fn sound_bars(painter: &egui::Painter, area: Rect) {
    let lime = colors().accent;
    let mut x = area.left() + 24.0;
    let mut i = 0.0_f32;
    while x < area.right() - 8.0 {
        let level = (0.5 + 0.5 * (i * 0.55).sin() * (i * 0.17).cos()).abs();
        let h = area.height() * (0.2 + 0.8 * level);
        let bar = Rect::from_center_size(pos2(x, area.center().y), vec2(4.0, h));
        painter.rect_filled(bar, CornerRadius::ZERO, lime.gamma_multiply(0.08 + 0.18 * level));
        x += 12.0;
        i += 1.0;
    }
}

/// One track in the queue panel. Returns the artist whose name was clicked.
pub fn queue_row(ui: &Ui, covers: &mut Covers, rect: Rect, t: &Track, current: bool, show_time: bool) -> Option<ArtistRef> {
    let art = Rect::from_min_size(pos2(rect.left() + 6.0, rect.center().y - metrics::LIST_ART / 2.0), Vec2::splat(metrics::LIST_ART));
    cover(ui, covers, t.art.as_ref(), metrics::THUMB_PX, art, radius::THUMB);
    let x = art.right() + 12.0;
    let width = rect.right() - x - 52.0;
    let p = colors();
    let painter = ui.painter();
    text_left(painter, pos2(x, rect.center().y - super::TITLE_ABOVE), &t.title, ty::ITEM, if current { p.accent } else { p.text }, width);
    if show_time {
        painter.text(pos2(rect.right() - 8.0, rect.center().y), Align2::RIGHT_CENTER, mmss(t.duration as f64), ty::META.font(), p.dim);
    }
    let artist =
        artist_links(ui, pos2(x, rect.center().y + super::SUBTITLE_BELOW), &t.artists, &t.artist, ty::SMALL, p.dim, p.text, width).0;
    let text = Rect::from_min_max(pos2(x, rect.top()), pos2(x + width, rect.bottom()));
    super::track_details(ui, text, ui.scope_id().with(("track-details", rect.min.x.to_bits(), rect.min.y.to_bits())), t);
    artist
}
