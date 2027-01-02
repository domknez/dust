//! Sidebar navigation.

use super::named::choice_named;
use super::text::text_left;
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, metrics, radius, typography as ty};
use eframe::egui::{self, CornerRadius, Rect, Response, Sense, Ui, Vec2, pos2, vec2};

/// Sidebar entry: icon and label, with an optional count on the right; the selected one
/// is drawn inverted.
pub fn sidebar_item(ui: &mut Ui, icon: Icon, label: &str, count: Option<&str>, selected: bool) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), metrics::NAV_ROW), Sense::click());
    choice_named(&resp, label, selected);
    let p = colors();
    let corner = CornerRadius::same(radius::ROW);
    let (text, count_color) = if selected {
        ui.painter().rect_filled(rect, corner, p.text);
        (p.bg, p.pressed)
    } else {
        if resp.hovered() {
            ui.painter().rect_filled(rect, corner, p.hover);
        }
        (if resp.hovered() { p.text } else { p.dim }, p.faint)
    };
    let style = if selected { ty::ITEM.strong() } else { ty::ITEM };
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(15.0)), icon, text);
    let width = rect.width() - if count.is_some() { 76.0 } else { 42.0 };
    text_left(ui.painter(), pos2(rect.left() + 36.0, rect.center().y), label, style, text, width);
    if let Some(count) = count {
        ui.painter().text(pos2(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, count, ty::META.font(), count_color);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
