//! Full-screen player: the cover large over a background in its colour, the track,
//! progress and transport under it, and the lyrics beside it when it has some. The
//! controls and the pointer fade away while the mouse rests. ⌘⇧F (or the player
//! bar's button) comes and goes; Esc leaves.

use super::lyrics::LyricStyle;
use super::player_bar::{TICK, transport_buttons};
use crate::player::{State, Status};
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::format::mmss;
use crate::ui::shortcuts;
use crate::ui::state::Coll;
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, eased, metrics, typography as ty};
use crate::ui::widgets::{self, text_left};
use eframe::egui::{self, Align2, Color32, Key, Rect, Sense, Ui, UiBuilder, Vec2, ViewportCommand, pos2, vec2};
use std::time::{Duration, Instant};

/// The controls fade after the mouse rests this long.
const IDLE: Duration = Duration::from_secs(3);
/// How much of the cover's colour goes into the background.
const TINT: f32 = 0.32;
const TRANSPORT_WIDTH: f32 = 204.0;
const VOLUME_WIDTH: f32 = 140.0;

const LYRICS: LyricStyle =
    LyricStyle { synced: ty::STAGE_LYRIC, plain: ty::STAGE_LYRIC_PLAIN, max_width: 760.0, gap: 20.0, scroll_bar: false };

/// The longest wait for the window to be out of full screen.
const EXIT_WAIT: Duration = Duration::from_secs(3);

/// The full-screen player, while it shows.
pub struct Stage {
    /// The window was full screen already, so it stays so on the way out.
    was_fullscreen: bool,
    /// The window's size before, which it's back to once out of full screen.
    window_size: Option<Vec2>,
    /// When the mouse last moved, and where it was.
    moved_at: Instant,
    pointer: Option<egui::Pos2>,
    /// The background's colour so far, kept while the next cover loads.
    tint: Option<Color32>,
}

/// Leaving full screen for the mini player: macOS animates it, and the window
/// can't be made borderless and small until it's done.
pub struct Waiting {
    /// The size the window comes back to; None: as soon as it says it's out.
    size: Option<Vec2>,
    since: Instant,
}

impl App {
    /// Show the full-screen player, or leave it (and full screen, unless the window
    /// was full screen before).
    pub(in crate::ui) fn toggle_stage(&mut self, ctx: &egui::Context) {
        // Its own scroll area: bring the sung line into view there.
        self.lyrics.reopened();
        match self.stage.take() {
            Some(stage) => {
                if !stage.was_fullscreen {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(false));
                }
            }
            None => {
                if self.mini_player.is_some() {
                    self.toggle_mini_player(ctx);
                }
                let (was_fullscreen, window_size) =
                    ctx.input(|i| (i.viewport().fullscreen.unwrap_or(false), i.viewport().inner_rect.map(|r| r.size())));
                self.stage = Some(Stage { was_fullscreen, window_size, moved_at: Instant::now(), pointer: None, tint: None });
                if !was_fullscreen {
                    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(true));
                }
            }
        }
    }

    /// Leave the full-screen player for the mini player: once out of full screen,
    /// so the mini player keeps the window's own size to go back to.
    pub(in crate::ui) fn stage_to_mini_player(&mut self, ctx: &egui::Context) {
        let size = self.stage.as_ref().filter(|s| !s.was_fullscreen).and_then(|s| s.window_size);
        self.toggle_stage(ctx);
        self.mini_player_after_stage = Some(Waiting { size, since: Instant::now() });
    }

    /// ⌘⇧F / Ctrl+Shift+F comes and goes; Esc leaves. Also the mini player asked for
    /// on the stage, once the window is out of full screen.
    pub(in crate::ui) fn stage_shortcut(&mut self, ctx: &egui::Context, acts: &mut Actions) {
        if let Some(waiting) = &self.mini_player_after_stage {
            // Out when it says so and (winit says so early) back at its size.
            let (fullscreen, size) = ctx.input(|i| (i.viewport().fullscreen == Some(true), i.viewport().inner_rect.map(|r| r.size())));
            let back = waiting.size.is_none_or(|want| size.is_some_and(|now| (now - want).length() < 2.0));
            if (!fullscreen && back) || waiting.since.elapsed() > EXIT_WAIT {
                self.mini_player_after_stage = None;
                if self.stage.is_none() && self.mini_player.is_none() {
                    self.toggle_mini_player(ctx);
                }
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
        let toggle = ctx.input_mut(|i| i.consume_shortcut(&shortcuts::STAGE));
        let leave =
            self.stage.is_some() && !ctx.egui_wants_keyboard_input() && ctx.input_mut(|i| i.consume_key(Default::default(), Key::Escape));
        if toggle || leave {
            acts.push(Action::ToggleStage);
        }
    }

    pub(in crate::ui) fn stage(&mut self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        let full = ui.max_rect();
        let p = colors();
        let art = st.track.as_ref().and_then(|t| t.art.as_ref());
        let loaded = art.and_then(|a| self.covers.tint(a, metrics::STAGE_PX));
        let tint = match (self.stage.as_mut(), loaded) {
            (Some(stage), Some(tint)) => *stage.tint.insert(tint),
            (Some(stage), None) if art.is_some() => stage.tint.unwrap_or(p.bg),
            _ => p.bg,
        };
        // Lighter in the light theme, so the text keeps its contrast.
        let share = if crate::ui::style::palette::is_dark() { TINT } else { TINT / 3.0 };
        ui.painter().rect_filled(full, 0.0, animated(ui.ctx(), p.bg.lerp_to_gamma(tint, if tint == p.bg { 0.0 } else { share })));

        let shown = self.controls_shown(ui);
        let Some(track) = &st.track else {
            ui.painter().text(full.center(), Align2::CENTER_CENTER, "Nothing playing", ty::STAGE_ARTIST.font(), p.dim);
            self.leave_button(ui, full, shown, acts);
            return;
        };

        let lyrics = self.prefs.lyrics && track.is_song() && {
            self.load_lyrics(&track.id);
            self.lyrics_loaded(&track.id)
        };
        let pad = (full.width() * 0.06).clamp(32.0, 96.0);
        let column = if lyrics {
            Rect::from_min_max(full.min + Vec2::splat(pad), pos2(full.left() + full.width() * 0.42, full.bottom() - pad))
        } else {
            full.shrink(pad)
        };
        // The cover, then the title, artist, progress, times, transport and volume.
        // From the cover's bottom to the volume's: see the positions below.
        let below = 40.0 + 36.0 + 30.0 + 26.0 + 12.0 + 34.0 + 22.0 + 24.0 + 10.0;
        let side = (column.height() - below).min(column.width()).min(full.height() * 0.6).max(TRANSPORT_WIDTH);
        let top = column.center().y - (side + below) / 2.0;
        let cover = Rect::from_min_size(pos2(column.center().x - side / 2.0, top), Vec2::splat(side));
        widgets::cover(ui, &mut self.covers, art, metrics::STAGE_PX, cover, metrics::radius::CARD);
        if st.state == State::Loading {
            ui.put(cover, egui::Spinner::new().size(32.0));
        }

        let (x, width) = (cover.left(), cover.width());
        let title_y = cover.bottom() + 40.0;
        match Coll::origin_of(track) {
            Some(album) => {
                if widgets::text_link(ui, "stage-title", pos2(x, title_y), &track.title, ty::STAGE_TITLE, p.text, p.text, width).0.clicked()
                {
                    acts.push(Action::OpenCollection(album));
                }
            }
            None => {
                text_left(ui.painter(), pos2(x, title_y), &track.title, ty::STAGE_TITLE, p.text, width);
            }
        }
        let artist_y = title_y + 36.0;
        let (artist, _) =
            widgets::artist_links(ui, pos2(x, artist_y), &track.artists, &track.artist, ty::STAGE_ARTIST, p.dim, p.text, width);
        acts.extend(artist.map(Action::OpenArtist));

        ui.scope(|ui| {
            ui.multiply_opacity(shown);
            let bar = Rect::from_min_size(pos2(x, artist_y + 30.0), vec2(width, 26.0));
            // Faded out, nothing in it takes clicks.
            if shown > 0.0 {
                self.seek_slider(ui, bar, st, acts);
            }
            let duration = f64::from(track.duration);
            let position = self.seek_drag.map_or(st.position, |f| f as f64 * duration).min(duration);
            let times_y = bar.bottom() + 12.0;
            if track.is_radio() {
                super::player_bar::live_label(ui, pos2(x, times_y), Align2::LEFT_CENTER);
            } else {
                ui.painter().text(pos2(x, times_y), Align2::LEFT_CENTER, mmss(position), ty::META.font(), p.dim);
                ui.painter().text(pos2(cover.right(), times_y), Align2::RIGHT_CENTER, mmss(duration), ty::META.font(), p.dim);
            }
            let controls = Rect::from_center_size(pos2(cover.center().x, times_y + 34.0), vec2(TRANSPORT_WIDTH, 44.0));
            if shown > 0.0 {
                transport_buttons(ui, controls, st, true, acts);
            }
            let volume = Rect::from_center_size(pos2(cover.center().x, controls.bottom() + 24.0), vec2(VOLUME_WIDTH + 30.0, 20.0));
            ui.scope_builder(UiBuilder::new().max_rect(volume).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                icons::paint(ui.painter(), rect, Icon::Volume, p.dim);
                if shown > 0.0 {
                    self.volume_slider(ui, st, VOLUME_WIDTH, acts);
                }
            });
        });

        self.toasts.show(ui.ctx(), full);
        if lyrics {
            let area = Rect::from_min_max(pos2(column.right() + pad, full.top() + pad), pos2(full.right() - pad, full.bottom() - pad));
            ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
                self.show_lyrics(ui, st, &LYRICS, acts);
            });
        }
        self.leave_button(ui, full, shown, acts);
        if shown <= 0.0 {
            // Last, over the links' and lyrics' hand.
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
        }
        if st.state == State::Playing {
            ui.ctx().request_repaint_after(TICK);
        }
    }

    /// How much the controls show (0 to 1): fully while the mouse moves, fading
    /// once it rests (the pointer hides then too).
    fn controls_shown(&mut self, ui: &Ui) -> f32 {
        let Some(stage) = self.stage.as_mut() else { return 1.0 };
        let (pointer, busy) = ui.input(|i| (i.pointer.latest_pos(), i.pointer.any_down() || i.pointer.is_moving()));
        if busy || pointer != stage.pointer {
            stage.pointer = pointer;
            stage.moved_at = Instant::now();
        }
        let resting = stage.moved_at.elapsed() >= IDLE;
        if !resting {
            ui.ctx().request_repaint_after(IDLE.saturating_sub(stage.moved_at.elapsed()));
        }
        ui.ctx().animate_bool_with_time(egui::Id::unique("stage-controls"), !resting, eased(ui.ctx(), 0.4))
    }

    /// × in the top right corner.
    fn leave_button(&self, ui: &mut Ui, full: Rect, shown: f32, acts: &mut Actions) {
        if shown <= 0.0 {
            return;
        }
        let rect = Rect::from_center_size(full.right_top() + vec2(-36.0, 36.0), Vec2::splat(32.0));
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.multiply_opacity(shown);
            let hint = format!("Leave full screen ({}, Esc)", shortcuts::label(&shortcuts::STAGE));
            if widgets::icon_button(ui, Icon::Close, 16.0, colors().dim).on_hover_text(hint).clicked() {
                acts.push(Action::ToggleStage);
            }
        });
    }
}

/// `target`, eased into from the colour before (a new track's cover).
fn animated(ctx: &egui::Context, target: Color32) -> Color32 {
    let id = egui::Id::unique("stage-background");
    let time = eased(ctx, 0.8);
    let [r, g, b] = [0, 1, 2].map(|i| ctx.animate_value_with_time(id.with(i), f32::from(target[i]), time).round() as u8);
    Color32::from_rgb(r, g, b)
}
