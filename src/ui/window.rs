//! The main window on macOS: its red button closes it without quitting, and it opens
//! where it was last.

use super::app::App;
use super::appkit;
use eframe::egui::{self, ViewportCommand};

impl App {
    /// Quit dust, on every system.
    pub(super) fn quit(&mut self, ctx: &egui::Context) {
        self.quitting = true;
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }

    /// The window was asked to close, and only it: on macOS an app goes on without
    /// its window until it's told to quit.
    fn only_the_window_closes(&self, ctx: &egui::Context) -> bool {
        cfg!(target_os = "macos") && !self.quitting && ctx.input(|i| i.viewport().close_requested())
    }

    /// Hide dust in place of closing its window: the music plays on, and the Dock
    /// icon brings it back.
    pub(super) fn close_tick(&mut self, ctx: &egui::Context) {
        if self.only_the_window_closes(ctx) {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            appkit::hide_app();
        }
    }

    /// Save where the window is when that changed. The mini player and full screen
    /// have places of their own, which aren't for the next start.
    pub(super) fn keep_place(&mut self, ctx: &egui::Context) {
        if !cfg!(target_os = "macos") || self.mini_player.is_some() || self.stage.is_some() || self.mini_player_after_stage.is_some() {
            return;
        }
        let (place, fullscreen) = ctx.input(|i| (i.viewport().outer_rect, i.viewport().fullscreen == Some(true)));
        if !fullscreen && place.is_some() && place != self.place {
            self.place = place;
            appkit::save_place();
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::app::testing::TestApp;
    use eframe::egui::{RawInput, ViewportEvent, ViewportId};

    #[test]
    fn the_red_button_quits_only_where_apps_do() {
        let mut t = TestApp::new("");
        let ctx = t.ctx.clone();
        let mut asked = RawInput::default();
        asked.viewports.entry(ViewportId::ROOT).or_default().events.push(ViewportEvent::Close);
        let hides = |t: &TestApp, input: &RawInput| {
            let mut hides = false;
            ctx.run_ui(input.clone(), |ui| hides |= t.app.only_the_window_closes(ui.ctx())).textures_delta.clear();
            hides
        };
        assert!(!hides(&t, &RawInput::default()), "nothing asked");
        assert_eq!(hides(&t, &asked), cfg!(target_os = "macos"));
        t.app.quit(&t.ctx);
        assert!(!hides(&t, &asked), "quitting quits");
    }
}
