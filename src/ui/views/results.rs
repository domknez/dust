//! All of one kind of search result (artists, albums, playlists or podcasts) on a
//! page of its own: a grid of cards, or a list to run an eye down.

use super::artist::tabs;
use super::home::{has_card, item_card};
use crate::model::Item;
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::covers::Covers;
use crate::ui::state::{Coll, PlayMode, ResultsView};
use crate::ui::style::{colors, metrics, radius, typography as ty};
use crate::ui::widgets::{self, Grid, text_left};
use eframe::egui::{self, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};

const ROW: f32 = 56.0;
const LAYOUTS: [&str; 2] = ["Grid", "List"];

impl App {
    pub(in crate::ui) fn results_page(&mut self, ui: &mut Ui, results: &ResultsView, acts: &mut Actions) {
        let p = colors();
        let items: Vec<&Item> = results.section.items.iter().filter(|it| has_card(it)).collect();
        let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
        text_left(ui.painter(), head.min + vec2(0.0, 22.0), &results.section.title, ty::PAGE_TITLE, p.text, head.width() - 140.0);
        let what = format!("{} for “{}”", items.len(), results.query);
        text_left(ui.painter(), head.min + vec2(0.0, 54.0), &what, ty::BODY, p.dim, head.width() - 140.0);
        let list = self.prefs.results_list;
        if let Some(picked) = tabs(ui, pos2(head.right(), head.top() + 22.0), &LAYOUTS, usize::from(list)) {
            acts.push(Action::ResultsAsList(picked == 1));
        }
        ui.add_space(16.0);
        egui::ScrollArea::vertical().id_salt("results").auto_shrink([false, false]).show(ui, |ui| {
            if list {
                let width = ui.available_width();
                let (area, _) = ui.allocate_exact_size(vec2(width, items.len() as f32 * ROW), Sense::hover());
                for (k, item) in items.iter().enumerate() {
                    let rect = Rect::from_min_size(area.min + vec2(0.0, k as f32 * ROW), vec2(width, ROW));
                    if ui.is_rect_visible(rect) {
                        result_row(ui, &mut self.covers, rect, item, acts);
                    }
                }
            } else {
                Grid::HOME_CARDS.add(ui, items.len(), |ui, k| item_card(ui, &mut self.covers, items[k], acts));
            }
            ui.add_space(24.0);
        });
    }
}

/// One result as a row: artwork (round for an artist), title and what it is by;
/// on hover a play button on the right. A click opens it.
fn result_row(ui: &mut Ui, covers: &mut Covers, rect: Rect, item: &Item, acts: &mut Actions) {
    let Some(coll) = Coll::from_item(item) else { return };
    let p = colors();
    let resp = ui.interact(rect, ui.scope_id().with(("result", &item.id)), Sense::click());
    widgets::button_named(&resp, &widgets::all_said(&[&item.title, &item.subtitle]));
    if resp.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(radius::ROW), p.hover);
    }
    let side = ROW - 12.0;
    let art = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - side / 2.0), Vec2::splat(side));
    let corner = if coll.round() { (side / 2.0) as u8 } else { radius::THUMB };
    widgets::cover(ui, covers, item.picture.as_ref(), metrics::THUMB_PX, art, corner);
    let knob = pos2(rect.right() - 28.0, rect.center().y);
    let mut play = false;
    if resp.hovered() {
        let over_knob = resp.hover_pos().is_some_and(|at| at.distance(knob) < 18.0);
        widgets::play_knob(ui, knob, if over_knob { 16.0 } else { 14.0 });
        play = over_knob;
    }
    let x = art.right() + 14.0;
    let title = widgets::TextLine { text: &item.title, style: ty::BODY.strong(), color: p.text };
    let by = widgets::TextLine { text: &item.subtitle, style: ty::CAPTION, color: p.dim };
    widgets::two_lines(ui.painter(), x, rect.center().y, rect.right() - 60.0 - x, title, by);
    if let Some(mode) = widgets::queue_menu(&resp) {
        acts.push(Action::PlaySource(coll.source.clone(), mode));
    }
    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        acts.push(if play { Action::PlaySource(coll.source.clone(), PlayMode::Now) } else { Action::OpenCollection(coll) });
    }
}
