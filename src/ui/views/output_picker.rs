//! The AirPlay button and its "Play on" menu.

use crate::output::airplay::Device;
use crate::player::{Output, Status};
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, radius, typography as ty};
use crate::ui::widgets::{self, text_left};
use eframe::egui::{self, Align2, CornerRadius, Rect, RichText, Sense, Stroke, Ui, UiBuilder, Vec2, pos2, vec2};

/// The button's height, and its width with only the icon.
pub(in crate::ui) const BUTTON_HEIGHT: f32 = 30.0;
/// What playing on this computer is called.
pub const LOCAL: &str = if cfg!(target_os = "macos") { "This Mac's speakers" } else { "This computer's speakers" };
const LABEL_MAX_WIDTH: f32 = 140.0;
/// Below this, the speaker's name is left out and only its icon shows.
const LABEL_MIN_WIDTH: f32 = 40.0;
/// Room after the speaker's name, to the button's edge.
const LABEL_PAD: f32 = 10.0;
const MENU_WIDTH: f32 = 320.0;
const ROW_HEIGHT: f32 = 58.0;
/// The volume under the playing output.
const VOLUME_ROW: f32 = 30.0;

impl App {
    /// Whether any AirPlay speaker was found, and those dust can play on (not ones
    /// it doesn't support or that want a password).
    pub(in crate::ui) fn playable_speakers(&self) -> (bool, Vec<Device>) {
        let found = self.discovery.as_ref().map(|d| d.devices()).unwrap_or_default();
        let any = !found.is_empty();
        (any, found.into_iter().filter(|d| d.supported && !d.password).collect())
    }

    /// AirPlay icon opening the menu; while a speaker plays, an outlined lime button
    /// with its name, cut short to fit in `room` (left out where too little is left).
    pub(in crate::ui) fn output_button(&mut self, ui: &mut Ui, st: &Status, room: f32, acts: &mut Actions) {
        let p = colors();
        let current = st.output.as_str();
        let remote = current != Output::Local.name();
        let name = current.to_lowercase();
        let label = if remote { label_width(ui, &name, room) } else { None };
        let (rect, resp) =
            ui.allocate_exact_size(vec2(BUTTON_HEIGHT + label.map_or(0.0, |w| w + LABEL_PAD), BUTTON_HEIGHT), Sense::click());
        widgets::button_named(&resp, &format!("Play on: {current}"));
        let corner = CornerRadius::same(radius::ROW);
        if resp.hovered() {
            ui.painter().rect_filled(rect, corner, p.hover);
        }
        if remote {
            ui.painter().rect_stroke(rect, corner, egui::Stroke::new(1.0, p.accent), egui::StrokeKind::Inside);
        }
        let color = if remote {
            p.accent
        } else if resp.hovered() {
            p.text
        } else {
            p.dim
        };
        let icon = Rect::from_center_size(pos2(rect.left() + BUTTON_HEIGHT / 2.0, rect.center().y), Vec2::splat(15.0));
        icons::paint(ui.painter(), icon, Icon::AirPlay, color);
        if let Some(width) = label {
            text_left(ui.painter(), pos2(rect.left() + 28.0, rect.center().y), &name, ty::META, p.accent, width);
        }
        let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if remote && label.is_none_or(|w| w < text_width(ui, &name)) {
            resp = resp.on_hover_text(current);
        }
        // Opening the menu searches again, so a speaker that went missing (sleep,
        // network change) turns up within a second or two.
        if resp.clicked() {
            acts.push(Action::FindSpeakers);
        }
        // Stays open while the volume is dragged; picking a speaker closes it.
        let popup = egui::Popup::menu(&resp).width(MENU_WIDTH).frame(widgets::popover_frame(ui.ctx()));
        popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            ui.set_width(MENU_WIDTH);
            if let Some(output) = self.output_menu(ui, st, remote, acts) {
                acts.push(Action::Output(output));
                ui.close();
            }
        });
    }

    /// "Play on": this computer and the speakers found, one card per output; the
    /// one playing is raised and carries the volume.
    fn output_menu(&mut self, ui: &mut Ui, st: &Status, remote: bool, acts: &mut Actions) -> Option<Output> {
        let p = colors();
        let (any_found, devices) = self.playable_speakers();
        ui.add_space(4.0);
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
        text_left(ui.painter(), pos2(head.left() + 8.0, head.center().y), "Play on", ty::SECTION_TITLE, p.text, head.width() - 100.0);
        let count = crate::ui::format::count(devices.len(), "speaker");
        ui.painter().text(pos2(head.right() - 8.0, head.center().y), Align2::RIGHT_CENTER, count, ty::META.font(), p.dim);
        ui.add_space(6.0);
        ui.spacing_mut().item_spacing.y = 4.0;

        let mut pick = None;
        if self.output_row(ui, st, Output::Local.name(), LOCAL, !remote, acts) {
            pick = Some(Output::Local);
        }
        for device in devices {
            if self.output_row(ui, st, &device.name, &device.kind(), st.output == device.name, acts) {
                pick = Some(Output::AirPlay(device));
            }
        }
        if !any_found {
            ui.add_space(4.0);
            ui.label(RichText::new("Looking for AirPlay speakers…").color(p.faint).font(ty::SMALL.font()));
        }
        ui.add_space(4.0);
        pick
    }

    /// One output: speaker tile, name and kind, a round check; the current one also
    /// shows the volume. Returns whether it was picked.
    fn output_row(&mut self, ui: &mut Ui, st: &Status, name: &str, kind: &str, current: bool, acts: &mut Actions) -> bool {
        let p = colors();
        let height = if current { ROW_HEIGHT + VOLUME_ROW } else { ROW_HEIGHT };
        let (card, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let row = Rect::from_min_size(card.min, vec2(card.width(), ROW_HEIGHT));
        let resp = ui.interact(row, ui.scope_id().with(("output", name)), Sense::click());
        widgets::choice_named(&resp, &widgets::all_said(&[name, kind]), current);
        let corner = CornerRadius::same(radius::PANEL);
        if current {
            ui.painter().rect_filled(card, corner, p.raised);
        } else if resp.hovered() {
            ui.painter().rect_filled(card, corner, p.hover);
        }
        let tile = Rect::from_min_size(pos2(row.left() + 10.0, row.center().y - 18.0), Vec2::splat(36.0));
        let (tile_bg, tile_fg) = if current { (p.accent_fill, p.on_accent) } else { (p.surface, p.dim) };
        ui.painter().rect_filled(tile, CornerRadius::same(radius::CONTROL), tile_bg);
        if !current {
            ui.painter().rect_stroke(tile, CornerRadius::same(radius::CONTROL), Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
        }
        icons::paint(ui.painter(), Rect::from_center_size(tile.center(), Vec2::splat(18.0)), Icon::Speaker, tile_fg);
        let x = tile.right() + 12.0;
        let width = row.right() - 44.0 - x;
        let title = widgets::TextLine { text: name, style: ty::ITEM.strong(), color: p.text };
        widgets::two_lines(ui.painter(), x, row.center().y, width, title, widgets::TextLine { text: kind, style: ty::SMALL, color: p.dim });
        let check = pos2(row.right() - 22.0, row.center().y);
        if current {
            ui.painter().circle_filled(check, 11.0, p.accent_fill);
            icons::paint(ui.painter(), Rect::from_center_size(check, Vec2::splat(12.0)), Icon::Check, p.on_accent);
        } else {
            ui.painter().circle_stroke(check, 10.5, Stroke::new(1.0, p.border));
        }
        if current {
            let line = Rect::from_min_max(pos2(x - 4.0, row.bottom() - 4.0), pos2(card.right() - 14.0, card.bottom() - 8.0));
            ui.scope_builder(UiBuilder::new().max_rect(line).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(pos2(line.left() + 8.0, line.center().y), Vec2::splat(13.0)),
                    Icon::Volume,
                    p.dim,
                );
                ui.add_space(24.0);
                self.volume_slider(ui, st, ui.available_width(), acts);
            });
        }
        !current && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }
}

fn text_width(ui: &Ui, text: &str) -> f32 {
    ui.painter().layout_no_wrap(text.to_string(), ty::META.font(), colors().accent).size().x
}

/// How wide the speaker's name is drawn in a button with `room` for all of it: its
/// own width, cut short to fit, or None when too little would be left of it.
fn label_width(ui: &Ui, name: &str, room: f32) -> Option<f32> {
    let width = text_width(ui, name).min(LABEL_MAX_WIDTH).min(room - BUTTON_HEIGHT - LABEL_PAD);
    (width >= LABEL_MIN_WIDTH).then_some(width)
}

/// The widest the button gets: the icon and the speaker's whole name, up to the most
/// that's shown of it.
pub(in crate::ui) fn output_button_width(ui: &Ui, st: &Status) -> f32 {
    let remote = st.output != Output::Local.name();
    BUTTON_HEIGHT + if remote { text_width(ui, &st.output.to_lowercase()).min(LABEL_MAX_WIDTH) + LABEL_PAD } else { 0.0 }
}
