//! Scrobbling to Last.fm and ListenBrainz from the app: signing in (Last.fm in
//! the browser, ListenBrainz with a token), keeping the sessions in the keychain,
//! and handing the scrobbler what was heard: local files, and the songs radio
//! stations play.

use super::app::App;
use super::load::Load;
use crate::model::{Error, Track, TrackId};
use crate::player::{State, Status};
use crate::scrobble::{self, Accounts, Failed, Scrobbler, lastfm, listenbrainz};
use eframe::egui;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Where each service's session is kept, beside the logins.
const LASTFM_KEY: &str = "lastfm";
const LISTENBRAINZ_KEY: &str = "listenbrainz";
/// How long the browser sign-in to Last.fm is waited for.
const SIGN_IN_WAIT: Duration = Duration::from_secs(180);
const SIGN_IN_POLL: Duration = Duration::from_secs(3);

pub enum ScrobbleAction {
    ConnectLastFm,
    /// Stop waiting for the browser sign-in.
    CancelLastFm,
    DisconnectLastFm,
    /// A ListenBrainz token to check and keep.
    ConnectListenBrainz(String),
    DisconnectListenBrainz,
}

/// A service signed in to: what signs its calls, and whose it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub secret: String,
    pub user: String,
}

impl Session {
    fn load(key: &str) -> Option<Session> {
        let v: Value = serde_json::from_str(&crate::credentials::load_key(key)?).ok()?;
        Some(Session { secret: v["secret"].as_str()?.into(), user: v["user"].as_str()?.into() })
    }

    fn save(key: &str, session: Option<&Session>) -> Result<(), String> {
        let text = session.map(|s| json!({"secret": s.secret, "user": s.user}).to_string());
        crate::credentials::save_key(key, text.as_deref())
    }
}

pub struct Scrobbling {
    scrobbler: Option<Scrobbler>,
    pub lastfm: Option<Session>,
    pub listenbrainz: Option<Session>,
    /// A sign-in or token check under way.
    pub lastfm_load: Load<Session>,
    pub listenbrainz_load: Load<Session>,
    /// What was last told as "now playing" (track id, artist and title).
    told: Option<(TrackId, String, String)>,
    /// Set to stop a Last.fm sign-in waiting for the browser.
    sign_in_cancelled: Arc<AtomicBool>,
}

impl Scrobbling {
    /// Nothing signed in, no scrobbler (tests, and until [`App::start_scrobbling`]).
    pub fn off() -> Scrobbling {
        Scrobbling {
            scrobbler: None,
            lastfm: None,
            listenbrainz: None,
            lastfm_load: Load::default(),
            listenbrainz_load: Load::default(),
            told: None,
            sign_in_cancelled: Arc::default(),
        }
    }

    fn accounts(&self) -> Accounts {
        let account = |s: &Option<Session>| s.as_ref().map(|s| (s.secret.clone(), s.user.clone()));
        Accounts { lastfm: account(&self.lastfm), listenbrainz: account(&self.listenbrainz) }
    }

    pub fn on(&self) -> bool {
        self.lastfm.is_some() || self.listenbrainz.is_some()
    }

    /// What last went wrong with each service (Last.fm, ListenBrainz).
    pub fn health(&self) -> scrobble::Health {
        self.scrobbler.as_ref().map(Scrobbler::health).unwrap_or_default()
    }
}

fn failure(e: Failed) -> Error {
    Error::Other(e.to_string())
}

/// Sign in to Last.fm: the listener allows dust in the browser, then the session
/// is fetched (asked for until allowed, or given up on).
fn sign_in_to_lastfm(ctx: &egui::Context, cancelled: &AtomicBool) -> crate::model::Result<Session> {
    let sign_in = lastfm::SignIn::start().map_err(failure)?;
    ctx.open_url(egui::OpenUrl::new_tab(sign_in.page()));
    ctx.request_repaint();
    let began = Instant::now();
    while began.elapsed() < SIGN_IN_WAIT && !cancelled.load(Ordering::Relaxed) {
        std::thread::sleep(SIGN_IN_POLL);
        match sign_in.session() {
            Ok(Some((secret, user))) => return Ok(Session { secret, user }),
            Ok(None) => {}
            // A hiccup while waiting: ask again.
            Err(Failed::Later(e)) => log_debug!("Last.fm sign-in: {e}"),
            Err(e) => return Err(failure(e)),
        }
    }
    Err(Error::Other("Last.fm wasn't allowed in time; try again".into()))
}

/// The song playing, as told to the services as "now playing": a local file, or
/// what a station names. None for anything else.
fn now_playing(st: &Status) -> Option<(TrackId, scrobble::Scrobble)> {
    let track = st.track.as_ref().filter(|_| st.state == State::Playing)?;
    let song = if track.is_radio() {
        let station = st.queue.get(st.index).filter(|t| t.is_radio()).map_or("", |t| t.title.as_str());
        scrobble::now_playing_live(station, st.live.as_deref()?)?
    } else if matches!(track.origin, crate::model::Origin::File(_)) && track.duration > 30 {
        file_song(track)
    } else {
        return None;
    };
    Some((track.id.clone(), song))
}

fn file_song(track: &Track) -> scrobble::Scrobble {
    scrobble::Scrobble {
        artist: track.artists.first().map_or_else(|| track.artist.clone(), |a| a.name.clone()),
        title: track.title.clone(),
        album: track.album.clone(),
        duration: Some(track.duration),
        at: 0,
        chosen: true,
    }
}

impl App {
    /// Read the sessions kept and start the scrobbler (not in tests: the keychain).
    pub(super) fn start_scrobbling(&mut self) {
        let s = &mut self.scrobbling;
        s.lastfm = Session::load(LASTFM_KEY).filter(|_| lastfm::available());
        s.listenbrainz = Session::load(LISTENBRAINZ_KEY);
        s.scrobbler = Some(Scrobbler::start(self.queues.dir().map(std::path::Path::to_path_buf), s.accounts()));
    }

    /// Local files heard (the player's plays, as the history takes them) go to
    /// the scrobbler.
    pub(super) fn scrobble_played(&self, played: &[crate::player::Played]) {
        let Some(scrobbler) = self.scrobbling.scrobbler.as_ref().filter(|_| self.scrobbling.on()) else { return };
        for song in played.iter().filter_map(scrobble::of_played) {
            scrobbler.scrobble(song);
        }
    }

    /// The songs stations played since the last frame go to the scrobbler, and
    /// what plays now is told.
    pub(super) fn scrobble_tick(&mut self, st: &Status) {
        let songs = self.player.take_live_songs();
        let Some(scrobbler) = self.scrobbling.scrobbler.as_ref().filter(|_| self.scrobbling.on()) else { return };
        for song in songs.iter().filter_map(scrobble::of_live) {
            scrobbler.scrobble(song);
        }
        let now = now_playing(st);
        let key = now.as_ref().map(|(id, song)| (id.clone(), song.artist.clone(), song.title.clone()));
        if key != self.scrobbling.told {
            self.scrobbling.told = key;
            if let Some((_, song)) = now {
                scrobbler.now_playing(song);
            }
        }
    }

    pub(super) fn scrobble_action(&mut self, ctx: &egui::Context, action: ScrobbleAction) {
        match action {
            ScrobbleAction::ConnectLastFm => {
                let ctx = ctx.clone();
                let cancelled = Arc::new(AtomicBool::new(false));
                self.scrobbling.sign_in_cancelled = cancelled.clone();
                self.scrobbling.lastfm_load.start(&self.jobs, move || sign_in_to_lastfm(&ctx, &cancelled));
            }
            ScrobbleAction::CancelLastFm => {
                self.scrobbling.sign_in_cancelled.store(true, Ordering::Relaxed);
                self.scrobbling.lastfm_load = Load::default();
            }
            ScrobbleAction::ConnectListenBrainz(token) => {
                let token = token.trim().to_string();
                if token.is_empty() {
                    return;
                }
                self.scrobbling.listenbrainz_load.start(&self.jobs, move || {
                    let user = listenbrainz::user(&token).map_err(failure)?;
                    Ok(Session { secret: token, user })
                });
            }
            ScrobbleAction::DisconnectLastFm => self.keep_session(ctx, LASTFM_KEY, None),
            ScrobbleAction::DisconnectListenBrainz => self.keep_session(ctx, LISTENBRAINZ_KEY, None),
        }
    }

    /// Take in a finished sign-in.
    pub(super) fn poll_scrobbling(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.scrobbling.lastfm_load.poll_take() {
            match result {
                Ok(session) => self.keep_session(ctx, LASTFM_KEY, Some(session)),
                Err(e) => self.toasts.error(ctx, e.to_string()),
            }
        }
        if let Some(result) = self.scrobbling.listenbrainz_load.poll_take() {
            match result {
                Ok(session) => self.keep_session(ctx, LISTENBRAINZ_KEY, Some(session)),
                Err(e) => self.toasts.error(ctx, e.to_string()),
            }
        }
    }

    fn keep_session(&mut self, ctx: &egui::Context, key: &str, session: Option<Session>) {
        if let Err(e) = Session::save(key, session.as_ref()) {
            self.toasts.error(ctx, format!("Couldn't keep the sign-in: {e}"));
        }
        let service = if key == LASTFM_KEY { "Last.fm" } else { "ListenBrainz" };
        match &session {
            Some(s) => self.toasts.info(ctx, format!("Scrobbling to {service} as {}", s.user)),
            None => self.toasts.info(ctx, format!("No longer scrobbling to {service}")),
        }
        if key == LASTFM_KEY {
            self.scrobbling.lastfm = session;
        } else {
            self.scrobbling.listenbrainz = session;
        }
        if let Some(scrobbler) = &self.scrobbling.scrobbler {
            scrobbler.set_accounts(self.scrobbling.accounts());
        }
        self.scrobbling.told = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FileSong, Origin};
    use std::sync::Arc;

    fn status(track: Track, state: State, live: Option<&str>) -> Status {
        Status { track: Some(track.clone()), queue: Arc::new(vec![track]), state, live: live.map(str::to_string), ..Default::default() }
    }

    #[test]
    fn local_files_and_station_songs_are_told_as_playing() {
        let file = Track { duration: 200, origin: Origin::File(FileSong { suffix: "flac".into() }), ..Track::test(1) };
        assert_eq!(now_playing(&status(file.clone(), State::Playing, None)).map(|(_, s)| s.title), Some("Song 1".into()));
        assert!(now_playing(&status(file, State::Paused, None)).is_none(), "only while it plays");
        assert!(now_playing(&status(Track::test(2), State::Playing, None)).is_none(), "Deezer tells its own");
        let station = crate::radio::station_track("Jazz FM", "", crate::model::Station { uuid: "u".into(), ..Default::default() });
        assert!(now_playing(&status(station.clone(), State::Playing, None)).is_none(), "until the station names a song");
        let told = now_playing(&status(station, State::Playing, Some("Miles Davis - So What"))).unwrap().1;
        assert_eq!((told.artist.as_str(), told.title.as_str()), ("Miles Davis", "So What"));
    }
}
