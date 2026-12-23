//! The app's side of the [phone remote](crate::remote): turning it and party mode
//! on and off, keeping its view of the app up to date, and doing what phones ask.

use crate::model::{BanEntry, ItemKind, Likeable};
use crate::output::Output;
use crate::player::{Cmd, Status};
use crate::remote::{Remote, Request, View};
use crate::ui::app::App;
use eframe::egui;
use std::time::{Duration, Instant};

/// How often the remote's view of the app is brought up to date.
const REFRESH: Duration = Duration::from_millis(400);
/// The cover's size the remote gets, px.
const COVER: u32 = 600;

/// The remote while it's on, and when its view was last brought up to date.
pub struct RemoteState {
    pub remote: Remote,
    refreshed: Option<Instant>,
}

impl App {
    /// Start or stop the remote as the preferences say (making a key first).
    pub(super) fn apply_remote(&mut self, ctx: &egui::Context) {
        match (self.prefs.remote_on, &self.remote) {
            (true, None) => {
                if self.prefs.remote_key.is_empty() {
                    let key = new_key();
                    self.prefs.update(|p| p.remote_key = key);
                }
                let repaint = ctx.clone();
                let started = Remote::start(self.prefs.remote_port, self.prefs.remote_key.clone(), self.player.clone(), move || {
                    repaint.request_repaint();
                });
                match started {
                    Ok(remote) => {
                        let port = remote.port();
                        self.prefs.update(|p| p.remote_port = port);
                        self.remote = Some(RemoteState { remote, refreshed: None });
                        self.apply_party();
                    }
                    Err(e) => {
                        log_warn!("phone remote: {e}");
                        self.toasts.error(ctx, format!("The phone remote couldn't start: {e}"));
                    }
                }
            }
            (false, Some(_)) => self.remote = None,
            _ => {}
        }
    }

    pub(super) fn set_remote(&mut self, ctx: &egui::Context, on: bool) {
        self.prefs.update(|p| p.remote_on = on);
        self.apply_remote(ctx);
    }

    /// A new key: every phone let in before has to scan the QR code again.
    pub(super) fn new_remote_key(&mut self) {
        let key = new_key();
        self.prefs.update(|p| p.remote_key = key.clone());
        if let Some(state) = &self.remote {
            state.remote.set_key(key);
        }
    }

    /// Let guests in with the party code while party mode is on (making the code
    /// first), and no one while it's off.
    fn apply_party(&mut self) {
        if self.prefs.party && self.prefs.party_key.is_empty() {
            let key = new_key();
            self.prefs.update(|p| p.party_key = key);
        }
        if let Some(state) = &self.remote {
            state.remote.set_guest_key(self.prefs.party.then(|| self.prefs.party_key.clone()));
        }
    }

    pub(super) fn set_party(&mut self, on: bool) {
        self.prefs.update(|p| p.party = on);
        self.apply_party();
    }

    /// A new party code: every guest let in before needs it.
    pub(super) fn new_party_key(&mut self) {
        let key = new_key();
        self.prefs.update(|p| p.party_key = key);
        self.apply_party();
    }

    /// What phones asked for, done; and the remote's view brought up to date.
    pub(super) fn remote_tick(&mut self, ctx: &egui::Context, st: &Status) {
        let Some(state) = &self.remote else { return };
        for request in state.remote.requests() {
            if let Request::GuestAdded { guest, title } = request {
                self.toasts.info(ctx, format!("{guest} added {title}"));
                continue;
            }
            self.remote_request(ctx, request, st);
        }
        if self.remote.as_ref().is_some_and(|s| s.refreshed.is_some_and(|at| at.elapsed() < REFRESH)) {
            return;
        }
        let view = self.remote_view(st);
        if let Some(state) = &mut self.remote {
            state.remote.set_view(view);
            state.remote.set_source(self.client.clone());
            state.refreshed = Some(Instant::now());
        }
    }

    fn remote_request(&mut self, ctx: &egui::Context, request: Request, st: &Status) {
        log_debug!("remote: {request:?}");
        // The phone's track: the one playing, or one queued since it looked.
        let find = |id: &crate::model::TrackId| st.track.iter().chain(st.queue.iter()).find(|t| t.id == *id).cloned();
        match request {
            // The heart on a station is the song it plays, found in the source.
            Request::Like(id, on) if st.track.as_ref().is_some_and(|t| t.id == id && t.is_radio()) => {
                let Some(song) = self.radio_song.found(st).filter(|_| self.prefs.radio_songs).cloned() else { return };
                if self.is_liked(&Likeable::Track(song.id.clone())) != on {
                    self.love_radio_song(ctx, song, crate::ui::radio_song::station(st));
                }
            }
            Request::Like(id, on) => {
                let what = Likeable::Track(id);
                if self.is_liked(&what) != on {
                    self.toggle_like(what);
                }
            }
            Request::Station(id) => {
                let station = self.radio.favourites.stations().iter().find(|s| s.id.as_str() == id).cloned();
                if let Some(station) = station.filter(|_| self.page_on(crate::ui::switches::Page::Radio)) {
                    self.radio_action(ctx, crate::ui::radio::RadioAction::Play(station));
                }
            }
            Request::Ban { track, artist } => {
                let Some(track) = find(&track).filter(|t| t.is_song()) else { return };
                let entry = if artist { BanEntry::artist_of(&track) } else { Some(BanEntry::track(&track)) };
                self.set_banned(entry.into_iter().collect(), true);
            }
            Request::Output(name) => {
                let output = if name == Output::Local.name() {
                    Some(Output::Local)
                } else {
                    self.discovery.as_ref().and_then(|d| d.devices().into_iter().find(|d| d.name == name)).map(Output::AirPlay)
                };
                if let Some(output) = output {
                    self.select_output(output);
                }
            }
            Request::Flow(tuning) => self.player.send(Cmd::PlayFlow(tuning)),
            // Toasted in `remote_tick`.
            Request::GuestAdded { .. } => return,
        }
        // Show the phone the outcome on its next look.
        if let Some(state) = &mut self.remote {
            state.refreshed = None;
        }
    }

    /// What the remote shows that only the app knows.
    fn remote_view(&self, st: &Status) -> View {
        let features = self.features();
        let track = st.track.as_ref();
        let music = track.filter(|t| t.is_song());
        // On a station, the heart is the song it plays, once found in the source.
        let radio_song = self.radio_song.found(st).filter(|_| self.prefs.radio_songs);
        let liked = music.or(radio_song).is_some_and(|t| self.is_liked(&Likeable::Track(t.id.clone())));
        let stations = if self.page_on(crate::ui::switches::Page::Radio) {
            self.radio.favourites.stations().iter().map(|s| (s.id.as_str().to_string(), s.title.clone(), s.artist.clone())).collect()
        } else {
            Vec::new()
        };
        let cover = track.and_then(|t| t.art.as_ref()).and_then(|art| self.client.as_ref().map(|c| c.art_url(art, COVER)));
        let mut speakers = vec![Output::Local.name().to_string()];
        if self.prefs.airplay
            && let Some(discovery) = &self.discovery
        {
            speakers.extend(discovery.devices().into_iter().map(|d| d.name));
        }
        let moods = self
            .library
            .home
            .ready()
            .into_iter()
            .flatten()
            .flat_map(|s| &s.items)
            .filter(|item| matches!(item.kind, ItemKind::Flow { .. } | ItemKind::Radio { .. }))
            .filter_map(|item| Some((item.title.clone(), item.kind.tuning()?.to_string())))
            .collect();
        View {
            track: track.map(|t| t.id.clone()),
            liked,
            can_like: music.or(radio_song).is_some(),
            can_ban: features.ban,
            cover,
            speakers,
            endless: if features.flow { "Flow" } else { "Radio" }.to_string(),
            moods,
            stations,
        }
    }
}

/// A remote key: 128 random bits, as hex.
fn new_key() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS RNG");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::testing::{TestApp, deezer, queue, track};

    #[test]
    fn turning_it_on_makes_a_key_and_a_new_one_replaces_it() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        t.app.set_remote(&t.ctx, true);
        let key = t.app.prefs.remote_key.clone();
        assert_eq!(key.len(), 32);
        let port = t.app.remote.as_ref().map(|s| s.remote.port());
        assert_eq!(port, Some(t.app.prefs.remote_port), "the port it's on is kept");
        t.app.new_remote_key();
        assert_ne!(t.app.prefs.remote_key, key);
        t.app.set_remote(&t.ctx, false);
        assert!(t.app.remote.is_none() && !t.app.prefs.remote_on);
    }

    #[test]
    fn party_mode_lets_guests_in_with_a_code_of_their_own() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        t.app.set_remote(&t.ctx, true);
        let remote = |t: &TestApp| t.app.remote.as_ref().unwrap().remote.guest_url();
        assert!(remote(&t).is_none(), "off: no guest link");
        t.app.set_party(true);
        let key = t.app.prefs.party_key.clone();
        assert_eq!(key.len(), 32);
        assert_ne!(key, t.app.prefs.remote_key, "not the phone remote's");
        t.app.new_party_key();
        assert_ne!(t.app.prefs.party_key, key);
        t.app.set_party(false);
        assert!(remote(&t).is_none());
    }

    #[test]
    fn a_phone_bans_the_track_it_saw() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        let mut st = queue(&[1, 2, 3], 0);
        st.track = Some(track(1, true));
        t.app.remote_request(&t.ctx.clone(), Request::Ban { track: crate::model::TrackId::from(2), artist: false }, &st);
        assert!(t.app.is_banned(&crate::model::Ban::Track(crate::model::TrackId::from(2))), "queued, found");
        t.app.remote_request(&t.ctx.clone(), Request::Ban { track: crate::model::TrackId::from(9), artist: false }, &st);
        assert!(!t.app.is_banned(&crate::model::Ban::Track(crate::model::TrackId::from(9))), "unknown: nothing");
        assert!(t.sent().iter().any(|c| matches!(c, Cmd::SkipBanned)));
    }

    #[test]
    fn a_phone_plays_a_favourite_station_only() {
        let station = crate::radio::station_track("Jazz FM", "", crate::model::Station { uuid: "u1".into(), ..Default::default() });
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        t.sent();
        let st = Status::default();
        t.app.remote_request(&t.ctx.clone(), Request::Station("radio:u1".into()), &st);
        assert!(t.sent().is_empty(), "not a favourite: nothing");
        t.app.radio.favourites.set(&station, true).unwrap();
        assert_eq!(t.app.remote_view(&st).stations, [("radio:u1".to_string(), "Jazz FM".to_string(), String::new())]);
        t.app.remote_request(&t.ctx.clone(), Request::Station("radio:u1".into()), &st);
        assert!(t.sent().iter().any(|c| matches!(c, Cmd::Play(q, 0) if q[0].id == station.id)));
    }
}
