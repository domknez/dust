//! dust's own scrobbling, to Last.fm and ListenBrainz, for what no source reports:
//! songs heard on radio stations, and local files. Deezer and music servers
//! report their own (Deezer to Last.fm, a server to wherever it's linked), so
//! nothing is scrobbled twice.
//!
//! Scrobbles wait in `scrobbles.json` (next to the settings) until the service
//! takes them: sent at once, again a minute later when it couldn't be reached,
//! and dropped after two weeks (Last.fm takes none older).
//!
//! - [`lastfm`]: signed calls, the browser sign-in
//! - [`listenbrainz`]: token calls

pub mod lastfm;
pub mod listenbrainz;

use crate::player::{LiveSong, Played};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

const FILE: &str = "scrobbles.json";
/// How long scrobbles not yet taken are kept.
const KEEP: u64 = 14 * 24 * 3600;
/// How soon a service that couldn't be reached is tried again.
const RETRY: Duration = Duration::from_secs(60);
/// A song shorter than this isn't scrobbled (the services' rule).
const MIN_LENGTH: u32 = 30;
/// Heard this long, a song counts even if it's longer than twice that.
const ENOUGH: u64 = 4 * 60;
/// A radio song of unknown length counts once heard this long.
const RADIO_ENOUGH: u64 = 60;

/// One song heard, as the services take it.
#[derive(Clone, Debug, PartialEq)]
pub struct Scrobble {
    pub artist: String,
    pub title: String,
    pub album: String,
    /// Seconds, when known.
    pub duration: Option<u32>,
    /// When it began, Unix seconds.
    pub at: u64,
}

/// Why a service didn't take a call.
#[derive(Clone, Debug, PartialEq)]
pub enum Failed {
    /// Unreachable, busy, rate limited: try again later.
    Later(String),
    /// The session or token is no longer valid: until signed in again.
    SignedOut(String),
    /// Refused as it is (bad data): drop it.
    Refused(String),
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failed::Later(e) | Failed::SignedOut(e) | Failed::Refused(e) => f.write_str(e),
        }
    }
}

// ------------------------------------------------------------------ what counts

/// A local file heard long enough: over [`MIN_LENGTH`], and heard half of it or
/// [`ENOUGH`]. Only local files: Deezer and servers scrobble their own.
pub fn of_played(played: &Played) -> Option<Scrobble> {
    let t = &played.track;
    if played.source != crate::local::ID.key || !t.is_song() || t.duration <= MIN_LENGTH {
        return None;
    }
    let needed = (u64::from(t.duration) / 2).min(ENOUGH);
    (played.heard_secs >= needed).then(|| Scrobble {
        artist: t.artists.first().map_or_else(|| t.artist.clone(), |a| a.name.clone()),
        title: t.title.clone(),
        album: t.album.clone(),
        duration: Some(t.duration),
        at: played.started_unix,
    })
}

/// A song a station named ("Artist - Title"), heard [`RADIO_ENOUGH`]. Not what
/// isn't a song: no artist named, or the station's own name (jingles, ads, the
/// show).
pub fn of_live(song: &LiveSong) -> Option<Scrobble> {
    let now = now_playing_live(&song.station, &song.title)?;
    (song.heard_secs >= RADIO_ENOUGH).then_some(Scrobble { at: song.started_unix, ..now })
}

/// What a station says is on, as "now playing"; None when it isn't a song.
pub fn now_playing_live(station: &str, title: &str) -> Option<Scrobble> {
    let (artist, title) = crate::radio::split_title(title);
    let artist = artist?;
    let named = |s: &str| !station.trim().is_empty() && s.to_lowercase().contains(&station.trim().to_lowercase());
    if named(artist) || named(title) {
        return None;
    }
    Some(Scrobble { artist: artist.into(), title: title.into(), album: String::new(), duration: None, at: 0 })
}

// ------------------------------------------------------------------ services

/// Where scrobbles go: a service and what signs its calls.
trait Service {
    fn batch(&self) -> usize;
    fn now_playing(&self, song: &Scrobble) -> Result<(), Failed>;
    fn scrobble(&self, songs: &[Scrobble]) -> Result<(), Failed>;
}

struct LastFm(String);

impl Service for LastFm {
    fn batch(&self) -> usize {
        lastfm::BATCH
    }
    fn now_playing(&self, song: &Scrobble) -> Result<(), Failed> {
        lastfm::now_playing(&self.0, song)
    }
    fn scrobble(&self, songs: &[Scrobble]) -> Result<(), Failed> {
        lastfm::scrobble(&self.0, songs)
    }
}

struct ListenBrainz(String);

impl Service for ListenBrainz {
    fn batch(&self) -> usize {
        listenbrainz::BATCH
    }
    fn now_playing(&self, song: &Scrobble) -> Result<(), Failed> {
        listenbrainz::now_playing(&self.0, song)
    }
    fn scrobble(&self, songs: &[Scrobble]) -> Result<(), Failed> {
        listenbrainz::scrobble(&self.0, songs)
    }
}

/// The services signed in to: Last.fm's session key, ListenBrainz's token.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Accounts {
    pub lastfm: Option<String>,
    pub listenbrainz: Option<String>,
}

// ------------------------------------------------------------------ waiting

/// Scrobbles not yet taken, per service.
#[derive(Debug, Default, PartialEq)]
struct Waiting {
    lastfm: Vec<Scrobble>,
    listenbrainz: Vec<Scrobble>,
}

fn encode(s: &Scrobble) -> Value {
    json!({"artist": s.artist, "title": s.title, "album": s.album, "duration": s.duration, "at": s.at})
}

fn decode(v: &Value) -> Option<Scrobble> {
    Some(Scrobble {
        artist: v["artist"].as_str()?.into(),
        title: v["title"].as_str()?.into(),
        album: v["album"].as_str().unwrap_or_default().into(),
        duration: v["duration"].as_u64().map(|d| d as u32),
        at: v["at"].as_u64()?,
    })
}

impl Waiting {
    fn load(file: Option<&PathBuf>) -> Waiting {
        let v: Value = file.and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let list = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(decode).collect()).unwrap_or_default();
        Waiting { lastfm: list("lastfm"), listenbrainz: list("listenbrainz") }
    }

    fn save(&self, file: Option<&PathBuf>) {
        let Some(file) = file else { return };
        let list = |l: &[Scrobble]| l.iter().map(encode).collect::<Vec<_>>();
        let v = json!({"lastfm": list(&self.lastfm), "listenbrainz": list(&self.listenbrainz)});
        if let Err(e) = crate::atomic_file::write(file, v.to_string()) {
            log_warn!("scrobbles not kept: {e}");
        }
    }
}

/// Send what waits in `list` to `service`, in batches, oldest first; what's too
/// old goes. Stops at the first failure that may pass (kept for later). Returns
/// whether anything changed, and a failure to show.
fn flush(list: &mut Vec<Scrobble>, service: &dyn Service, now: u64) -> (bool, Option<Failed>) {
    let before = list.len();
    list.retain(|s| now.saturating_sub(s.at) < KEEP);
    let mut changed = list.len() != before;
    while !list.is_empty() {
        let n = list.len().min(service.batch());
        match service.scrobble(&list[..n]) {
            Ok(()) => {}
            Err(Failed::Refused(e)) => log_warn!("scrobbles refused, dropped: {e}"),
            Err(e) => return (changed, Some(e)),
        }
        list.drain(..n);
        changed = true;
    }
    (changed, None)
}

// ------------------------------------------------------------------ the thread

enum Message {
    Accounts(Accounts),
    NowPlaying(Scrobble),
    Scrobble(Scrobble),
}

/// What went wrong last with each service, for Settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Health {
    pub lastfm: Option<String>,
    pub listenbrainz: Option<String>,
}

/// The scrobbling thread: give it songs, it sends them.
pub struct Scrobbler {
    tx: Sender<Message>,
    health: Arc<Mutex<Health>>,
}

impl Scrobbler {
    /// Scrobbles kept in `dir` (none: in memory only, for tests).
    pub fn start(dir: Option<PathBuf>, accounts: Accounts) -> Scrobbler {
        let (tx, rx) = channel();
        let health = Arc::new(Mutex::new(Health::default()));
        let shared = health.clone();
        let file = dir.map(|d| d.join(FILE));
        let spawned = std::thread::Builder::new().name("scrobbler".into()).spawn(move || run(&rx, file, accounts, &shared));
        if let Err(e) = spawned {
            log_warn!("scrobbling off: {e}");
        }
        Scrobbler { tx, health }
    }

    pub fn set_accounts(&self, accounts: Accounts) {
        let _ = self.tx.send(Message::Accounts(accounts));
    }

    pub fn now_playing(&self, song: Scrobble) {
        let _ = self.tx.send(Message::NowPlaying(song));
    }

    pub fn scrobble(&self, song: Scrobble) {
        let _ = self.tx.send(Message::Scrobble(song));
    }

    pub fn health(&self) -> Health {
        self.health.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn run(rx: &Receiver<Message>, file: Option<PathBuf>, mut accounts: Accounts, health: &Mutex<Health>) {
    let mut waiting = Waiting::load(file.as_ref());
    loop {
        let message = match rx.recv_timeout(RETRY) {
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let services: Vec<(Box<dyn Service>, bool)> = [
            accounts.lastfm.clone().map(|k| (Box::new(LastFm(k)) as Box<dyn Service>, true)),
            accounts.listenbrainz.clone().map(|t| (Box::new(ListenBrainz(t)) as Box<dyn Service>, false)),
        ]
        .into_iter()
        .flatten()
        .collect();
        match message {
            Some(Message::Accounts(new)) => {
                // Signed out of one: what waited for it goes.
                if new.lastfm.is_none() {
                    waiting.lastfm.clear();
                }
                if new.listenbrainz.is_none() {
                    waiting.listenbrainz.clear();
                }
                accounts = new;
                waiting.save(file.as_ref());
                continue;
            }
            Some(Message::NowPlaying(song)) => {
                for (service, _) in &services {
                    if let Err(e) = service.now_playing(&song) {
                        log_debug!("now playing not told: {e}");
                    }
                }
                continue;
            }
            Some(Message::Scrobble(song)) => {
                if accounts.lastfm.is_some() {
                    waiting.lastfm.push(song.clone());
                }
                if accounts.listenbrainz.is_some() {
                    waiting.listenbrainz.push(song);
                }
                waiting.save(file.as_ref());
            }
            None if waiting.lastfm.is_empty() && waiting.listenbrainz.is_empty() => continue,
            None => {}
        }
        let now = unix_now();
        let mut changed = false;
        for (service, is_lastfm) in &services {
            let list = if *is_lastfm { &mut waiting.lastfm } else { &mut waiting.listenbrainz };
            let (did, failed) = flush(list, service.as_ref(), now);
            changed |= did;
            let mut health = health.lock().unwrap_or_else(PoisonError::into_inner);
            let slot = if *is_lastfm { &mut health.lastfm } else { &mut health.listenbrainz };
            if let Some(e) = &failed {
                log_warn!("scrobbling: {e}");
            }
            *slot = failed.map(|e| e.to_string());
        }
        if changed {
            waiting.save(file.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ArtistRef, Track};
    use std::cell::RefCell;

    fn played(source: &str, duration: u32, heard: u64) -> Played {
        let track = Track {
            duration,
            artist: "A, B".into(),
            artists: vec![ArtistRef { id: "a".into(), name: "A".into() }, ArtistRef { id: "b".into(), name: "B".into() }],
            ..Track::test(1)
        };
        Played { source: source.into(), track, started_unix: 1000, heard_secs: heard, skipped: false, flow: None }
    }

    #[test]
    fn local_files_heard_half_or_four_minutes_count() {
        assert!(of_played(&played("local", 200, 100)).is_some());
        assert!(of_played(&played("local", 200, 99)).is_none(), "not half");
        assert!(of_played(&played("local", 1200, 240)).is_some(), "four minutes of a long one");
        assert!(of_played(&played("local", 30, 30)).is_none(), "too short to count");
        assert!(of_played(&played("deezer", 200, 200)).is_none(), "Deezer scrobbles its own");
        assert!(of_played(&played("navidrome", 200, 200)).is_none(), "and the server its own");
        let s = of_played(&played("local", 200, 150)).unwrap();
        assert_eq!((s.artist.as_str(), s.duration, s.at), ("A", Some(200), 1000), "the main artist");
    }

    #[test]
    fn radio_songs_named_and_heard_a_minute_count() {
        let song = |title: &str, heard| LiveSong { station: "Jazz FM".into(), title: title.into(), started_unix: 5, heard_secs: heard };
        let s = of_live(&song("Miles Davis - So What", 61)).unwrap();
        assert_eq!((s.artist.as_str(), s.title.as_str(), s.at, s.duration), ("Miles Davis", "So What", 5, None));
        assert!(of_live(&song("Miles Davis - So What", 59)).is_none(), "not heard long enough");
        assert!(of_live(&song("Jazz FM - the best jazz", 300)).is_none(), "the station itself");
        assert!(of_live(&song("Morning show", 300)).is_none(), "no artist named");
        assert!(now_playing_live("Jazz FM", "Miles Davis - So What").is_some());
    }

    /// Takes batches until `fail` says otherwise.
    struct Fake {
        batch: usize,
        sent: RefCell<Vec<usize>>,
        fail: Option<Failed>,
    }

    impl Service for Fake {
        fn batch(&self) -> usize {
            self.batch
        }
        fn now_playing(&self, _: &Scrobble) -> Result<(), Failed> {
            Ok(())
        }
        fn scrobble(&self, songs: &[Scrobble]) -> Result<(), Failed> {
            self.sent.borrow_mut().push(songs.len());
            self.fail.clone().map_or(Ok(()), Err)
        }
    }

    fn songs(ats: &[u64]) -> Vec<Scrobble> {
        ats.iter().map(|&at| Scrobble { artist: "A".into(), title: "T".into(), album: String::new(), duration: None, at }).collect()
    }

    #[test]
    fn waiting_scrobbles_go_in_batches_and_wait_when_a_service_is_away() {
        let now = 10 * KEEP;
        let fake = Fake { batch: 2, sent: RefCell::default(), fail: None };
        let mut list = songs(&[now - 1, now - 2, now - 3, now - KEEP - 1]);
        assert_eq!(flush(&mut list, &fake, now), (true, None));
        assert_eq!((list.len(), fake.sent.borrow().clone()), (0, vec![2, 1]), "the too old one dropped unsent");

        let away = Fake { batch: 2, sent: RefCell::default(), fail: Some(Failed::Later("offline".into())) };
        let mut list = songs(&[now - 1, now - 2, now - 3]);
        let (_, failed) = flush(&mut list, &away, now);
        assert_eq!((list.len(), failed), (3, Some(Failed::Later("offline".into()))), "kept for later");

        let refusing = Fake { batch: 2, sent: RefCell::default(), fail: Some(Failed::Refused("bad".into())) };
        let mut list = songs(&[now - 1, now - 2, now - 3]);
        assert_eq!(flush(&mut list, &refusing, now), (true, None));
        assert!(list.is_empty(), "refused ones aren't sent again");
    }

    #[test]
    fn waiting_scrobbles_are_kept_across_restarts() {
        let dir = std::env::temp_dir().join(format!("dust-scrobbles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(FILE);
        let waiting = Waiting {
            lastfm: songs(&[1, 2]),
            listenbrainz: vec![Scrobble { duration: Some(200), album: "R".into(), ..songs(&[3])[0].clone() }],
        };
        waiting.save(Some(&file));
        assert_eq!(Waiting::load(Some(&file)), waiting);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
