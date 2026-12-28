//! What a screen reader says of the controls dust paints itself: their role and
//! name (egui tells it about its own, and names a button without words after its
//! hover text).

use eframe::egui::{self, Response, Role, Ui, WidgetInfo};

/// How far a screen reader moves a slider at a time.
const STEP: f32 = 0.05;

/// `resp` is a button called `name`; "" for one with only an icon, which its hover
/// text names.
pub fn button_named(resp: &Response, name: &str) {
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, resp.enabled(), name));
}

/// `resp` is one of several choices, called `name`; `on` when it's the one picked.
pub fn choice_named(resp: &Response, name: &str, on: bool) {
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, resp.enabled(), on, name));
}

/// `resp` is a slider called `name` at `value` (0 to 1), `said` in words. The
/// screen reader's own way of moving it changes `value`.
pub fn slider_named(ui: &Ui, resp: &mut Response, name: &str, said: &str, value: &mut f32) {
    use egui::accesskit::Action::{Decrement, Increment};
    let asked = |action| ui.input(|i| i.num_accesskit_action_requests(resp.id, action)) as f32;
    let steps = asked(Increment) - asked(Decrement);
    if steps != 0.0 && resp.enabled() {
        *value = (*value + steps * STEP).clamp(0.0, 1.0);
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo {
        current_text_value: Some(said.to_string()),
        ..WidgetInfo::slider(resp.enabled(), f64::from(*value), name)
    });
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.add_action(Increment);
        node.add_action(Decrement);
    });
}

/// A row's texts as one name: its title and what's under it, those that aren't empty.
pub fn all_said(texts: &[&str]) -> String {
    texts.iter().copied().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
}

/// A screen reader pressed `resp`: a click at no place in particular.
pub fn pressed_by_reader(ui: &Ui, resp: &Response) -> bool {
    ui.input(|i| i.has_accesskit_action_request(resp.id, egui::accesskit::Action::Click))
}

#[cfg(test)]
mod tests {
    use crate::model::ArtistRef;
    use crate::player::{Cmd, Status};
    use crate::ui::action::Actions;
    use crate::ui::app::testing::{TestApp, deezer, queue};
    use crate::ui::state::View;
    use crate::ui::views::Section;
    use eframe::egui::accesskit::{Action, ActionRequest, Node, NodeId, TreeId};
    use eframe::egui::{Event, RawInput, Rect, Role, Ui, pos2};

    /// What a screen reader is told of a frame of `part`, after `asked`.
    fn told(t: &mut TestApp, asked: Option<(NodeId, Action)>, mut part: impl FnMut(&mut Ui, &mut TestApp)) -> Vec<(NodeId, Node)> {
        let ctx = t.ctx.clone();
        ctx.enable_accesskit();
        let request = asked.map(|(target_node, action)| {
            Event::AccessKitActionRequest(ActionRequest { action, target_tree: TreeId::ROOT, target_node, data: None })
        });
        let screen_rect = Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1200.0, 700.0)));
        let input = RawInput { screen_rect, events: request.into_iter().collect(), ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| part(ui, t));
        output.textures_delta.clear();
        output.platform_output.accesskit_update.expect("a tree").nodes
    }

    fn playing() -> (TestApp, Status) {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        crate::ui::style::install_fonts(&t.ctx);
        let mut st = queue(&[1, 2, 3], 0);
        let mut track = st.queue[0].clone();
        track.title = "One More Time".into();
        track.artists = vec![ArtistRef { id: "27".into(), name: "Daft Punk".into() }];
        (track.album, track.album_id) = ("Discovery".into(), "302127".into());
        st.track = Some(track);
        (t, st)
    }

    /// Every control of `part` has a name and a role.
    fn all_named(t: &mut TestApp, st: &Status, name: &str, part: fn(&mut Ui, &mut TestApp, &Status, &mut Actions)) {
        let mut acts = Actions::default();
        // egui only measures a dialog the first time it's shown.
        told(t, None, |ui, t| part(ui, t, st, &mut acts));
        let nodes = told(t, None, |ui, t| part(ui, t, st, &mut acts));
        let controls: Vec<_> = nodes.iter().filter(|(_, n)| n.supports_action(Action::Click) && n.role() != Role::ScrollBar).collect();
        assert!(!controls.is_empty(), "nothing in the {name}");
        for (_, node) in controls {
            // A label is named by its value.
            let named =
                node.label().or(node.placeholder()).or(node.value().filter(|_| node.role() == Role::Label)).is_some_and(|l| !l.is_empty());
            assert!(named && node.role() != Role::Unknown, "in the {name}: {node:?}");
        }
    }

    #[test]
    fn every_control_has_a_name() {
        let (mut t, st) = playing();
        all_named(&mut t, &st, "sidebar", |ui, t, _, acts| t.app.sidebar(ui, acts));
        all_named(&mut t, &st, "player bar", |ui, t, st, acts| t.app.player_bar(ui, st, acts));
        all_named(&mut t, &st, "queue", |ui, t, st, acts| t.app.queue_panel(ui, st, acts));
        all_named(&mut t, &st, "crate", |ui, t, st, acts| t.app.crate_panel(ui, st, acts));
        all_named(&mut t, &st, "mini player", |ui, t, st, acts| t.app.mini_player(ui, st, acts));
        for view in [View::Home, View::Search, View::Playlists, View::Loved, View::Crate, View::Radio] {
            t.app.browse.view = view;
            all_named(&mut t, &st, "page", |ui, t, st, acts| t.app.content(ui, st, acts));
        }
        t.app.show_settings = true;
        for section in Section::ALL {
            t.app.settings_section = section;
            all_named(&mut t, &st, "settings", |ui, t, st, acts| t.app.settings_window(&ui.ctx().clone(), st, acts));
        }
        let ctx = t.ctx.clone();
        t.app.toggle_stage(&ctx);
        all_named(&mut t, &st, "full-screen player", |ui, t, st, acts| t.app.stage(ui, st, acts));
    }

    #[test]
    fn a_screen_reader_moves_the_position() {
        let (mut t, st) = playing();
        let mut acts = Actions::default();
        let nodes = told(&mut t, None, |ui, t| t.app.player_bar(ui, &st, &mut acts));
        let (id, slider) = nodes.iter().find(|(_, n)| n.label() == Some("Position")).expect("the seek bar");
        assert_eq!((slider.role(), slider.value()), (Role::Slider, Some("0:00 of 3:00")));
        told(&mut t, Some((*id, Action::Increment)), |ui, t| t.app.player_bar(ui, &st, &mut acts));
        t.app.apply(&t.ctx, acts);
        let sought: Vec<_> = t.sent().into_iter().filter_map(|c| if let Cmd::Seek(to) = c { Some(to.round()) } else { None }).collect();
        assert_eq!(sought, [9.0], "a step of 5%");
    }
}
