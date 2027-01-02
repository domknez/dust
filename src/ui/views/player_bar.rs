//! Player bar, one row: now playing on the left; transport, times and progress in
//! the middle; full screen, lyrics, queue, podcast speed (for an episode), the ⋯ menu, output
//! and volume on the right.

use crate::model::{Likeable, Track, TrackId};
use crate::player::{Cmd, Repeat, State, Status};
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::format::mmss;
use crate::ui::radio_song::{self, Lookup};
use crate::ui::state::{Coll, View};
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, metrics, radius, typography as ty};
use crate::ui::views::output_picker;
use crate::ui::views::sleep_timer;
use crate::ui::widgets::{self, NowPlayingMenu, NowPlayingOffer, TrackMenu, text_left};
use eframe::egui::{self, Align2, PopupCloseBehavior, Rect, RectAlign, Sense, Ui, UiBuilder, Vec2, pos2, vec2};
use std::time::Duration;

/// Share of the bar width for the now-playing and the controls columns (capped).
const LEFT_SHARE: f32 = 0.22;
const LEFT_MAX: f32 = 280.0;
const RIGHT_SHARE: f32 = 0.27;
const RIGHT_MAX: f32 = 340.0;
const VOLUME_WIDTH: f32 = 64.0;
const VOLUME_ICON: f32 = 16.0;
/// Gap between the buttons on the right, and between the columns.
const SPACING: f32 = 4.0;
const COLUMN_GAP: f32 = 20.0;
/// The full screen, lyrics and queue buttons.
const TOGGLE: f32 = 32.0;
/// The least the middle keeps when the right column grows for a speaker's name: the
/// transport, both times and some progress bar.
const CENTER_MIN: f32 = TRANSPORT_WIDTH + 14.0 + 2.0 * TIME_WIDTH + 120.0;
/// Shuffle, previous, play/pause, next and repeat.
const TRANSPORT_WIDTH: f32 = 204.0;
/// The podcast speed menu.
const SPEED_MENU_WIDTH: f32 = 120.0;
/// Room for "12:34" on each side of the progress bar.
const TIME_WIDTH: f32 = 40.0;
/// Progress refresh while playing.
pub(in crate::ui) const TICK: Duration = Duration::from_millis(500);

impl App {
    pub(in crate::ui) fn player_bar(&mut self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        let full = ui.max_rect();
        ui.painter().hline(full.x_range(), full.top(), egui::Stroke::new(1.0, colors().line));
        let left = Rect::from_min_max(full.min, pos2(full.left() + (full.width() * LEFT_SHARE).min(LEFT_MAX), full.bottom()));
        // A speaker still playing keeps its button, to switch back from it.
        let output = self.prefs.airplay || st.output != crate::output::Output::Local.name();
        let buttons = self.buttons_width(ui, st);
        // Never narrower than its buttons, and wider for a speaker's whole name while
        // the middle keeps room for its times.
        let least = volume_width() + buttons + if output { SPACING + output_picker::BUTTON_HEIGHT } else { 0.0 };
        let wanted = if output { least - output_picker::BUTTON_HEIGHT + output_picker::output_button_width(ui, st) } else { least };
        let most = full.width() - left.width() - 2.0 * COLUMN_GAP - CENTER_MIN;
        let width = (full.width() * RIGHT_SHARE).min(RIGHT_MAX).max(least).max(wanted.min(most));
        let right = Rect::from_min_max(pos2(full.right() - width, full.top()), full.max);
        let center = Rect::from_min_max(pos2(left.right() + COLUMN_GAP, full.top()), pos2(right.left() - COLUMN_GAP, full.bottom()));

        self.now_playing(ui, left, st, acts);
        ui.scope_builder(UiBuilder::new().max_rect(center), |ui| self.transport_row(ui, center, st, acts));
        ui.scope_builder(UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.spacing_mut().item_spacing.x = SPACING;
            self.volume(ui, st, acts);
            ui.add_space(6.0);
            if output {
                // The speaker's name gets what the buttons beside it leave.
                let room = ui.available_width() - SPACING - buttons;
                self.output_button(ui, st, room, acts);
            }
            // ⋯ (sleep timer, mini player), with the timer's countdown in front of it.
            self.more_button(ui, st, acts);
            if st.track.as_ref().is_some_and(Track::is_episode) {
                self.speed_button(ui, acts);
            }
            if toggle_button(ui, Icon::Queue, self.side_panel.is_some()).on_hover_text("Queue and history").clicked() {
                acts.push(Action::TogglePanel);
            }
            let hint = format!("Full screen ({})", crate::ui::shortcuts::label(&crate::ui::shortcuts::STAGE));
            if toggle_button(ui, Icon::Expand, false).on_hover_text(hint).clicked() {
                acts.push(Action::ToggleStage);
            }
            if self.prefs.lyrics && toggle_button(ui, Icon::Lyrics, self.browse.view == View::Lyrics).on_hover_text("Lyrics").clicked() {
                acts.push(Action::ToggleLyrics);
            }
        });
        if st.state == State::Playing {
            ui.ctx().request_repaint_after(TICK);
        }
    }

    /// How wide the buttons left of the speaker's are, with the gaps between them.
    fn buttons_width(&self, ui: &Ui, st: &Status) -> f32 {
        let mut width = sleep_timer::more_width(ui, st, SPACING) + 2.0 * (SPACING + TOGGLE);
        if st.track.as_ref().is_some_and(Track::is_episode) {
            width += SPACING + speed_width(ui, &speed_label(self.prefs.podcast_speed));
        }
        if self.prefs.lyrics {
            width += SPACING + TOGGLE;
        }
        width
    }

    /// "1.5×": how fast episodes play; a click picks another speed.
    fn speed_button(&self, ui: &mut Ui, acts: &mut Actions) {
        let p = colors();
        let speed = self.prefs.podcast_speed;
        let label = speed_label(speed);
        let color = if speed == 1.0 { p.dim } else { p.accent };
        let (rect, resp) = ui.allocate_exact_size(vec2(speed_width(ui, &label), 30.0), Sense::click());
        widgets::button_named(&resp, &format!("Podcast speed: {label}"));
        if resp.hovered() {
            ui.painter().rect_filled(rect, egui::CornerRadius::same(radius::ROW), p.hover);
        }
        ui.painter().text(rect.center(), Align2::CENTER_CENTER, &label, ty::META.font(), color);
        let resp = resp.on_hover_text("Podcast speed").on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::menu(&resp).width(SPEED_MENU_WIDTH).frame(widgets::popover_frame(ui.ctx())).show(|ui| {
            ui.set_width(SPEED_MENU_WIDTH);
            for choice in crate::settings::PODCAST_SPEEDS {
                if widgets::menu_row(ui, None, &speed_label(choice), None, choice == speed, p.text).clicked() {
                    acts.push(Action::PodcastSpeed(choice));
                    ui.close();
                }
            }
        });
    }

    /// The track playing: cover, title, artists, the heart and + (add to a playlist);
    /// a right-click anywhere on it opens its menu.
    fn now_playing(&mut self, ui: &mut Ui, area: Rect, st: &Status, acts: &mut Actions) {
        let shown = ui
            .scope_builder(UiBuilder::new().max_rect(area), |ui| {
                // Everything here is painted at fixed spots, which doesn't grow the
                // scope; claim the whole area so a right-click anywhere on it counts.
                ui.expand_to_include_rect(area);
                self.now_playing_track(ui, area, st, acts);
            })
            .response;
        if let Some(track) = &st.track {
            let found = self.radio_song.found(st).filter(|_| self.prefs.radio_songs).cloned();
            match found {
                // The song a station plays, found in the source: its menu.
                Some(song) => self.now_playing_menu(&shown, &song, acts),
                None if track.is_radio() => radio_song_menu(&shown, st, acts),
                None => self.now_playing_menu(&shown, track, acts),
            }
        }
    }

    fn now_playing_track(&mut self, ui: &mut Ui, area: Rect, st: &Status, acts: &mut Actions) {
        let art_size = metrics::NOW_PLAYING_ART;
        if let Some(track) = &st.track {
            let art = Rect::from_min_size(pos2(area.left(), area.center().y - art_size / 2.0), Vec2::splat(art_size));
            widgets::cover(ui, &mut self.covers, track.art.as_ref(), metrics::NOW_PLAYING_PX, art, radius::ROW);
            let x = art.right() + 14.0;
            // Room for the text, leaving space for the heart and +.
            let width = area.right() - 62.0 - x;
            // Heart right after the title or artist, whichever is longer.
            let text_width =
                |text: &str, style: ty::Text| ui.painter().layout_no_wrap(text.to_string(), style.font(), colors().text).size().x;
            let used = text_width(&track.title, ty::TITLE.strong()).max(text_width(&track.artist, ty::SECONDARY)).min(width);
            let heart = pos2(x + used + 22.0, area.center().y);
            // Episodes and stations can't be liked; the song a station plays can.
            if track.is_song() {
                let what = Likeable::Track(track.id.clone());
                let liked = self.library.likes.likes.contains(&what);
                if widgets::heart_at(ui, heart, "now-playing", liked, 16.0).clicked() {
                    acts.push(Action::ToggleLike(what));
                }
                self.add_button(ui, pos2(heart.x + 26.0, heart.y), track, acts);
            } else if self.prefs.radio_songs
                && let Some(lookup) = self.radio_song.lookup(st)
            {
                self.radio_song_heart(ui, heart, lookup, st, acts);
            }
            // Cover and title open the album (an episode's podcast).
            let album = Coll::origin_of(track);
            let cover =
                ui.interact(art, ui.scope_id().with("now-playing-cover"), if album.is_some() { Sense::click() } else { Sense::hover() });
            if let Some(album) = &album {
                widgets::button_named(&cover, &format!("Open {}", album.title));
            }
            let title_pos = pos2(x, area.center().y - 9.0);
            let title_clicked = match &album {
                Some(_) => widgets::text_link(
                    ui,
                    "now-playing-title",
                    title_pos,
                    &track.title,
                    ty::TITLE.strong(),
                    colors().text,
                    colors().text,
                    width,
                )
                .0
                .clicked(),
                None => {
                    text_left(ui.painter(), title_pos, &track.title, ty::TITLE.strong(), colors().text, width);
                    false
                }
            };
            if let Some(album) = album
                && (title_clicked || cover.on_hover_cursor(egui::CursorIcon::PointingHand).clicked())
            {
                acts.push(Action::OpenCollection(album));
            }
            let pos = pos2(x, area.center().y + 11.0);
            if let (Some(artist), _) =
                widgets::artist_links(ui, pos, &track.artists, &track.artist, ty::SECONDARY, colors().dim, colors().text, width)
            {
                acts.push(Action::OpenArtist(artist));
            }
            let text = Rect::from_min_max(pos2(x, area.center().y - 20.0), pos2(x + used, area.center().y + 20.0));
            widgets::track_details(ui, text, ui.scope_id().with("now-playing-details"), track);
        } else {
            let art = Rect::from_min_size(pos2(area.left(), area.center().y - art_size / 2.0), Vec2::splat(art_size));
            widgets::cover(ui, &mut self.covers, None, metrics::NOW_PLAYING_PX, art, radius::ROW);
            if st.state != State::Loading {
                let at = pos2(art.right() + 14.0, area.center().y);
                text_left(ui.painter(), at, "Nothing playing", ty::SECONDARY, colors().dim, area.right() + COLUMN_GAP / 2.0 - at.x);
            }
        }
        if st.state == State::Loading {
            let spot = Rect::from_center_size(pos2(area.left() + art_size / 2.0, area.center().y), Vec2::splat(art_size));
            ui.put(spot, egui::Spinner::new().size(20.0));
        }
    }

    /// The heart on the song a station plays: dim while it's looked up, faint
    /// when the source hasn't got it; found, a click loves it and saves it to the
    /// Crate (and + adds it to a playlist).
    fn radio_song_heart(&self, ui: &mut Ui, center: egui::Pos2, lookup: Lookup, st: &Status, acts: &mut Actions) {
        let source = self.client.as_ref().map_or("the source", |c| c.id().name);
        match lookup {
            Lookup::Found(song) => {
                let liked = self.library.likes.likes.contains(&Likeable::Track(song.id.clone()));
                let tip = if liked {
                    format!("{} – {}: loved on {source}", song.artist, song.title)
                } else {
                    format!("Love {} – {} on {source} and save it to your Crate", song.artist, song.title)
                };
                if widgets::heart_at(ui, center, "now-playing", liked, 16.0).on_hover_text(tip).clicked() {
                    acts.push(Action::LoveRadioSong(song.clone(), radio_song::station(st)));
                }
                self.add_button(ui, pos2(center.x + 26.0, center.y), song, acts);
            }
            Lookup::Looking | Lookup::Missing => {
                let (tip, alpha) = match lookup {
                    Lookup::Looking => (format!("Looking for this song on {source}…"), 0.5),
                    _ => (format!("Not on {source}. Right-click to save its name to your Crate"), 0.3),
                };
                let rect = Rect::from_center_size(center, Vec2::splat(28.0));
                ui.interact(rect, ui.scope_id().with("radio-song-heart"), Sense::hover()).on_hover_text(tip);
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(center, Vec2::splat(16.0)),
                    Icon::HeartOutline,
                    colors().dim.gamma_multiply(alpha),
                );
            }
        }
    }

    /// + by the heart: pick a playlist for the track playing, typing to find it.
    fn add_button(&self, ui: &mut Ui, center: egui::Pos2, track: &Track, acts: &mut Actions) {
        let filter = ui.scope_id().with("now-playing-playlist-filter");
        let rect = Rect::from_center_size(center, Vec2::splat(24.0));
        let resp = ui.interact(rect, ui.scope_id().with("now-playing-add"), Sense::click());
        widgets::button_named(&resp, "Add to playlist");
        let color = if resp.hovered() { colors().text } else { colors().dim };
        icons::paint(ui.painter(), Rect::from_center_size(center, Vec2::splat(15.0)), Icon::Plus, color);
        if resp.clicked() {
            ui.data_mut(|d| d.remove::<String>(filter));
        }
        let resp = resp.on_hover_text("Add to playlist").on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut pick = None;
        egui::Popup::menu(&resp).width(240.0).align(RectAlign::TOP_START).close_behavior(PopupCloseBehavior::CloseOnClickOutside).show(
            |ui| {
                pick = widgets::playlist_picker(ui, self.playlist_choices(), Some(filter));
                if pick.is_some() {
                    ui.close();
                }
            },
        );
        if let Some(choice) = pick {
            acts.push(Action::TrackMenu(vec![track.clone()], choice));
        }
    }

    /// The right-click menu of the track playing, on `shown` (where the player bar
    /// draws it). Not in the mini player: its window is too short for a menu.
    fn now_playing_menu(&self, shown: &egui::Response, track: &Track, acts: &mut Actions) {
        let episode = track.is_episode();
        let offer = NowPlayingOffer {
            liked: (!episode).then(|| self.library.likes.likes.contains(&Likeable::Track(track.id.clone()))),
            mix: !episode && self.features().track_mix,
            artist: !episode && !track.artists.is_empty(),
            album: Coll::origin_of(track).map(|_| if episode { "Go to podcast" } else { "Go to album" }),
        };
        let mut pick = None;
        shown.container_context_menu(|ui| pick = widgets::now_playing_menu(ui, self.playlist_choices(), offer));
        let action = match pick {
            None => None,
            Some(NowPlayingMenu::Track(choice)) => Some(Action::TrackMenu(vec![track.clone()], choice)),
            Some(NowPlayingMenu::Like) => Some(Action::ToggleLike(Likeable::Track(track.id.clone()))),
            Some(NowPlayingMenu::Artist) => track.artists.first().cloned().map(Action::OpenArtist),
            Some(NowPlayingMenu::Album) => Coll::origin_of(track).map(Action::OpenCollection),
        };
        acts.extend(action);
    }

    /// ⌘D / Ctrl+D: the track playing goes into the playlist tracks were added to
    /// last.
    pub(in crate::ui) fn add_to_recent_shortcut(&mut self, ctx: &egui::Context, st: &Status, acts: &mut Actions) {
        if !ctx.input_mut(|i| i.consume_shortcut(&crate::ui::shortcuts::ADD_TO_RECENT)) {
            return;
        }
        let Some(track) = st.track.as_ref().filter(|t| t.is_song()) else { return };
        let recent = self.prefs.recent_playlists.iter().find_map(|id| self.library.playlists.iter().find(|p| p.owned && p.id == *id));
        match recent {
            Some(playlist) => acts.push(Action::TrackMenu(vec![track.clone()], TrackMenu::AddTo(playlist.clone()))),
            None => self.toasts.info(
                ctx,
                format!(
                    "{} adds to the playlist you used last. Pick one with + first",
                    crate::ui::shortcuts::label(&crate::ui::shortcuts::ADD_TO_RECENT)
                ),
            ),
        }
    }

    /// Transport buttons, then elapsed time, the progress bar and the length; the
    /// bar gives way first when space runs out.
    fn transport_row(&mut self, ui: &mut Ui, area: Rect, st: &Status, acts: &mut Actions) {
        let cy = area.center().y;
        let controls = Rect::from_min_size(pos2(area.left(), cy - 20.0), vec2(TRANSPORT_WIDTH.min(area.width()), 40.0));
        transport_buttons(ui, controls, st, true, acts);
        let (start, end) = (controls.right() + 14.0, area.right());
        if end - start < 2.0 * TIME_WIDTH + 60.0 {
            return;
        }
        if st.track.as_ref().is_some_and(Track::is_radio) {
            live_label(ui, pos2(start, cy), Align2::LEFT_CENTER);
            return;
        }
        let duration = st.track.as_ref().map_or(0.0, |t| t.duration as f64);
        let position = self.seek_drag.map(|f| f as f64 * duration).unwrap_or(st.position).min(duration);
        let (font, color) = (ty::META.font(), colors().dim);
        ui.painter().text(pos2(start + TIME_WIDTH, cy), Align2::RIGHT_CENTER, mmss(position), font.clone(), color);
        ui.painter().text(pos2(end - TIME_WIDTH, cy), Align2::LEFT_CENTER, mmss(duration), font, color);
        let slider = Rect::from_min_max(pos2(start + TIME_WIDTH + 10.0, cy - 13.0), pos2(end - TIME_WIDTH - 10.0, cy + 13.0));
        self.seek_slider(ui, slider, st, acts);
    }

    /// Click or drag to seek; the position follows the drag until release.
    /// Nothing for a radio station, which plays live.
    pub(in crate::ui) fn seek_slider(&mut self, ui: &mut Ui, slider: Rect, st: &Status, acts: &mut Actions) {
        if st.track.as_ref().is_some_and(Track::is_radio) {
            return;
        }
        let duration = st.track.as_ref().map_or(0.0, |t| t.duration as f64);
        let position = self.seek_drag.map(|f| f as f64 * duration).unwrap_or(st.position).min(duration);
        ui.scope_builder(UiBuilder::new().max_rect(slider), |ui| {
            let mut fraction = if duration > 0.0 { (position / duration) as f32 } else { 0.0 };
            let seed = st.track.as_ref().map_or(0, |t| wave_seed(&t.id));
            let mut resp = widgets::wave_slider(ui, &mut fraction, slider.width(), seed, duration > 0.0);
            widgets::slider_named(ui, &mut resp, "Position", &position_said(position, duration), &mut fraction);
            self.seek_with(&resp, Some(fraction), duration, acts);
        });
    }

    /// A seek bar's response: dragging shows where (`fraction` of `duration`)
    /// without seeking yet; letting go, or a click, seeks there.
    pub(in crate::ui) fn seek_with(&mut self, resp: &egui::Response, fraction: Option<f32>, duration: f64, acts: &mut Actions) {
        if duration <= 0.0 {
            return;
        }
        if resp.dragged()
            && let Some(f) = fraction
        {
            self.seek_drag = Some(f);
        }
        // Changed without a drag: moved by a screen reader.
        if (resp.drag_stopped() || resp.clicked() || (resp.changed() && !resp.dragged()))
            && let Some(f) = fraction.or(self.seek_drag)
        {
            acts.push(Action::Player(Cmd::Seek(f as f64 * duration)));
            self.seek_drag = None;
        }
    }

    /// The volume slider, `width` wide: the volume follows it while dragged, and
    /// the player's own shows again once it's let go.
    pub(in crate::ui) fn volume_slider(&mut self, ui: &mut Ui, st: &Status, width: f32, acts: &mut Actions) -> f32 {
        let mut volume = self.volume_drag.unwrap_or(st.volume);
        let mut resp = widgets::thin_slider(ui, &mut volume, width, true, false);
        widgets::slider_named(ui, &mut resp, "Volume", &format!("{:.0}%", volume * 100.0), &mut volume);
        if resp.changed() {
            self.volume_drag = Some(volume);
            acts.push(Action::Player(Cmd::Volume(volume)));
        }
        if resp.drag_stopped() || (!resp.dragged() && !resp.hovered() && self.volume_drag.is_some()) {
            self.volume_drag = None;
        }
        volume
    }

    fn volume(&mut self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        let volume = self.volume_slider(ui, st, VOLUME_WIDTH, acts);
        let muted = volume <= 0.001;
        if widgets::icon_button(ui, if muted { Icon::Mute } else { Icon::Volume }, VOLUME_ICON, colors().dim)
            .on_hover_text(if muted { "Unmute" } else { "Mute" })
            .clicked()
        {
            if muted {
                acts.push(Action::Player(Cmd::Volume(self.unmuted_volume.max(0.1))));
            } else {
                self.unmuted_volume = volume;
                acts.push(Action::Player(Cmd::Volume(0.0)));
            }
        }
    }
}

/// Previous, play/pause and next, laid out left to right in `controls`; with
/// `modes`, between shuffle and repeat.
pub(super) fn transport_buttons(ui: &mut Ui, controls: Rect, st: &Status, modes: bool, acts: &mut Actions) {
    ui.scope_builder(UiBuilder::new().max_rect(controls).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        if modes {
            let hint = if st.shuffle { "Shuffle off" } else { "Shuffle" };
            if mode_button(ui, Icon::Shuffle, st.shuffle).on_hover_text(hint).clicked() {
                acts.push(Action::Shuffle(!st.shuffle));
            }
            ui.add_space(4.0);
        }
        if widgets::icon_button(ui, Icon::Prev, 16.0, colors().dim).accessible_name("Previous").clicked() {
            acts.push(Action::Player(Cmd::Prev));
        }
        if widgets::play_button(ui, matches!(st.state, State::Playing | State::Loading), 40.0).clicked() {
            acts.push(Action::Player(Cmd::Toggle));
        }
        if widgets::icon_button(ui, Icon::Next, 16.0, colors().dim).accessible_name("Next").clicked() {
            acts.push(Action::Player(Cmd::Next));
        }
        if modes {
            ui.add_space(4.0);
            let (icon, hint) = match st.repeat {
                Repeat::Off => (Icon::Repeat, "Repeat"),
                Repeat::All => (Icon::Repeat, "Repeat one"),
                Repeat::One => (Icon::RepeatOne, "Repeat off"),
            };
            if mode_button(ui, icon, st.repeat != Repeat::Off).on_hover_text(hint).clicked() {
                acts.push(Action::Repeat(st.repeat.next()));
            }
        }
    });
}

/// Where a track is, for screen readers: "1:07 of 3:52".
pub(super) fn position_said(position: f64, duration: f64) -> String {
    format!("{} of {}", mmss(position), mmss(duration))
}

/// Shuffle / repeat: lime while on.
fn mode_button(ui: &mut Ui, icon: Icon, on: bool) -> egui::Response {
    let p = colors();
    widgets::icon_button(ui, icon, 16.0, if on { p.accent } else { p.dim })
}

/// Queue / lyrics: a raised square behind the icon while its panel or page is open.
fn toggle_button(ui: &mut Ui, icon: Icon, on: bool) -> egui::Response {
    let p = colors();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(TOGGLE), egui::Sense::click());
    widgets::button_named(&resp, "");
    if on {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(radius::ROW), p.raised);
    }
    let color = if on || resp.hovered() { p.text } else { p.dim };
    icons::paint(ui.painter(), Rect::from_center_size(rect.center(), Vec2::splat(17.0)), icon, color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The seed of a track's waveform: its number on Deezer, a stable hash (64-bit
/// FNV-1a) of a server's id, so each track keeps its shape.
fn wave_seed(id: &TrackId) -> u64 {
    id.as_str().parse().unwrap_or_else(|_| {
        let hash = id.as_str().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
        hash.max(1)
    })
}

/// "1.5×", "1×".
/// The volume's slider and button, and the gap before what's left of them.
fn volume_width() -> f32 {
    VOLUME_WIDTH + SPACING + widgets::icon_button_width(VOLUME_ICON) + 6.0
}

fn speed_width(ui: &Ui, label: &str) -> f32 {
    ui.painter().layout_no_wrap(label.to_string(), ty::META.font(), colors().dim).size().x + 16.0
}

pub fn speed_label(speed: f32) -> String {
    format!("{speed}×")
}

/// "● LIVE" where a track's times would be, for a radio station.
pub(in crate::ui) fn live_label(ui: &Ui, at: egui::Pos2, align: Align2) {
    ui.painter().text(at, align, "● LIVE", ty::META.font(), colors().accent);
}
/// The right-click menu of a station whose song isn't (yet) found in the source:
/// keep the song's name in the Crate, or look for it.
fn radio_song_menu(shown: &egui::Response, st: &Status, acts: &mut Actions) {
    let Some(live) = st.live.as_deref() else { return };
    let (artist, title) = crate::radio::split_title(live);
    let song = artist.map_or_else(|| title.to_string(), |artist| format!("{artist} – {title}"));
    let station = Some(radio_song::station(st)).filter(|s| !s.is_empty());
    shown.container_context_menu(|ui| {
        let p = colors();
        if widgets::crate_offered(ui)
            && widgets::menu_row(ui, Some(Icon::Crate), "Save to Crate", Some("As a note, to look for later"), false, p.text).clicked()
        {
            let note = station.as_ref().map_or_else(|| song.clone(), |station| format!("{song} (heard on {station})"));
            acts.push(Action::CrateNote(note));
            ui.close();
        }
        if widgets::menu_row(ui, Some(Icon::Search), "Search for this song", None, false, p.text).clicked() {
            acts.push(Action::SearchFor(artist.map_or_else(|| title.to_string(), |artist| format!("{artist} {title}"))));
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::testing::{TestApp, track};

    /// The rects of what can be clicked in the player bar of a `width` wide window.
    fn bar(t: &mut TestApp, st: &Status, width: f32) -> Vec<Rect> {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(width, metrics::PLAYER_BAR_HEIGHT));
        let mut acts = Actions::default();
        for _ in 0..2 {
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let mut out = t.ctx.clone().run_ui(input, |ui| t.app.player_bar(ui, st, &mut acts));
            out.textures_delta.clear();
        }
        t.ctx.viewport(|v| {
            v.prev_pass.widgets.layers().flat_map(|(_, w)| w.iter()).filter(|w| w.sense.senses_click()).map(|w| w.rect).collect()
        })
    }

    #[test]
    fn a_long_speaker_name_never_runs_into_the_times() {
        let mut t = TestApp::new("lyrics=true\nairplay=true");
        let mut st = Status { track: Some(track(1, true)), ..Default::default() };
        for speaker in ["Kitchen", "WiiM Living Room Speaker in the Big Room"] {
            st.output = speaker.to_string();
            for width in [metrics::MIN_WINDOW_SIZE[0], 900.0, 1180.0, 1600.0] {
                let rects = bar(&mut t, &st, width);
                for (i, a) in rects.iter().enumerate() {
                    for b in &rects[i + 1..] {
                        assert!(a.intersect(*b).area() < 1.0, "{speaker} at {width}: {a:?} and {b:?} overlap");
                    }
                }
                assert!(rects.iter().all(|r| r.left() >= 0.0 && r.right() <= width + 0.5), "{speaker} at {width}: in the window");
                // The seek bar, where there's room for it and the times: the first wider
                // than a button in the middle (the volume's slider isn't).
                let middle = (width * LEFT_SHARE).min(LEFT_MAX);
                let wide = rects.iter().copied().filter(|r| r.left() > middle && r.width() > VOLUME_WIDTH);
                let Some(seek) = wide.min_by(|a, b| a.left().total_cmp(&b.left())) else {
                    assert!(width < 1000.0, "{speaker} at {width}: a seek bar");
                    continue;
                };
                let end_time = seek.right() + 10.0 + TIME_WIDTH;
                let first = rects.iter().filter(|r| r.left() > seek.right()).map(|r| r.left()).fold(f32::INFINITY, f32::min);
                assert!(first >= end_time, "{speaker} at {width}: a button at {first}, the time ends at {end_time}");
            }
        }
    }

    #[test]
    fn each_track_keeps_its_waveform() {
        assert_eq!(wave_seed(&TrackId::from(3135556)), 3135556, "a Deezer number is its own seed");
        let server = TrackId::new("qPyR7XLJOiu93qWw1n06xy");
        assert_eq!(wave_seed(&server), wave_seed(&TrackId::new("qPyR7XLJOiu93qWw1n06xy")), "the same id, the same shape");
        assert_ne!(wave_seed(&server), wave_seed(&TrackId::new("other")));
        assert_ne!(wave_seed(&TrackId::new("")), 0);
    }
}
