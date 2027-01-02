//! A row that scrolls sideways.

use super::named::button_named;
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, radius};
use eframe::egui::{self, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};

/// How much of the row's width an arrow moves it by.
const TURN: f32 = 0.8;

/// `add`'s widgets in a row that scrolls sideways. While the pointer is over it, an
/// arrow of `arrow` points square, `middle` under its top, shows at each end with more
/// to see: a mouse's wheel alone scrolls the page, not the row.
pub fn sideways(ui: &mut Ui, id: impl std::hash::Hash + std::fmt::Debug, arrow: f32, middle: f32, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(id);
    let turn = id.with("turn");
    let row = egui::ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, true])
        // Bar visibility animation on these rows never settled and kept the UI
        // redrawing while idle; trackpad and shift-scroll still work.
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            // An arrow clicked in the last frame.
            if let Some(by) = ui.data_mut(|d| d.remove_temp::<f32>(turn)) {
                ui.scroll_with_delta(vec2(by, 0.0));
            }
            ui.horizontal(add);
        });
    let view = row.inner_rect;
    if !ui.rect_contains_pointer(view) {
        return;
    }
    let p = colors();
    let at = row.state.clamped_offset().x;
    let end = row.content_size.x - view.width();
    let inset = arrow / 2.0 + 4.0;
    for (icon, name, x, by, more) in [
        (Icon::ChevronLeft, "Scroll left", view.left() + inset, view.width() * TURN, at > 1.0),
        (Icon::ChevronRight, "Scroll right", view.right() - inset, -view.width() * TURN, at < end - 1.0),
    ] {
        if !more {
            continue;
        }
        let rect = Rect::from_center_size(pos2(x, view.top() + middle), Vec2::splat(arrow));
        let resp = ui.interact(rect, id.with(name), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        button_named(&resp, name);
        let corner = CornerRadius::same(radius::CONTROL);
        let fill = if resp.hovered() { p.pressed } else { p.raised };
        ui.painter().rect(rect, corner, fill, egui::Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
        icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(arrow * 0.45)), icon, p.text);
        if resp.clicked() {
            ui.data_mut(|d| d.insert_temp(turn, by));
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};

    /// Where the first of ten 100-point cells is after a frame with `events`, in a row
    /// 400 wide.
    fn first_cell(ctx: &Context, time: f64, events: Vec<Event>) -> f32 {
        let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 300.0)));
        let mut left = 0.0;
        let mut output = ctx.run_ui(RawInput { screen_rect, time: Some(time), events, ..Default::default() }, |ui| {
            sideways(ui, "row", 32.0, 50.0, |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for i in 0..10 {
                    let (cell, _) = ui.allocate_exact_size(Vec2::splat(100.0), Sense::click());
                    if i == 0 {
                        left = cell.left();
                    }
                }
            });
        });
        output.textures_delta.clear();
        left
    }

    #[test]
    fn arrows_move_the_row_and_stop_at_its_ends() {
        let ctx = Context::default();
        let mut time = 0.0;
        let mut click = |at: Pos2| {
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            let mut left = 0.0;
            // Over the row, the click, then the scroll's animation.
            for events in
                [vec![Event::PointerMoved(at)], vec![], vec![button(true)], vec![button(false)]].into_iter().chain((0..60).map(|_| vec![]))
            {
                time += 1.0 / 30.0;
                left = first_cell(&ctx, time, events);
            }
            left
        };
        let (left, right) = (pos2(20.0, 50.0), pos2(380.0, 50.0));
        assert_eq!(click(left), 0.0, "nothing to see on the left");
        assert_eq!(click(right), -320.0);
        assert_eq!(click(right), -600.0, "the end");
        assert_eq!(click(right), -600.0);
        assert_eq!(click(left), -280.0);
        assert_eq!(click(left), 0.0);
    }
}
