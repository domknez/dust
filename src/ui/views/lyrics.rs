//! Lyrics page: the playing track's lyrics in the main area, the sung line lit in
//! lime and kept in view when they're synced; click a line to jump there. Back (or
//! the lyrics button again, or Esc) returns to the page before.

use crate::model::{Lyrics, TrackId};
use crate::player::{Cmd, State, Status};
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::load::Load;
use crate::ui::style::{colors, eased, typography as ty};
use crate::ui::widgets::text_left;

use eframe::egui::{self, Key, RichText, Sense, Ui, vec2};
use std::time::Duration;

/// How lyrics are set: on their page, or in the full-screen player.
pub(in crate::ui) struct LyricStyle {
    pub synced: ty::Text,
    pub plain: ty::Text,
    /// Lines wrap at this width, however wide the room.
    pub max_width: f32,
    /// Space between synced lines.
    pub gap: f32,
    pub scroll_bar: bool,
}

/// The lyrics page's.
const PAGE: LyricStyle = LyricStyle { synced: ty::LYRIC, plain: ty::LYRIC_PLAIN, max_width: 720.0, gap: 14.0, scroll_bar: true };

/// Repaint at least this often while synced lyrics play.
const MAX_WAIT: Duration = Duration::from_millis(500);

/// Lyrics of one track: loading, loaded (maybe none) or failed.
#[derive(Default)]
pub struct LyricsState {
    /// The track these are for.
    track: Option<TrackId>,
    loaded: Load<Option<Lyrics>>,
    /// The line last scrolled into view, so it scrolls only when the line changes.
    scrolled_to: Option<usize>,
}

impl LyricsState {
    /// The page was opened again: bring the sung line back into view.
    pub fn reopened(&mut self) {
        self.scrolled_to = None;
    }
}

impl App {
    pub(in crate::ui) fn lyrics_page(&mut self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Escape)) {
            acts.push(Action::Back);
        }
        let p = colors();
        let head = ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover()).0;
        let (title, by) = match &st.track {
            Some(track) => (track.title.as_str(), track.artist.as_str()),
            None => ("Lyrics", ""),
        };
        text_left(ui.painter(), head.min + vec2(0.0, 18.0), title, ty::PAGE_TITLE, p.text, head.width());
        text_left(ui.painter(), head.min + vec2(0.0, 50.0), by, ty::LEAD, p.dim, head.width());
        ui.add_space(18.0);
        let Some(track) = &st.track else {
            hint(ui, "Play something to see its lyrics");
            return;
        };
        if !track.is_song() {
            hint(ui, if track.is_radio() { "Radio stations don't have lyrics" } else { "Podcasts don't have lyrics" });
            return;
        }
        self.load_lyrics(&track.id);
        if !self.show_lyrics(ui, st, &PAGE, acts) {
            match &self.lyrics.loaded {
                Load::Idle | Load::Loading(_) => hint(ui, "Loading lyrics…"),
                Load::Failed(e) => hint(ui, &format!("Couldn't load lyrics: {e}")),
                Load::Ready(_) => hint(ui, "No lyrics for this track"),
            }
        }
    }

    /// The lyrics of the track playing, if they're loaded ([`App::load_lyrics`]);
    /// false (nothing drawn) otherwise.
    pub(in crate::ui) fn show_lyrics(&mut self, ui: &mut Ui, st: &Status, style: &LyricStyle, acts: &mut Actions) -> bool {
        let LyricsState { track, loaded, scrolled_to } = &mut self.lyrics;
        if track.is_none() || track.as_ref() != st.track.as_ref().map(|t| &t.id) {
            return false;
        }
        match loaded {
            Load::Ready(Some(lyrics)) if lyrics.synced.is_empty() => plain(ui, lyrics, style),
            Load::Ready(Some(lyrics)) => synced(ui, st, lyrics, style, scrolled_to, acts),
            _ => return false,
        }
        true
    }

    /// Whether `track`'s lyrics are loaded, and it has some.
    pub(in crate::ui) fn lyrics_loaded(&self, track: &TrackId) -> bool {
        self.lyrics.track.as_ref() == Some(track) && matches!(self.lyrics.loaded, Load::Ready(Some(_)))
    }

    /// Fetch the lyrics of `track` unless they're loaded or loading.
    pub(in crate::ui) fn load_lyrics(&mut self, track: &TrackId) {
        let state = &mut self.lyrics;
        // Shown on the lyrics page; nothing else to do about an error.
        let _ = state.loaded.poll();
        if state.track.as_ref() == Some(track) {
            return;
        }
        let Some(client) = self.client.clone() else { return };
        *state = LyricsState { track: Some(track.clone()), ..Default::default() };
        let track = track.clone();
        state.loaded.start(&self.jobs, move || client.lyrics(&track));
    }
}

/// Synced lyrics, the sung line lit and kept in view (`scrolled_to`: the line last
/// scrolled to).
fn synced(ui: &mut Ui, st: &Status, lyrics: &Lyrics, style: &LyricStyle, scrolled_to: &mut Option<usize>, acts: &mut Actions) {
    let ms = (st.position * 1000.0) as u32;
    let current = lyrics.line_at(ms);
    let p = colors();
    let mut seek = None;
    scroll_area(style).show(ui, |ui| {
        ui.set_max_width(style.max_width);
        ui.spacing_mut().item_spacing.y = style.gap;
        for (i, line) in lyrics.synced.iter().enumerate() {
            let now = current == Some(i);
            let color = if now {
                p.accent
            } else if current.is_some_and(|c| i < c) {
                p.faint
            } else {
                p.dim
            };
            let text = if line.text.trim().is_empty() { "…" } else { &line.text };
            let font = style.synced.font();
            let resp = ui.add(egui::Label::new(RichText::new(text).font(font).color(color)).wrap().sense(Sense::click()));
            if resp.clicked() {
                seek = Some(line.at_ms);
            }
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            if now && *scrolled_to != Some(i) {
                let glide = egui::style::ScrollAnimation::duration(eased(ui.ctx(), 0.3));
                resp.scroll_to_me_animation(Some(egui::Align::Center), glide);
                *scrolled_to = Some(i);
            }
        }
        credits(ui, lyrics);
    });
    if let Some(at) = seek {
        acts.push(Action::Player(Cmd::Seek(at as f64 / 1000.0)));
    }
    // Wake up for the next line rather than on a fixed tick.
    if st.state == State::Playing {
        let next = lyrics.synced.get(current.map_or(0, |c| c + 1)).map(|l| l.at_ms.saturating_sub(ms));
        let wait = next.map_or(MAX_WAIT, |ms| Duration::from_millis(ms as u64).min(MAX_WAIT));
        ui.ctx().request_repaint_after(wait.max(Duration::from_millis(30)));
    }
}

fn plain(ui: &mut Ui, lyrics: &Lyrics, style: &LyricStyle) {
    scroll_area(style).show(ui, |ui| {
        ui.set_max_width(style.max_width);
        ui.spacing_mut().item_spacing.y = 6.0;
        for line in &lyrics.plain {
            if line.trim().is_empty() {
                ui.add_space(10.0);
            } else {
                ui.add(egui::Label::new(RichText::new(line).font(style.plain.font()).color(colors().text)).wrap());
            }
        }
        credits(ui, lyrics);
    });
}

fn scroll_area(style: &LyricStyle) -> egui::ScrollArea {
    let bar = if style.scroll_bar {
        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded
    } else {
        egui::scroll_area::ScrollBarVisibility::AlwaysHidden
    };
    egui::ScrollArea::vertical().auto_shrink([false, false]).scroll_bar_visibility(bar)
}

fn credits(ui: &mut Ui, lyrics: &Lyrics) {
    ui.add_space(24.0);
    let small = |ui: &mut Ui, text: String| {
        ui.add(egui::Label::new(RichText::new(text).font(ty::CAPTION.font()).color(colors().faint)).wrap());
    };
    if !lyrics.writers.is_empty() {
        small(ui, format!("Written by {}", lyrics.writers));
    }
    if !lyrics.copyright.is_empty() {
        small(ui, lyrics.copyright.clone());
    }
    ui.add_space(16.0);
}

fn hint(ui: &mut Ui, text: &str) {
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(text).color(colors().dim).font(ty::TITLE.font()));
    });
}
