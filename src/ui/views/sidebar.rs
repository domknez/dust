//! Sidebar: wordmark, navigation, the playlist list and the account card.

use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::shortcuts;
use crate::ui::state::{Coll, CollSource, View};
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, metrics, radius, typography as ty};
use crate::ui::switches::Page;
use crate::ui::titlebar;
use crate::ui::widgets::{self, text_left};
use eframe::egui::{self, Align2, CornerRadius, Key, Rect, Sense, Ui, Vec2, pos2, vec2};

/// Height kept free below the playlist list for the account card.
const FOOTER: f32 = 56.0;
/// Height of the fade between the playlist list and the account card.
const FADE: f32 = 28.0;

/// Space between the playlists and dust's own pages.
const DUST_GAP: f32 = 10.0;
/// A group caption's row and the space under it (with the gaps between them).
const CAPTION_HEIGHT: f32 = 18.0 + 6.0 + 4.0 + 6.0;

/// A group's name over its pages, as the playlists' caption is drawn.
fn group_caption(ui: &mut Ui, caption: &str) {
    if caption.is_empty() {
        return;
    }
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
    text_left(ui.painter(), pos2(row.left() + 10.0, row.center().y), caption, ty::OVERLINE, colors().dim, row.width() - 20.0);
    ui.add_space(4.0);
}
impl App {
    pub(in crate::ui) fn sidebar(&mut self, ui: &mut Ui, acts: &mut Actions) {
        if cfg!(target_os = "macos") {
            // In the title bar, right of the window buttons.
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), metrics::TOP_INSET), Sense::hover());
            widgets::wordmark(ui.painter(), pos2(bar.right() - 6.0, bar.top() + 16.0), Align2::RIGHT_CENTER, ty::WORDMARK);
            ui.add_space(6.0);
        } else if titlebar::OWN {
            // In the title bar, whose buttons are on the other side.
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), metrics::TOP_INSET), Sense::hover());
            widgets::wordmark(ui.painter(), pos2(bar.left() + 10.0, bar.top() + 18.0), Align2::LEFT_CENTER, ty::WORDMARK);
            ui.add_space(6.0);
        } else {
            ui.add_space(metrics::TOP_INSET);
            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
            widgets::wordmark(ui.painter(), pos2(row.left() + 10.0, row.center().y), Align2::LEFT_CENTER, ty::WORDMARK);
            ui.add_space(18.0);
        }
        self.source_part(ui, acts);
        self.dust_pages(ui, acts);
        self.update_button(ui, acts);
        self.account_card(ui, acts);
    }

    /// The source's pages under its name, its playlists after them (see
    /// [`App::playlist_list`]).
    fn navigation(&self, ui: &mut Ui, acts: &mut Actions) {
        let source = self.client.as_ref().map_or_else(String::new, |c| c.id().name.to_uppercase());
        group_caption(ui, &source);
        ui.spacing_mut().item_spacing.y = 1.0;
        if widgets::sidebar_item(ui, "Home", Some(&shortcuts::label(&shortcuts::page(Key::Num1))), self.browse.view == View::Home).clicked()
        {
            acts.push(Action::Open(View::Home));
        }
        if widgets::sidebar_item(ui, "Search", Some(&shortcuts::label(&shortcuts::SEARCH)), self.browse.view == View::Search).clicked() {
            acts.push(Action::OpenSearch);
        }
        for page in self.pages_on().into_iter().filter(|p| !p.is_dusts()) {
            self.page_item(ui, page, acts);
        }
        ui.spacing_mut().item_spacing.y = 6.0;
        // "PLAYLISTS / n ›" folds the list away or brings it back; + makes a new,
        // empty playlist.
        ui.add_space(18.0);
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::hover());
        let caption = format!("PLAYLISTS / {}", self.library.playlists.len());
        let width = ui.painter().layout_no_wrap(caption.clone(), ty::OVERLINE.font(), colors().dim).size().x;
        let fold = Rect::from_min_max(row.min, pos2((row.left() + width + 34.0).min(row.right() - 28.0), row.bottom()));
        let fold = ui.interact(fold, ui.scope_id().with("fold-playlists"), Sense::click());
        widgets::button_named(&fold, "");
        let caption_color = if fold.hovered() { colors().text } else { colors().dim };
        text_left(ui.painter(), pos2(row.left() + 10.0, row.center().y), &caption, ty::OVERLINE, caption_color, row.width() - 40.0);
        let open = ui.ctx().animate_bool(ui.scope_id().with("playlists-open"), self.prefs.sidebar_playlists);
        disclosure(ui.painter(), pos2(row.left() + width + 22.0, row.center().y), 8.0, open, caption_color);
        let hint = if self.prefs.sidebar_playlists { "Hide playlists" } else { "Show playlists" };
        if fold.on_hover_text(hint).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            acts.push(Action::ToggleSidebarPlaylists);
        }
        let plus = Rect::from_center_size(pos2(row.right() - 12.0, row.center().y), Vec2::splat(22.0));
        let resp = ui.interact(plus, ui.scope_id().with("new-playlist"), Sense::click());
        widgets::button_named(&resp, "");
        let color = if resp.hovered() { colors().text } else { colors().faint };
        icons::paint(ui.painter(), Rect::from_center_size(plus.center(), Vec2::splat(12.0)), Icon::Plus, color);
        if resp.on_hover_text("New playlist").on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            acts.push(Action::NewPlaylist(Vec::new()));
        }
        ui.add_space(4.0);
    }

    fn playlist_list(&mut self, ui: &mut Ui, acts: &mut Actions) {
        let p = colors();
        if !self.prefs.sidebar_playlists {
            return;
        }
        {
            if self.library.playlists_load.is_loading() {
                ui.spinner();
            } else if let Some(e) = self.library.playlists_load.error() {
                // Loaded in the background (also after each playlist change): the
                // last list stays, with a line saying the refresh failed.
                let line = egui::RichText::new("Couldn't load playlists").font(ty::SECONDARY.font()).color(p.danger);
                ui.add(egui::Label::new(line).truncate()).on_hover_text(e);
            }
            ui.spacing_mut().item_spacing.y = 1.0;
            for playlist in &self.library.playlists {
                let selected =
                    matches!(&self.browse.view, View::Collection(c) if matches!(&c.source, CollSource::Playlist(id) if *id == playlist.id));
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), metrics::SIDEBAR_PLAYLIST_ROW), Sense::click());
                widgets::choice_named(&resp, &playlist.title, selected);
                if selected || resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(radius::ROW), if selected { p.raised } else { p.hover });
                }
                let art_size = metrics::SIDEBAR_ART;
                let art = Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - art_size / 2.0), Vec2::splat(art_size));
                widgets::cover(ui, &mut self.covers, playlist.picture.as_ref(), metrics::THUMB_PX, art, 3);
                let count = playlist.count.to_string();
                let count_width = ui.painter().layout_no_wrap(count.clone(), ty::META.font(), p.faint).size().x;
                ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, count, ty::META.font(), p.faint);
                let x = art.right() + 10.0;
                let width = rect.right() - x - count_width - 18.0;
                let title_color = if selected || resp.hovered() { p.text } else { p.dim };
                text_left(ui.painter(), pos2(x, rect.center().y), &playlist.title, ty::BODY, title_color, width);
                if let Some(mode) = widgets::queue_menu(&resp) {
                    acts.push(Action::PlaySource(CollSource::Playlist(playlist.id.clone()), mode));
                }
                if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    acts.push(Action::OpenCollection(Coll::from_playlist(playlist)));
                }
            }
        }
    }

    /// The source's part: its pages and playlists, scrolling as one between the
    /// top and dust's own pages, which stay in sight.
    fn source_part(&mut self, ui: &mut Ui, acts: &mut Actions) {
        let height = (ui.available_height() - FOOTER - self.update_button_height() - self.dust_pages_height()).max(0.0);
        egui::ScrollArea::vertical().id_salt("sidebar-source").max_height(height).auto_shrink([false, false]).show(ui, |ui| {
            self.navigation(ui, acts);
            self.playlist_list(ui, acts);
        });
        // Soft fade where it meets dust's pages.
        let edge = ui.cursor().min.y;
        let fade = Rect::from_min_max(pos2(ui.max_rect().left(), edge - FADE), pos2(ui.max_rect().right(), edge));
        widgets::fade_to(ui.painter(), fade, colors().sidebar);
    }

    fn page_item(&self, ui: &mut Ui, page: Page, acts: &mut Actions) {
        let view = page.view();
        let keys = page.key_code().map(|key| shortcuts::label(&shortcuts::page(key)));
        if widgets::sidebar_item(ui, page.label(), keys.as_deref(), self.browse.view == view).clicked() {
            acts.push(Action::Open(view));
        }
    }

    /// dust's own pages, the same with every source, under DUST: kept above the
    /// account card, so however many playlists there are, they show.
    fn dust_pages(&self, ui: &mut Ui, acts: &mut Actions) {
        let own: Vec<Page> = self.pages_on().into_iter().filter(|p| p.is_dusts()).collect();
        if own.is_empty() && !self.prefs.crate_on {
            return;
        }
        ui.add_space(DUST_GAP);
        group_caption(ui, "DUST");
        ui.spacing_mut().item_spacing.y = 1.0;
        for page in own {
            self.page_item(ui, page, acts);
        }
        // The Crate, with how many in it are new.
        if self.prefs.crate_on {
            let new = self.crates.store.new_count(self.data_key());
            let count = (new > 0).then(|| new.to_string());
            if widgets::sidebar_item(ui, "Crate", count.as_deref(), self.browse.view == View::Crate).clicked() {
                acts.push(Action::OpenCrate(None, None));
            }
        }
        ui.spacing_mut().item_spacing.y = 6.0;
    }

    /// The height [`App::dust_pages`] takes.
    fn dust_pages_height(&self) -> f32 {
        let rows = self.pages_on().iter().filter(|p| p.is_dusts()).count() + usize::from(self.prefs.crate_on);
        if rows == 0 {
            return 0.0;
        }
        DUST_GAP + CAPTION_HEIGHT + rows as f32 * (metrics::NAV_ROW + 1.0) + 6.0
    }

    /// Account card; opens the account menu.
    fn account_card(&self, ui: &mut Ui, acts: &mut Actions) {
        let p = colors();
        ui.add_space(6.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), metrics::ACCOUNT_CARD), Sense::click());
        let corner = CornerRadius::same(radius::CONTROL);
        if resp.hovered() {
            ui.painter().rect_filled(rect, corner, p.hover);
        }
        ui.painter().rect_stroke(rect, corner, egui::Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        let chevron = Rect::from_center_size(pos2(rect.right() - 18.0, rect.center().y), Vec2::splat(12.0));
        icons::paint(ui.painter(), chevron, Icon::Chevrons, p.faint);
        let name = self.account_name();
        widgets::button_named(&resp, &format!("Account: {name}"));
        avatar(ui, pos2(rect.left() + 24.0, rect.center().y), 14.0, &name, ty::META);
        let width = rect.width() - 80.0;
        let quality = match &self.client {
            Some(c) if !c.features().quality => c.detail(),
            _ => self.prefs.quality.label().to_lowercase(),
        };
        let title = widgets::TextLine { text: &name, style: ty::BODY.strong(), color: p.text };
        let subtitle = widgets::TextLine { text: &quality, style: ty::META, color: p.faint };
        widgets::two_lines(ui.painter(), rect.left() + 48.0, rect.center().y, width, title, subtitle);
        self.account_menu(&resp, &name, acts);
    }

    /// The account's display name; `DUST_DISPLAY_NAME` replaces it (for screenshots).
    pub(in crate::ui) fn account_name(&self) -> String {
        if let Some(name) = std::env::var("DUST_DISPLAY_NAME").ok().filter(|n| !n.is_empty()) {
            return name;
        }
        self.client.as_ref().map(|c| c.account()).unwrap_or_default()
    }

    /// ⌘1 … ⌘9 (Ctrl elsewhere) open the pages listed in the sidebar.
    pub(in crate::ui) fn nav_shortcuts(&self, ctx: &egui::Context, acts: &mut Actions) {
        let pages =
            std::iter::once((Key::Num1, View::Home)).chain(self.pages_on().into_iter().filter_map(|p| Some((p.key_code()?, p.view()))));
        let pressed = pages.into_iter().find(|(key, _)| ctx.input_mut(|i| shortcuts::consume_page(i, *key)));
        if let Some((_, view)) = pressed {
            acts.push(Action::Open(view));
        }
    }
}

/// Disclosure chevron: pointing right when folded (`open` 0), down when open (1);
/// in between while it turns.
fn disclosure(painter: &egui::Painter, center: egui::Pos2, size: f32, open: f32, color: egui::Color32) {
    let angle = open * std::f32::consts::FRAC_PI_2;
    let (sin, cos) = angle.sin_cos();
    let turn = |x: f32, y: f32| center + vec2(x * cos - y * sin, x * sin + y * cos) * size;
    let points = vec![turn(-0.2, -0.45), turn(0.25, 0.0), turn(-0.2, 0.45)];
    painter.add(egui::Shape::line(points, egui::Stroke::new(1.4, color)));
}

/// Square lime tile with the name's initials.
pub(super) fn avatar(ui: &Ui, center: egui::Pos2, half: f32, name: &str, style: ty::Text) {
    let p = colors();
    let tile = Rect::from_center_size(center, Vec2::splat(half * 2.0));
    ui.painter().rect_filled(tile, CornerRadius::same(radius::ROW), p.accent_fill);
    ui.painter().text(center, Align2::CENTER_CENTER, initials(name), style.strong().font(), p.on_accent);
}

/// Up to two initials: "Domagoj Knez" gives "DK", "domagoj" gives "D".
fn initials(name: &str) -> String {
    name.split_whitespace().filter_map(|w| w.chars().next()).take(2).flat_map(char::to_uppercase).collect()
}

#[cfg(test)]
mod tests {
    use super::initials;

    #[test]
    fn initials_of_names() {
        assert_eq!(initials("Domagoj Knez"), "DK");
        assert_eq!(initials("domagoj"), "D");
        assert_eq!(initials("a b c"), "AB");
        assert_eq!(initials(""), "");
    }
}
