//! Painting single lines of text, truncated with "…", and artist-name links.

use crate::model::{ArtistRef, Track};
use crate::ui::style::typography::Text;
use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{Color32, CursorIcon, Galley, Id, Painter, Pos2, Rect, Response, RichText, Role, Sense, Stroke, Ui, WidgetInfo, pos2};
use std::sync::Arc;

/// Single-line galley cut with "…" at `max_width`.
pub fn line(painter: &Painter, text: &str, style: Text, color: Color32, max_width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text.to_string(), style.font(), color);
    job.wrap = TextWrapping { max_width: max_width.max(1.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
    painter.layout_job(job)
}

/// Paint single-line text with its left edge at `pos.x`, vertically centred on `pos.y`.
/// Returns the painted rect.
pub fn text_left(painter: &Painter, pos: Pos2, text: &str, style: Text, color: Color32, max_width: f32) -> Rect {
    let galley = line(painter, text, style, color, max_width);
    let top = pos2(pos.x, pos.y - galley.size().y / 2.0);
    let rect = Rect::from_min_size(top, galley.size());
    painter.galley(top, galley, color);
    rect
}

/// A track's whole title, artists and album, on hover over `rect`: where its title
/// and artist are painted, cut short when long (the album isn't shown at all).
pub fn track_details(ui: &Ui, rect: Rect, id: Id, track: &Track) {
    let names: Vec<&str> = track.artists.iter().map(|a| a.name.as_str()).collect();
    let artist = if names.is_empty() { track.artist.clone() } else { names.join(", ") };
    ui.interact(rect, id, Sense::hover()).on_hover_ui(|ui| {
        ui.label(RichText::new(&track.title).strong());
        if !artist.is_empty() {
            ui.label(artist);
        }
        if !track.album.is_empty() {
            ui.label(&track.album);
        }
    });
}

/// How far above and below a row's middle its title and its second line sit.
pub const TITLE_ABOVE: f32 = 8.0;
pub const SUBTITLE_BELOW: f32 = 10.0;

/// One line of text, as [`two_lines`] paints it.
pub struct TextLine<'a> {
    pub text: &'a str,
    pub style: Text,
    pub color: Color32,
}

/// A row's title and the line under it, from `left`, around its middle `center_y`,
/// each cut at `max_width`.
pub fn two_lines(painter: &Painter, left: f32, center_y: f32, max_width: f32, title: TextLine, subtitle: TextLine) {
    text_left(painter, pos2(left, center_y - TITLE_ABOVE), title.text, title.style, title.color, max_width);
    text_left(painter, pos2(left, center_y + SUBTITLE_BELOW), subtitle.text, subtitle.style, subtitle.color, max_width);
}

/// `text` as a link: left edge at `pos.x`, centred on `pos.y`, underlined on hover.
/// Returns its response (for clicks and a right-click menu) and its right edge.
#[allow(clippy::too_many_arguments)]
pub fn text_link(
    ui: &Ui,
    id: impl std::hash::Hash + std::fmt::Debug,
    pos: Pos2,
    text: &str,
    style: Text,
    color: Color32,
    hover: Color32,
    max_width: f32,
) -> (Response, f32) {
    let painter = ui.painter();
    let galley = line(painter, text, style, color, max_width);
    let rect = Rect::from_min_size(pos2(pos.x, pos.y - galley.size().y / 2.0), galley.size());
    let resp = ui.interact(rect, ui.scope_id().with(id), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    resp.widget_info(|| WidgetInfo::labeled(Role::Link, resp.enabled(), text));
    let tint = if resp.hovered() { hover } else { color };
    painter.galley_with_override_text_color(rect.min, galley, tint);
    if resp.hovered() {
        painter.hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(1.0, tint));
    }
    let right = rect.right();
    (resp, right)
}

/// Artist names as links ("A, B"): left edge at `pos.x`, centred on `pos.y`. Each name
/// underlines on hover. Returns the one clicked and the right edge of what was painted.
/// Without linkable artists, paints `fallback` as plain text.
#[allow(clippy::too_many_arguments)]
pub fn artist_links(
    ui: &Ui,
    pos: Pos2,
    artists: &[ArtistRef],
    fallback: &str,
    style: Text,
    color: Color32,
    hover: Color32,
    max_width: f32,
) -> (Option<ArtistRef>, f32) {
    if artists.is_empty() {
        return (None, text_left(ui.painter(), pos, fallback, style, color, max_width).right());
    }
    let painter = ui.painter();
    let right = pos.x + max_width;
    let mut x = pos.x;
    let mut clicked = None;
    for (i, artist) in artists.iter().enumerate() {
        if i > 0 {
            x = text_left(painter, pos2(x, pos.y), ", ", style, color, right - x).right();
        }
        if right - x < 12.0 {
            break;
        }
        let id = ("artist-link", &artist.id, x as i32, pos.y as i32);
        let (hit, end) = text_link(ui, id, pos2(x, pos.y), &artist.name, style, color, hover, right - x);
        if hit.clicked() {
            clicked = Some(artist.clone());
        }
        x = end;
    }
    (clicked, x)
}
