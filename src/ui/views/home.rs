//! Home: a greeting, the Flow (or Radio) panel with its moods, then the source's
//! sections as horizontally scrolling rows of cards (also on other pages).

use crate::model::{Item, ItemKind, Section};
use crate::player::{Cmd, Status};
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::covers::Covers;
use crate::ui::state::{ChannelView, Coll, View};
use crate::ui::style::icons::Icon;
use crate::ui::style::{colors, metrics, typography as ty};
use crate::ui::widgets::{self, CardClick, FlowPick, text_left};
use eframe::egui::{self, Sense, Ui, pos2, vec2};

/// Height [`card_row`] takes: spacing, section title and one row of cards.
pub(in crate::ui) const CARD_ROW_HEIGHT: f32 = 26.0 + 20.0 + 10.0 + metrics::HOME_CARD + metrics::CARD_TEXT;

impl App {
    pub(in crate::ui) fn home_page(&mut self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            if self.home_header(ui) {
                acts.push(Action::ReloadHome);
            }
            let home = &self.library.home;
            let Some(sections) = home.ready().filter(|h| !h.is_empty()) else {
                ui.add_space(24.0);
                widgets::load_state(ui, home.is_loading(), home.error(), None);
                return;
            };
            for i in flow_first(sections) {
                let section = &sections[i];
                card_row(ui, &mut self.covers, ("home-row", i), section, st, self.prefs.new_only(), acts);
            }
            ui.add_space(24.0);
        });
    }

    /// Mono line with a refresh button, then a greeting. Returns whether refresh was
    /// clicked.
    fn home_header(&self, ui: &mut Ui) -> bool {
        let p = colors();
        let mut reload = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let (r, _) = ui.allocate_exact_size(vec2(196.0, 22.0), Sense::hover());
            let line = self.client.as_ref().map(|c| c.tagline()).unwrap_or_default();
            text_left(ui.painter(), pos2(r.left(), r.center().y), &line, ty::META, p.dim, r.width());
            reload = widgets::icon_button(ui, Icon::Refresh, 12.0, p.dim).on_hover_text("Refresh").clicked();
        });
        let name = self.account_name();
        let first = name.split_whitespace().next().unwrap_or_default();
        let greeting = if first.is_empty() { "Hello".to_string() } else { format!("Hello, {first}") };
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.0), Sense::hover());
        text_left(ui.painter(), pos2(r.left(), r.center().y), &greeting, ty::PAGE_TITLE, p.text, r.width());
        reload
    }
}

/// A section as a titled, horizontally scrolling row of cards, with "see all" when
/// there's a page with more; a section of Flow moods becomes the Flow panel. Draws
/// nothing when none of its cards can be shown.
pub(in crate::ui) fn card_row(
    ui: &mut Ui,
    covers: &mut Covers,
    id: impl std::hash::Hash + std::fmt::Debug,
    section: &Section,
    st: &Status,
    new_only: Option<bool>,
    acts: &mut Actions,
) {
    let items = &section.items;
    // Deezer's Flow, or a music server's Radio (random songs by genre) in its place.
    let is_radio = items.iter().all(|it| matches!(it.kind, ItemKind::Radio { .. }));
    let is_flow = is_radio || items.iter().all(|it| matches!(it.kind, ItemKind::Flow { .. }));
    let items: Vec<&Item> = items.iter().filter(|it| is_flow || has_card(it)).collect();
    if items.is_empty() {
        return;
    }
    if is_flow {
        ui.add_space(18.0);
        let moods: Vec<(&str, &str)> = items.iter().filter_map(|it| Some((it.kind.tuning()?, it.title.as_str()))).collect();
        let playing = st.flow.as_ref().and_then(|flow| flow.mood.as_deref());
        match widgets::flow_panel(ui, &moods, playing, is_radio, new_only) {
            Some(FlowPick::Play(mood)) => acts.push(Action::Player(Cmd::PlayFlow(mood))),
            Some(FlowPick::NewOnly(on)) => acts.push(Action::FlowNewOnly(on)),
            None => {}
        }
        return;
    }
    ui.add_space(26.0);
    section_title(ui, section, acts);
    ui.add_space(10.0);
    card_strip(ui, covers, id, &items, acts);
}

/// Cards in a row that scrolls sideways.
pub(in crate::ui) fn card_strip(
    ui: &mut Ui,
    covers: &mut Covers,
    id: impl std::hash::Hash + std::fmt::Debug,
    items: &[&Item],
    acts: &mut Actions,
) {
    egui::ScrollArea::horizontal()
        .id_salt(id)
        .auto_shrink([false, true])
        // Bar visibility animation on these rows never settled and kept the UI
        // redrawing while idle; trackpad and shift-scroll still work.
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                for item in items {
                    item_card(ui, covers, item, acts);
                }
            });
        });
}

/// A section's title in small capitals, with "see all →" on the right when there's
/// a page with all of it.
pub(in crate::ui) fn section_title(ui: &mut Ui, section: &Section, acts: &mut Actions) {
    let link = section.more.as_ref().map(|more| (more, "see all →"));
    if title_row(ui, &section.title, link) {
        let more = section.more.as_deref().unwrap_or_default();
        acts.push(Action::Open(View::Channel(Box::new(ChannelView::new(more, &section.title)))));
    }
}

/// A title in small capitals, with a link on the right when there's one (an id
/// for it, unique on the page, and its label); returns whether it was clicked.
pub(in crate::ui) fn title_row(ui: &mut Ui, title: &str, link: Option<(impl std::hash::Hash + std::fmt::Debug, &str)>) -> bool {
    let p = colors();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
    let mut title_width = r.width();
    let mut clicked = false;
    if let Some((id, label)) = link {
        let width = ui.painter().layout_no_wrap(label.to_string(), ty::META.font(), p.accent).size().x;
        let at = pos2(r.right() - width, r.center().y);
        clicked = widgets::text_link(ui, ("see-all", id), at, label, ty::META, p.accent, p.text, width).0.clicked();
        title_width -= width + 16.0;
    }
    text_left(ui.painter(), pos2(r.left(), r.center().y), &title.to_uppercase(), ty::OVERLINE, p.dim, title_width);
    clicked
}

/// Whether `item` gets a card: a list of tracks, or a channel's page.
pub(in crate::ui) fn has_card(item: &Item) -> bool {
    item.kind == ItemKind::Channel || Coll::from_item(item).is_some()
}

/// One card: a channel opens its page; a list of tracks opens, plays from the play
/// button or queues from its menu. Others draw nothing (see [`has_card`]).
pub(in crate::ui) fn item_card(ui: &mut Ui, covers: &mut Covers, item: &Item, acts: &mut Actions) {
    if item.kind == ItemKind::Channel {
        if widgets::channel_card(ui, covers, item) {
            acts.push(Action::Open(View::Channel(Box::new(ChannelView::new(&item.id, &item.title)))));
        }
    } else if let Some(coll) = Coll::from_item(item) {
        match widgets::card(ui, covers, &coll) {
            CardClick::Open => acts.push(Action::OpenCollection(coll)),
            CardClick::Play(mode) => acts.push(Action::PlaySource(coll.source.clone(), mode)),
            CardClick::None => {}
        }
    }
}

/// Section order with the Flow section first, as on Deezer.
fn flow_first(sections: &[Section]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..sections.len()).collect();
    order.sort_by_key(|&i| !sections[i].items.iter().any(|it| it.kind.is_endless()));
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_comes_first_and_the_rest_keep_their_order() {
        let item =
            |kind| crate::model::Item { kind, id: "1".into(), title: "T".into(), subtitle: String::new(), picture: None, release: None };
        let section = |kind| Section::new("S", vec![item(kind)]);
        let sections = [
            section(crate::model::ItemKind::Album),
            section(crate::model::ItemKind::Playlist),
            section(crate::model::ItemKind::Flow { mood: None }),
            section(crate::model::ItemKind::Mix),
        ];
        assert_eq!(flow_first(&sections), [2, 0, 1, 3]);
    }
}
