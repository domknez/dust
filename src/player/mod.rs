//! Playback. The engine runs on its own thread and owns the queue, so playback
//! continues while the UI sleeps; the UI talks to it through [`PlayerHandle`].
//!
//! - [`engine`]: the playback loop and command handling
//! - [`queue`]: queue bookkeeping (pure, unit-tested)
//! - [`shuffle`]: the shuffled order (pure, unit-tested)
//! - [`library`]: what the engine needs from a music source (a seam for tests)
//! - [`listens`]: listen tracking and reporting to the source
//! - [`preload`]: opening the next track ahead, off the player thread
//! - [`awake`]: keeping the OS from throttling dust while it plays
//! - [`dsp`]: the equalizer, crossfades and podcast speed

pub mod awake;
pub mod dsp;
mod engine;
pub mod library;
mod listens;
mod preload;
mod queue;
pub mod saved;
mod shuffle;
mod sleep;

pub use crate::output::Output;
pub use queue::Flow;

use crate::model::{Quality, Track, TrackId};
use eframe::egui;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};

/// When each track was last heard, Unix seconds: the play history, for shuffle
/// and Flow.
pub type LastHeard = std::collections::HashMap<TrackId, u64>;

/// What happens when a track ends.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Repeat {
    #[default]
    Off,
    /// Start the queue over after the last track.
    All,
    /// Play the current track again.
    One,
}

impl Repeat {
    /// The next mode for the repeat button: off → all → one → off.
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Repeat::Off => "off",
            Repeat::All => "all",
            Repeat::One => "one",
        }
    }

    pub fn from_key(key: &str) -> Repeat {
        match key {
            "all" => Repeat::All,
            "one" => Repeat::One,
            _ => Repeat::Off,
        }
    }
}

/// Requests from the UI (and the speaker's remote control) to the engine.
pub enum Cmd {
    /// The music source to play from; a different source than before stops
    /// playback and empties the queue.
    Client(crate::source::Shared),
    Quality(Quality),
    /// Report listens to the source (Deezer's history, Flow, Last.fm; a server's
    /// play counts).
    ReportListens(bool),
    /// The play history of the source in use; None with the history off. From the
    /// next shuffle on, shuffle favours what wasn't heard for a while.
    Heard(Option<Arc<LastHeard>>),
    /// What the account keeps out of Flow, from now on (queued Flow tracks too).
    Banned(Arc<crate::model::Banned>),
    /// The listener just banned the track playing: move on from it (staying
    /// paused if it was).
    SkipBanned,
    /// Where podcast episodes were left: one opened from its start begins there.
    EpisodeStarts(Arc<std::collections::HashMap<TrackId, f64>>),
    Output(Output),
    /// dust is quitting: let go of the output (an AirPlay speaker gets its
    /// TEARDOWN, so the next start finds it free), say so on the sender and end.
    Quit(Sender<()>),

    /// Replace the queue and play from an index.
    Play(Vec<Track>, usize),
    /// Endless Flow, optionally tuned to a mood/genre config (e.g. "chill").
    PlayFlow(Option<String>),
    Toggle,
    Resume,
    Pause,
    Next,
    Prev,
    Seek(f64),
    Volume(f32),
    VolumeStep(f32),
    /// Shuffle the upcoming tracks, or put the queue back in order.
    Shuffle(bool),
    Repeat(Repeat),
    /// Set or cancel the sleep timer.
    Sleep(Option<Sleep>),
    /// Blend each track's last this many seconds into the next one's start; 0 cuts
    /// straight over (tracks of the same album always do, so they play gapless).
    Crossfade(f32),
    /// Turn each track up or down to dust's reference loudness, by the `gain` its
    /// source gives it.
    EvenLoudness(bool),
    /// The equalizer's band gains (dB, see [`dsp::eq::BANDS`]); None turns it off.
    Eq(Option<dsp::eq::Gains>),
    /// How fast podcast episodes play (1 is as recorded); music always plays at 1.
    Speed(f32),

    /// Append to the end of the queue.
    Enqueue(Vec<Track>),
    /// Insert right after the current track.
    PlayNext(Vec<Track>),
    /// A guest's pick from the phone remote's party page: queued after the guests'
    /// picks already waiting, else next; with nothing queued, it plays.
    GuestPick(Box<Track>),
    /// Remove the queue entry at an index.
    Remove(usize),
    /// Move a queue entry from one index to another.
    Move(usize, usize),
    /// Play the queue entry at an index.
    JumpTo(usize),
    /// Drop everything after the current track (and stop endless Flow).
    ClearUpcoming,
    /// Stop and empty the whole queue (and stop endless Flow).
    Clear,
    /// Put back a queue saved by an earlier session, paused at a position; play
    /// continues from there. `flow`: set when it was endless Flow.
    Restore {
        tracks: Vec<Track>,
        index: usize,
        position: f64,
        flow: Option<Flow>,
    },
}

/// A timed sleep fades the music out over this long before it pauses.
pub const SLEEP_FADE: std::time::Duration = std::time::Duration::from_secs(30);

/// When the sleep timer stops the music.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sleep {
    /// Fade out over [`SLEEP_FADE`] and pause at this moment.
    At(std::time::Instant),
    /// Stop when the playing track ends (the next one waits, paused).
    EndOfTrack,
    /// Stop after the last track of the playing album: when the next one in the
    /// queue is from another album, or there is none.
    EndOfAlbum,
    /// Stop when the queue runs out, even with repeat on.
    EndOfQueue,
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum State {
    #[default]
    Stopped,
    Loading,
    Playing,
    Paused,
}

/// A track that was heard, for the play history: when it started, how long it was
/// heard, and the Flow it came from.
#[derive(Clone, Debug, PartialEq)]
pub struct Played {
    /// The source (and family member) it played from, as its
    /// [`data_key`](crate::source::Source::data_key), stamped when it started, so a
    /// listen that ends after a switch is still credited to the right one.
    pub source: String,
    pub track: Track,
    pub started_unix: u64,
    pub heard_secs: u64,
    /// Moved on before half of it was heard.
    pub skipped: bool,
    pub flow: Option<Flow>,
}

/// A song a radio station played, as heard here (for scrobbling): what the
/// station called it ("Artist - Title"), when it began and how long it was heard.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSong {
    /// The station's name.
    pub station: String,
    pub title: String,
    pub started_unix: u64,
    pub heard_secs: u64,
}

/// Snapshot of the engine for the UI.
#[derive(Clone, Default)]
pub struct Status {
    pub state: State,
    pub track: Option<Track>,
    pub queue: Arc<Vec<Track>>,
    /// Goes up each time `queue` changes, to tell a new queue from the one seen.
    pub queue_version: u64,
    /// Index of the current track in `queue`.
    pub index: usize,
    pub position: f64,
    pub volume: f32,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub sleep: Option<Sleep>,
    /// How fast what's playing plays: the podcast speed for an episode, else 1.
    pub speed: f32,
    /// The endless Flow being played, if any.
    pub flow: Option<Flow>,
    /// What the radio station playing says is on ("Artist - Title"), if it says.
    pub live: Option<String>,
    pub output: String,
    pub error: Option<String>,
    /// Tracks heard since the UI last took them ([`PlayerHandle::take_played`]).
    pub played: Vec<Played>,
    /// Radio songs heard since the UI last took them ([`PlayerHandle::take_live_songs`]).
    pub live_songs: Vec<LiveSong>,
}

/// Shown when the player thread has died.
const PLAYER_GONE: &str = "Playback stopped unexpectedly; restart dust";

/// The UI's side of the player: send commands, read status.
#[derive(Clone)]
pub struct PlayerHandle {
    tx: Sender<Cmd>,
    status: Arc<Mutex<Status>>,
}

impl PlayerHandle {
    pub fn spawn(ctx: egui::Context, volume: f32) -> Self {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status { output: Output::Local.name().into(), volume, speed: 1.0, ..Default::default() }));
        let shared = status.clone();
        // The audio device handle isn't Send, so the engine is built on its own thread.
        std::thread::Builder::new()
            .name("player".into())
            .spawn(move || engine::Engine::new(rx, shared, ctx, volume).run())
            .expect("spawn player");
        Self { tx, status }
    }

    /// Have the player let go of its output before dust quits, waiting at most
    /// `wait` for it: without this the process ends with an AirPlay session still
    /// open, and the speaker may refuse or drop the next start's stream.
    pub fn shut_down(&self, wait: std::time::Duration) {
        let (done, finished) = mpsc::channel();
        if self.tx.send(Cmd::Quit(done)).is_ok() && finished.recv_timeout(wait).is_err() {
            log_warn!("player: output not let go of within {wait:?}");
        }
    }

    pub fn send(&self, cmd: Cmd) {
        if self.tx.send(cmd).is_err() {
            // The player thread is gone (it panicked): say so rather than ignore
            // every click while the last status stays on screen.
            let mut st = self.status.lock().unwrap_or_else(PoisonError::into_inner);
            if st.error.as_deref() != Some(PLAYER_GONE) {
                log_error!("player thread is gone");
                st.error = Some(PLAYER_GONE.into());
                st.state = State::Stopped;
            }
        }
    }

    /// A handle with no player behind it: commands wait in the returned receiver,
    /// and the status is what the test sets.
    #[cfg(test)]
    pub fn detached() -> (Self, mpsc::Receiver<Cmd>) {
        let (tx, rx) = mpsc::channel();
        (Self { tx, status: Arc::default() }, rx)
    }

    #[cfg(test)]
    pub fn set_status(&self, change: impl FnOnce(&mut Status)) {
        change(&mut self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    }

    /// The tracks heard since the last call, oldest first.
    pub fn take_played(&self) -> Vec<Played> {
        std::mem::take(&mut self.status.lock().unwrap_or_else(PoisonError::into_inner).played)
    }

    pub fn take_live_songs(&self) -> Vec<LiveSong> {
        std::mem::take(&mut self.status.lock().unwrap_or_else(PoisonError::into_inner).live_songs)
    }

    pub fn status(&self) -> Status {
        // A player thread that panicked while publishing leaves the lock poisoned;
        // the snapshot in it is still the last one.
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_player_shows_an_error() {
        let (tx, rx) = mpsc::channel();
        let status = Arc::new(Mutex::new(Status { state: State::Playing, ..Default::default() }));
        let player = PlayerHandle { tx, status };
        drop(rx); // the player thread ended
        player.send(Cmd::Toggle);
        let st = player.status();
        assert_eq!(st.error.as_deref(), Some(PLAYER_GONE));
        assert_eq!(st.state, State::Stopped);
    }
}
