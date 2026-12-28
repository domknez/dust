//! The playback loop: turns commands into queue changes, keeps one track decoding
//! into the active output, and publishes a [`Status`] snapshot for the UI.
//!
//! Near the end of a track the next one is opened on a worker thread
//! ([`super::preload`]). When the current track has been decoded to its end the
//! engine switches to it at once, behind what the output still has queued of the
//! old one (a [`Handoff`]), so track changes don't wait for the network or for the
//! output to drain. With a crossfade set, the switch comes that long before the
//! end instead, and the old track plays out under the new one ([`Outgoing`]).
//!
//! Each decoded packet goes through [`super::dsp`] on its way to the output: podcast
//! speed, the crossfade's mix, then the equalizer.

use super::awake::{self, Awake};
use super::dsp::{self, eq::Equalizer, stretch::Stretcher};
use super::library::SharedLibrary;
use super::listens::ListenTracker;
use super::preload::{self, Preload, Spawner};
use super::queue::{Flow, Queue, Removed};
use super::sleep::{SleepTimer, Tick};
use super::{Cmd, LiveSong, Output, Repeat, State, Status};
use crate::media::{Decoded, OpenError, Playback};
use crate::model::{Quality, Track, TrackId};
use crate::output::{self, RATE, Sink};
use eframe::egui;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often position updates reach the UI while playing.
const PUBLISH_EVERY: Duration = Duration::from_millis(250);
/// Minimum time between automatic reconnects of a lost output.
const RECOVER_EVERY: Duration = Duration::from_secs(3);
/// The first tries again after a loss come sooner than [`RECOVER_EVERY`]: the
/// usual loss is macOS's local-network privacy redoing its rules (whenever any
/// app is installed or updated), which cuts the speaker off for well under a
/// second.
const FIRST_RETRIES: [Duration; 3] = [Duration::from_millis(300), Duration::from_millis(700), Duration::from_millis(1500)];
/// How long a lost output is tried again (a Wi-Fi reconnect, a new address)
/// before playing on this computer instead. A speaker can be off the network for
/// well over 15 s (seen: *No route to host* for a minute and more), and playing
/// on in the room the listener isn't in is worse than a pause.
const RECONNECT_FOR: Duration = Duration::from_secs(60);
/// How often a track the network kept from opening is tried again, and for how long
/// before playback stops there.
const RETRY_EVERY: Duration = Duration::from_secs(3);
const RETRY_FOR: Duration = Duration::from_secs(60);
/// How often to look whether it opened.
const RETRY_POLL: Duration = Duration::from_millis(100);
/// "Previous" restarts the track instead when past this point (seconds).
const RESTART_THRESHOLD: f64 = 3.0;
/// Consecutive unplayable tracks skipped before giving up.
const MAX_OPEN_FAILURES: usize = 3;
/// Start opening the next track when the current one has this long (s) left to
/// decode.
const PRELOAD_BEFORE: f64 = 10.0;
/// Most samples handed to the sink at once (about 46 ms of stereo): sinks take a
/// write whole or not at all, so a packet bigger than their buffer (a FLAC block
/// of 16384 frames) goes in parts.
const WRITE_CHUNK: usize = 4096;
/// How long to wait for the sink to make room, and for a preload to finish.
const ROOM_WAIT: Duration = Duration::from_millis(10);
const PRELOAD_WAIT: Duration = Duration::from_millis(5);
/// How long to wait for the sink to play out the end of a track.
const DRAIN_WAIT: Duration = Duration::from_millis(20);

/// Builds the audio output for an [`Output`] at a volume: [`output::open`] in the
/// app, fakes in tests.
pub type SinkFactory = Box<dyn Fn(&Output, f32) -> Result<Box<dyn Sink>, String>>;

/// A track switched to without draining the output: the previous track is still
/// in the output's queue, so it's what the status shows, and the listen reports
/// change over only once the new track is heard.
struct Handoff {
    /// The previous track and its queue index.
    track: Track,
    index: usize,
    /// Track time where the previous track's audio ended.
    ended_at: f64,
    /// Track time the new track's audio starts at.
    starts_at: f64,
    /// The new track, whose listen starts once it's heard.
    next: Track,
}

/// How much a song whose loudness isn't known is turned down with loudness evened
/// out (dB): about what a typical modern master needs, so it doesn't stand out
/// among the songs turned down to the reference.
const UNKNOWN_GAIN: f32 = -5.0;

/// The previous track playing out under the new one during a crossfade.
struct Outgoing {
    stream: Box<dyn Playback>,
    /// Its own loudness level (see [`dsp::level`]).
    level: f32,
    /// Decoded and not mixed in yet.
    buf: Vec<i16>,
    /// Frames of the fade mixed so far, and in all.
    done: usize,
    total: usize,
    /// The stream broke off: nothing more comes from it.
    broken: bool,
}

/// An output lost mid-playback, being set up again.
struct Reconnect {
    since: Instant,
    /// Tries made since the loss.
    tries: usize,
    /// Where playback was when it was lost: it carries on from there.
    position: f64,
}

/// The current track, waiting for the network to come back (at
/// [`Engine::restored_at`]).
struct Retry {
    since: Instant,
    /// When to try next.
    next: Instant,
    /// A try under way, off the player thread so commands still count.
    opening: Option<Receiver<preload::Opened>>,
}

pub struct Engine {
    rx: Receiver<Cmd>,
    status: Arc<Mutex<Status>>,
    ctx: egui::Context,
    library: Option<SharedLibrary>,
    /// Which source `library` is.
    /// The [`data_key`](crate::source::Source::data_key) of the source in use: a
    /// family member of a Deezer plan is a source of its own here.
    source: Option<String>,
    quality: Quality,
    queue: Queue,
    listens: ListenTracker,
    output: Output,
    sink: Option<Box<dyn Sink>>,
    make_sink: SinkFactory,
    volume: f32,
    repeat: Repeat,
    sleep: SleepTimer,
    stream: Option<Box<dyn Playback>>,
    /// The next track, being opened ahead (see [`Engine::update_preload`]).
    preload: Option<Preload>,
    /// Runs preloads off the player thread.
    spawn: Spawner,
    /// The previous track still playing out after a drain-free switch.
    handoff: Option<Handoff>,
    playing: bool,
    /// Decoded samples the sink hasn't accepted yet, and the track time they end at.
    pending: Vec<i16>,
    pending_end: f64,
    last_publish: Instant,
    alive: bool,
    /// The current track waiting for play (a restored queue, or one stopped by an
    /// error) or for the network: the position to start it at.
    restored_at: Option<f64>,
    /// The network dropped: the current track is tried again until it opens.
    retry: Option<Retry>,
    /// Where the stream last broke off mid-track and was opened again: breaking off
    /// there once more stops playback instead of retrying forever.
    broken_at: Option<f64>,
    /// The song the station playing says is on, and how long it's been heard (for
    /// the sleep timer and scrobbling).
    on_air: Option<OnAir>,
    /// The station's song handed over last, so one stopped and played again isn't
    /// handed over twice.
    last_handed: Option<(TrackId, String)>,
    /// Last automatic reconnect of a lost output (rate limit).
    last_recover: Option<Instant>,
    /// A lost output not reached again yet: playback waits for it.
    reconnect: Option<Reconnect>,
    /// Held while playing so the OS doesn't throttle dust.
    awake: Option<Awake>,
    /// Seconds each track blends into the next; 0 for none.
    crossfade: f64,
    outgoing: Option<Outgoing>,
    /// Turn each track up or down to dust's reference loudness (its `gain`).
    even_loudness: bool,
    eq: Equalizer,
    /// How fast episodes play, and the stretcher doing it while one plays at
    /// other than 1.
    podcast_speed: f64,
    stretcher: Option<Stretcher>,
    /// Where episodes were left (see [`Engine::start_of`]).
    episode_starts: Arc<std::collections::HashMap<TrackId, f64>>,
}

impl Engine {
    pub fn new(rx: Receiver<Cmd>, status: Arc<Mutex<Status>>, ctx: egui::Context, volume: f32) -> Self {
        Self::with_outputs(rx, status, ctx, volume, Box::new(output::open))
    }

    pub fn with_outputs(rx: Receiver<Cmd>, status: Arc<Mutex<Status>>, ctx: egui::Context, volume: f32, make_sink: SinkFactory) -> Self {
        Self {
            rx,
            status,
            ctx,
            library: None,
            source: None,
            quality: Quality::Mp3_320,
            queue: Queue::default(),
            listens: ListenTracker::new(),
            output: Output::Local,
            sink: None,
            make_sink,
            volume,
            repeat: Repeat::Off,
            sleep: SleepTimer::default(),
            stream: None,
            preload: None,
            spawn: Box::new(preload::spawn_thread),
            handoff: None,
            playing: false,
            pending: Vec::new(),
            pending_end: 0.0,
            last_publish: Instant::now(),
            alive: true,
            restored_at: None,
            retry: None,
            broken_at: None,
            on_air: None,
            last_handed: None,
            last_recover: None,
            reconnect: None,
            awake: None,
            crossfade: 0.0,
            outgoing: None,
            even_loudness: false,
            eq: Equalizer::default(),
            podcast_speed: 1.0,
            stretcher: None,
            episode_starts: Arc::default(),
        }
    }

    pub fn run(mut self) {
        awake::high_priority_thread();
        let mut tick = Instant::now();
        let mut was_playing = false;
        while self.alive {
            // Count listened time only across intervals where audio was playing.
            let now = Instant::now();
            if was_playing {
                self.listens.heard(now - tick);
                if let Some(song) = self.on_air.as_mut() {
                    song.heard += now - tick;
                }
            }
            tick = now;
            self.recover_output();
            self.retry_open();
            if self.sleep_due() {
                self.publish(true);
            }
            let busy = self.playing && self.stream.is_some() && self.reconnect.is_none();
            was_playing = busy;
            if self.reconnect.is_some() || self.retry.is_some() {
                // Waiting for the output or the network to come back: commands still count.
                let gap = if self.retry.is_some() { RETRY_POLL } else { self.recover_gap() };
                match self.rx.recv_timeout(gap) {
                    Ok(cmd) => self.handle(cmd),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else if busy {
                match self.rx.try_recv() {
                    Ok(cmd) => self.handle(cmd),
                    Err(TryRecvError::Empty) => self.step(),
                    Err(TryRecvError::Disconnected) => return,
                }
                self.station_tick();
                if self.last_publish.elapsed() > PUBLISH_EVERY {
                    self.publish(false);
                }
            } else {
                match self.rx.recv() {
                    Ok(cmd) => self.handle(cmd),
                    Err(_) => return,
                }
            }
        }
    }

    // ------------------------------------------------------------ commands

    fn handle(&mut self, cmd: Cmd) {
        // Another output picked: no point trying the lost one first.
        if !matches!(cmd, Cmd::Output(_)) {
            self.recover_output();
        }
        self.sleep_due();
        // These move entries around: the previous track's index would go stale.
        if matches!(cmd, Cmd::Remove(_) | Cmd::Move(..) | Cmd::Shuffle(_)) {
            self.end_handoff();
        }
        match cmd {
            Cmd::Client(client) => self.set_source(client.data_key().to_string(), Arc::new(client)),
            Cmd::Quality(q) => {
                if q != self.quality {
                    self.preload = None; // opened in the old quality
                }
                self.quality = q;
            }
            Cmd::ReportListens(on) => self.listens.enabled = on,
            Cmd::Heard(heard) => self.queue.set_heard(heard),
            Cmd::EpisodeStarts(starts) => self.episode_starts = starts,
            Cmd::Banned(banned) => self.set_banned(banned),
            Cmd::SkipBanned => self.skip_banned(),
            Cmd::Output(o) => self.switch_output(o),
            Cmd::Quit(done) => {
                // Dropping the sink tears its session down (briefly, see the sink).
                self.sink = None;
                self.stream = None;
                self.alive = false;
                let _ = done.send(());
            }

            Cmd::Play(tracks, index) => {
                self.queue.play(tracks, index);
                self.start_track(0.0);
            }
            Cmd::PlayFlow(mood) => self.play_flow(mood),
            Cmd::Toggle => self.toggle(),
            Cmd::Resume if self.playing || self.stream.is_none() => {}
            Cmd::Pause if !self.playing => {}
            Cmd::Resume | Cmd::Pause => self.toggle(),
            Cmd::Next => self.next(),
            Cmd::Prev => self.previous(),
            Cmd::Seek(t) => self.seek(t),
            Cmd::Volume(v) => self.set_volume(v),
            Cmd::VolumeStep(d) => self.set_volume((self.volume + d).clamp(0.0, 1.0)),
            Cmd::Shuffle(on) => self.queue.set_shuffle(on),
            Cmd::Repeat(r) => self.repeat = r,
            Cmd::Sleep(s) => {
                if self.sleep.set(s) {
                    self.restore_volume();
                }
            }
            Cmd::Crossfade(secs) => self.crossfade = f64::from(secs.max(0.0)),
            Cmd::EvenLoudness(on) => self.even_loudness = on,
            Cmd::Eq(Some(gains)) => self.eq.set(gains),
            Cmd::Eq(None) => self.eq.clear(),
            Cmd::Speed(speed) => self.set_speed(f64::from(speed.clamp(0.5, 3.0))),

            Cmd::Enqueue(tracks) => self.queue.enqueue(tracks),
            Cmd::PlayNext(tracks) => self.queue.play_next(tracks),
            Cmd::GuestPick(track) => {
                // At the end of the queue (or with none), the music had stopped:
                // the pick plays.
                let idle = self.stream.is_none() && self.retry.is_none() && !self.queue.has_next();
                if let Some(at) = self.queue.add_guest(*track)
                    && idle
                    && self.queue.jump_to(at)
                {
                    self.start_track(0.0);
                }
            }
            Cmd::Remove(i) => match self.queue.remove(i) {
                Removed::Current { replaced: true } => self.start_track(0.0),
                Removed::Current { replaced: false } => self.stop(),
                Removed::Other | Removed::Nothing => {}
            },
            Cmd::Move(from, to) => self.queue.move_entry(from, to),
            Cmd::JumpTo(i) => {
                if self.queue.jump_to(i) {
                    self.start_track(0.0);
                }
            }
            Cmd::ClearUpcoming => self.queue.clear_upcoming(),
            Cmd::Clear => {
                self.stop();
                // Gone at once, not after what the output still holds.
                if let Some(s) = self.sink.as_mut() {
                    s.flush();
                }
                self.queue.replace(Vec::new(), 0);
                self.restored_at = None;
            }
            Cmd::Restore { tracks, index, position, flow } => {
                if self.queue.is_empty() && self.stream.is_none() && index < tracks.len() {
                    self.queue.replace(tracks, index);
                    self.queue.flow = flow;
                    self.restored_at = Some(position);
                }
            }
        }
        self.publish(true);
    }

    fn play_flow(&mut self, mood: Option<String>) {
        self.queue.start_flow(Flow { mood });
        if self.extend_flow() {
            self.start_track(0.0);
        } else {
            self.queue.flow = None;
            // The track waiting for the network went with the queue.
            if self.retry.is_some() {
                self.stop();
                self.restored_at = None;
            }
        }
    }

    fn toggle(&mut self) {
        if self.retry.is_some() {
            log_debug!("pause: not waiting for the network any more");
            self.halt(self.restored_at.unwrap_or(0.0));
            if let Some(s) = self.sink.as_mut() {
                s.pause();
            }
        } else if self.stream.is_none() {
            if !self.queue.is_empty() {
                let at = self.restored_at.unwrap_or(0.0);
                self.start_track(at);
            }
        } else if self.playing {
            log_debug!("pause");
            self.playing = false;
            let pos = self.position();
            let seek_back = self.sink.as_mut().is_some_and(|s| {
                s.pause();
                s.drops_buffer_on_pause()
            });
            // A station connects again on play anyway.
            if seek_back && !self.queue.current().is_some_and(Track::is_radio) {
                self.reposition(pos);
            }
        } else if self.queue.current().is_some_and(Track::is_radio) {
            // Live: on from now, not from where it was paused.
            log_debug!("resume a station: connecting again");
            self.start_track(0.0);
        } else {
            log_debug!("resume");
            self.playing = true;
            if let Some(s) = self.sink.as_mut() {
                s.resume();
            }
        }
    }

    /// Flow leaves `banned` out from now on, and drops what's queued of it.
    /// Only entries after the current one go, so a handoff's index stays right.
    fn set_banned(&mut self, banned: Arc<crate::model::Banned>) {
        self.queue.set_banned(banned);
        if self.queue.flow.is_some() {
            self.queue.drop_banned_upcoming();
        }
    }

    /// The track playing was just banned: on to the next, playing or paused as it
    /// was; stopped at the end of the queue.
    fn skip_banned(&mut self) {
        if !self.queue.current().is_some_and(|t| self.queue.is_banned(t)) {
            return;
        }
        self.end_handoff();
        let playing = self.playing;
        let moved = self.forward();
        if moved && playing {
            self.start_track(0.0);
        } else {
            // Paused (or nothing left): the next starts from the top when resumed.
            self.stop();
            self.restored_at = None;
        }
    }

    fn next(&mut self) {
        if self.forward() {
            self.start_track(0.0);
        }
    }

    /// Move to the next entry: more Flow when it runs out, back to the start with
    /// repeat on. Returns false at the end of the queue.
    fn forward(&mut self) -> bool {
        if !self.queue.has_next() {
            self.extend_flow();
        }
        self.queue.advance() || (self.repeat != Repeat::Off && self.queue.flow.is_none() && self.queue.jump_to(0))
    }

    fn previous(&mut self) {
        if self.position() > RESTART_THRESHOLD || !self.queue.back() {
            self.seek(0.0);
        } else {
            self.start_track(0.0);
        }
    }

    fn set_volume(&mut self, v: f32) {
        self.volume = v;
        if let Some(s) = self.sink.as_mut() {
            s.set_volume(v);
        }
    }

    /// The output stopped working (e.g. the network path to an AirPlay speaker went
    /// away when Ethernet was unplugged, or Wi-Fi reconnected): set it up again over
    /// whatever network is there now and carry on from the same position. Tried
    /// every few seconds for a while, as the network may take that long to come
    /// back; then this computer plays instead.
    fn recover_output(&mut self) {
        let lost = self.sink.as_ref().is_some_and(|s| !s.healthy());
        // A working sink again (or another output picked): nothing to wait for.
        if self.sink.is_some() && !lost {
            self.reconnect = None;
            return;
        }
        if !lost && self.reconnect.is_none() {
            return;
        }
        if self.last_recover.is_some_and(|t| t.elapsed() < self.recover_gap()) {
            return;
        }
        self.last_recover = Some(Instant::now());
        let reconnect = self.reconnect.take().unwrap_or_else(|| {
            log_warn!("{}: connection lost, reconnecting", self.output.name());
            Reconnect { since: Instant::now(), tries: 0, position: self.position() }
        });
        let reconnect = Reconnect { tries: reconnect.tries + 1, ..reconnect };
        self.sink = None;
        if self.stream.is_none() {
            return; // nothing playing: set up when something does
        }
        match (self.make_sink)(&self.output, self.volume) {
            Ok(sink) => {
                log_info!("{}: reconnected", self.output.name());
                self.sink = Some(sink);
                self.carry_on_at(reconnect.position);
                self.sleep_due(); // a sleep fade's level on the new sink
            }
            Err(e) if reconnect.since.elapsed() < RECONNECT_FOR => {
                log_debug!("{}: not reachable yet: {e}", self.output.name());
                self.reconnect = Some(reconnect);
            }
            Err(e) => {
                self.error(format!("{}: {e}", self.output.name()));
                self.output = Output::Local;
                self.ensure_sink();
                self.carry_on_at(reconnect.position);
                self.sleep_due();
            }
        }
        self.publish(true);
    }

    /// How long after the last try the next one comes: soon at first while
    /// reconnecting, otherwise (a loss right after a reconnect, say) a while.
    fn recover_gap(&self) -> Duration {
        self.reconnect.as_ref().and_then(|r| FIRST_RETRIES.get(r.tries.saturating_sub(1))).copied().unwrap_or(RECOVER_EVERY)
    }

    /// Pick up at `position` on a new sink, paused if playback is.
    fn carry_on_at(&mut self, position: f64) {
        self.reposition(position);
        if !self.playing
            && let Some(s) = self.sink.as_mut()
        {
            s.pause();
        }
    }

    fn switch_output(&mut self, output: Output) {
        log_debug!("output -> {} (volume {:.2})", output.name(), self.volume);
        let pos = self.reconnect.take().map_or_else(|| self.position(), |r| r.position);
        self.sink = None; // tear down first: may be the same device
        self.output = output;
        if self.stream.is_some() {
            self.ensure_sink();
            self.carry_on_at(pos);
        }
    }

    // ------------------------------------------------------------ tracks

    /// Append the next batch of Flow tracks. Returns whether anything was added.
    fn extend_flow(&mut self) -> bool {
        let (Some(flow), Some(library)) = (self.queue.flow.clone(), self.library.clone()) else { return false };
        match library.flow(flow.mood.as_deref()) {
            Ok(tracks) => self.queue.extend_unique(tracks),
            Err(e) => {
                self.error(format!("Flow: {e}"));
                false
            }
        }
    }

    /// (Re)start the current queue entry at `at` seconds, skipping unplayable tracks.
    /// A network problem waits at the track instead (see [`Engine::hold`]).
    fn start_track(&mut self, at: f64) {
        // The track playing, started over: from where asked, not where it was left.
        let again = self.stream.as_ref().map(|s| s.song_id());
        self.restored_at = None;
        self.retry = None;
        // The new track replaces both: the old one's rest is flushed, and the one
        // switched to (if any) was never heard.
        self.handoff = None;
        self.preload = None;
        self.finish_listen();
        self.stream = None;
        self.pending.clear();
        self.reset_dsp();
        self.playing = true;
        lock(&self.status).error = None;
        self.publish(true);
        match self.reconnect.as_mut() {
            // The output is being set up again: it picks up the new track there.
            Some(r) => r.position = at,
            None => self.ensure_sink(),
        }
        log_debug!("start track at {at:.1} s on {} (flush)", self.output.name());
        if let Some(s) = self.sink.as_mut() {
            s.flush();
            s.resume();
        }
        let mut failures = 0;
        while let Some(track) = self.queue.current().cloned() {
            let at = self.start_of(&track, at, again.as_ref());
            match self.open(&track, at) {
                Ok(stream) => {
                    self.begin(stream, &track);
                    return;
                }
                Err(e @ (OpenError::Transient(_) | OpenError::Blocked(_))) => {
                    self.hold(&e, at);
                    return;
                }
                Err(OpenError::Unavailable(e)) => {
                    self.error(format!("{} – {}: {e}", track.artist, track.title));
                    failures += 1;
                    if failures >= MAX_OPEN_FAILURES || !self.queue.advance() {
                        break;
                    }
                }
            }
        }
        self.playing = false;
    }

    /// Continue with the next track after the current one ended and the sink drained
    /// (no preloaded track to switch to), without flushing the sink.
    fn continue_after_end(&mut self) {
        if self.stops_here() {
            self.sleep_now();
            return;
        }
        if self.repeat != Repeat::One && !self.forward() {
            self.stop();
            return;
        }
        let Some(track) = self.queue.current().cloned() else {
            self.stop();
            return;
        };
        log_debug!("track ended, continuing on {} without a flush", self.output.name());
        // A track shorter than the sink's buffer may end before it was heard to start.
        self.end_handoff();
        self.finish_listen();
        let again = (self.repeat == Repeat::One).then(|| track.id.clone());
        let at = self.start_of(&track, 0.0, again.as_ref());
        match self.open(&track, at) {
            Ok(stream) => self.begin(stream, &track),
            Err(e @ (OpenError::Transient(_) | OpenError::Blocked(_))) => self.hold(&e, at),
            Err(OpenError::Unavailable(e)) => {
                self.error(format!("{} – {}: {e}", track.artist, track.title));
                self.start_track(0.0);
            }
        }
    }

    /// Opening the current track failed for a reason that isn't the track's, so
    /// others would fail the same way: with the network gone, wait for it at `at`
    /// (see [`Engine::retry_open`]); otherwise, or when paused, stop there.
    fn hold(&mut self, why: &OpenError, at: f64) {
        self.track_error(why);
        if !self.playing || !matches!(why, OpenError::Transient(_)) {
            self.halt(at);
            return;
        }
        // The listen stays open: the track goes on once it opens.
        self.end_handoff();
        self.preload = None;
        self.outgoing = None;
        self.stream = None;
        self.restored_at = Some(at);
        let now = Instant::now();
        self.retry = Some(Retry { since: now, next: now + RETRY_EVERY, opening: None });
    }

    /// Stop at the current track, waiting at `at` for play to try again.
    fn halt(&mut self, at: f64) {
        self.stop();
        self.restored_at = Some(at);
    }

    /// Waiting for the network: try the track again when it's time, and play on from
    /// where it was once it opens. Given up after [`RETRY_FOR`].
    fn retry_open(&mut self) {
        let at = self.restored_at.unwrap_or(0.0);
        let Some(retry) = self.retry.as_mut() else { return };
        let Some(rx) = &retry.opening else {
            if Instant::now() >= retry.next
                && let (Some(library), Some(track)) = (self.library.clone(), self.queue.current())
            {
                retry.opening = Some(preload::open_on_worker(&self.spawn, library, track, self.quality, at));
            }
            return;
        };
        let opened = match rx.try_recv() {
            Ok(opened) => opened,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err(OpenError::Transient("the track couldn't be opened".into())),
        };
        match opened {
            Ok(stream) => self.play_on(stream, at),
            Err(OpenError::Transient(_)) if retry.since.elapsed() < RETRY_FOR => {
                retry.opening = None;
                retry.next = Instant::now() + RETRY_EVERY;
                return;
            }
            Err(e @ (OpenError::Transient(_) | OpenError::Blocked(_))) => {
                self.track_error(e);
                self.halt(at);
            }
            // The track's own problem after all: skipped the usual way.
            Err(OpenError::Unavailable(_)) => self.start_track(at),
        }
        self.publish(true);
    }

    /// The network is back and the current track open again at `at`: play it, behind
    /// what the sink may still have of it.
    fn play_on(&mut self, stream: Box<dyn Playback>, at: f64) {
        let Some(track) = self.queue.current().cloned() else { return self.stop() };
        self.retry = None;
        self.restored_at = None;
        lock(&self.status).error = None;
        // The output lost meanwhile too (an AirPlay speaker on the same Wi-Fi): given
        // its time to come back, rather than playing on this computer right away.
        if self.sink.is_none() {
            let lost = Reconnect { since: Instant::now(), tries: 0, position: at };
            self.reconnect.get_or_insert(lost).position = at;
        }
        // Breaking off at the same place once more still stops there.
        let broken_at = self.broken_at.filter(|b| *b == at);
        self.begin(stream, &track);
        self.broken_at = broken_at;
    }

    fn open(&self, track: &Track, at: f64) -> Result<Box<dyn Playback>, OpenError> {
        let library = self.library.as_ref().ok_or_else(|| OpenError::Blocked("Not logged in".into()))?;
        let started = Instant::now();
        let opened = library.open(track, self.quality, at);
        preload::log_opened(track, at, started, &opened);
        opened
    }

    fn begin(&mut self, stream: Box<dyn Playback>, track: &Track) {
        self.stream = Some(stream);
        // The same station again (played after a pause, connected again): its song
        // goes on.
        if self.on_air.as_ref().is_some_and(|song| song.station_id != track.id) {
            self.finish_on_air();
        }
        self.broken_at = None;
        self.fit_stretcher();
        if let Some(s) = self.stretcher.as_mut() {
            s.reset();
        }
        self.start_listen(track);
        self.log_loudness(track);
    }

    fn log_loudness(&self, track: &Track) {
        if self.even_loudness && !track.is_episode() {
            let db = track.gain.unwrap_or(UNKNOWN_GAIN);
            let known = if track.gain.is_some() { "" } else { " (loudness unknown)" };
            log_debug!("{} – {}: loudness evened out by {db:+.1} dB{known}", track.artist, track.title);
        }
    }

    /// Start counting the current stream as a listen of `track`.
    fn start_listen(&mut self, track: &Track) {
        // Podcast episodes and radio stations aren't songs: a source's listen
        // reports (Deezer's history and Flow, a server's play counts, Last.fm) are
        // for songs only.
        let Some(stream) = self.stream.as_ref().filter(|_| track.is_song()) else { return };
        // Back after a network drop: the same listen goes on.
        if self.listens.counting() {
            return;
        }
        let Some(source) = self.source.clone() else { return };
        let flow = self.queue.flow.clone();
        self.listens.start(self.library.as_deref(), source, stream.song_id(), stream.format(), track, flow);
    }

    /// A station moved on to another song: with the sleep timer set to the end of
    /// a track (or album, or queue: a station has nothing after it), that's it.
    fn station_tick(&mut self) {
        let Some(title) = self.stream.as_ref().and_then(|s| s.live()).and_then(|live| live.title()) else { return };
        let Some(station) = self.queue.current().filter(|t| t.is_radio()).cloned() else { return };
        if self.on_air.as_ref().is_some_and(|song| song.title == title && song.station_id == station.id) {
            return;
        }
        let song_ended = self.on_air.is_some();
        self.finish_on_air();
        let handed = self.last_handed.as_ref().is_some_and(|(id, last)| *id == station.id && *last == title);
        self.on_air =
            Some(OnAir { station_id: station.id, station: station.title, title, started_unix: unix_now(), heard: Duration::ZERO, handed });
        if song_ended && self.sleep.stops_after(None, None, true) {
            self.sleep_now();
            self.publish(true);
        }
    }

    /// The station's song is over (another began, or the station stopped): hand
    /// it to the UI, for scrobbling.
    fn finish_on_air(&mut self) {
        if let Some(song) = self.on_air.take() {
            self.last_handed = Some((song.station_id.clone(), song.title.clone()));
            if song.handed {
                return;
            }
            let heard_secs = song.heard.as_secs();
            lock(&self.status).live_songs.push(LiveSong {
                station: song.station,
                title: song.title,
                started_unix: song.started_unix,
                heard_secs,
            });
        }
    }

    /// The current listen is over: report it, and hand it to the UI's play history.
    fn finish_listen(&mut self) {
        if let Some(played) = self.listens.finish(self.library.as_deref()) {
            lock(&self.status).played.push(played);
        }
    }

    // ------------------------------------------------------------ preloading

    /// The queue entry the current track continues with when it ends, as
    /// [`Engine::continue_after_end`] would pick it. None at the end of the queue, or
    /// when endless Flow needs more tracks first.
    fn upcoming(&self) -> Option<&Track> {
        if self.repeat == Repeat::One {
            self.queue.current()
        } else if self.queue.has_next() {
            self.queue.get(self.queue.index() + 1)
        } else if self.repeat != Repeat::Off && self.queue.flow.is_none() {
            self.queue.get(0)
        } else {
            None
        }
    }

    /// In the last [`PRELOAD_BEFORE`] seconds of the current track, have the upcoming
    /// one opening (or opened) on a worker, or more Flow on its way when the queue
    /// ran out. A preload that is no longer for the upcoming entry (the queue,
    /// shuffle or repeat changed) is dropped and the right one started; one outside
    /// that window (a seek back) is dropped.
    fn update_preload(&mut self) {
        let due = !self.stops_here()
            && self.stream.as_ref().is_some_and(|s| {
                s.finished()
                    || self
                        .queue
                        .current()
                        .is_some_and(|t| t.duration > 0 && s.written() >= t.duration as f64 - PRELOAD_BEFORE.max(self.crossfade + 5.0))
            });
        // From an episode to music (or back) at another speed, the output drains
        // before the next track opens (see `hand_over`): nothing to open ahead.
        let other_speed =
            matches!((self.queue.current(), self.upcoming()), (Some(now), Some(next)) if self.speed_of(now) != self.speed_of(next));
        if !due || other_speed {
            self.preload = None;
            return;
        }
        if let Some((flow, tracks)) = self.preload.as_mut().and_then(Preload::poll) {
            // Still the same Flow (not cleared or replaced meanwhile), and new tracks.
            if self.queue.flow.as_ref() == Some(&flow) && self.queue.extend_unique(tracks) {
                self.preload = None;
            }
        }
        let Some(library) = self.library.clone() else { return };
        match (self.upcoming(), &self.preload) {
            (Some(next), Some(p)) if p.is_for(&next.id) => {}
            (Some(next), _) => {
                let again = (self.repeat == Repeat::One).then(|| next.id.clone());
                let at = self.start_of(next, 0.0, again.as_ref());
                self.preload = Some(Preload::open(&self.spawn, library, next, self.quality, at));
            }
            (None, Some(Preload::Refilling { .. } | Preload::Failed { id: None })) => {}
            (None, _) => {
                self.preload = match self.queue.flow.clone() {
                    Some(flow) if self.repeat != Repeat::One && !self.queue.has_next() => Some(Preload::refill(&self.spawn, library, flow)),
                    _ => None,
                }
            }
        }
    }

    /// Switch to the preloaded next track right away, behind what the sink still has
    /// of this one: once the current track is decoded to its end, or, with `fade`,
    /// the crossfade before its end (the rest of it then plays out under the new
    /// one). Returns whether it did.
    fn hand_over(&mut self, fade: bool) -> bool {
        let (Some(next), Some(preload)) = (self.upcoming(), self.preload.as_ref()) else { return false };
        if !matches!(preload, Preload::Ready { .. }) || !preload.is_for(&next.id) {
            return false;
        }
        // The sink's queue plays at one speed: from an episode to music, or the
        // other way, let it drain first.
        if self.queue.current().is_some_and(|t| self.speed_of(t) != self.speed_of(next)) {
            return false;
        }
        let Some((_, playback)) = self.preload.take().and_then(Preload::take_ready) else { return false };
        let (Some(previous), Some(ended_at)) = (self.queue.current().cloned(), self.stream.as_ref().map(|s| s.written())) else {
            return false;
        };
        let index = self.queue.index();
        // No network here: there is a next entry (or repeat goes back to the first).
        if self.repeat != Repeat::One && !self.forward() {
            return false;
        }
        let Some(next) = self.queue.current().cloned() else { return false };
        let starts_at = playback.written();
        // The new track's listen starts when it's heard (see `settle_handoff`).
        self.end_handoff();
        let old = self.stream.replace(playback);
        if fade {
            let left = (f64::from(previous.duration) - ended_at).clamp(0.5, self.crossfade);
            log_debug!("{} – {}: crossfading into the preloaded {} over {left:.1} s", previous.artist, previous.title, next.id);
            let level = self.level_of(Some(&previous));
            let total = (left * f64::from(RATE)) as usize;
            self.outgoing = old.map(|stream| Outgoing { stream, level, buf: Vec::new(), done: 0, total, broken: false });
        } else {
            log_debug!("{} – {} ended; switching to the preloaded {} without draining", previous.artist, previous.title, next.id);
        }
        self.broken_at = None;
        if let Some(s) = self.stretcher.as_mut() {
            s.reset();
        }
        self.log_loudness(&next);
        self.handoff = Some(Handoff { track: previous, index, ended_at, starts_at, next });
        true
    }

    /// Whether the current track is far enough in to crossfade into the next one,
    /// opened and ready. Not with episodes, repeat one, or tracks of one album
    /// (those play gapless, as the album runs), nor when the length isn't known.
    fn fade_due(&self) -> bool {
        if self.crossfade <= 0.0 || self.outgoing.is_some() || self.handoff.is_some() || self.repeat == Repeat::One || self.stops_here() {
            return false;
        }
        let (Some(current), Some(next), Some(stream)) = (self.queue.current(), self.upcoming(), self.stream.as_ref()) else { return false };
        let same_album = !current.album_id.is_empty() && current.album_id == next.album_id;
        let fits = |t: &Track| t.duration > 0 && f64::from(t.duration) > 2.0 * self.crossfade;
        !current.is_episode()
            && !next.is_episode()
            && !same_album
            && fits(current)
            && fits(next)
            && !stream.finished()
            && stream.written() >= f64::from(current.duration) - self.crossfade
            && self.preload.as_ref().is_some_and(|p| matches!(p, Preload::Ready { .. }) && p.is_for(&next.id))
    }

    /// Once the sink plays the track switched to, report the previous track's listen
    /// and start the new one's, and show it.
    fn settle_handoff(&mut self) {
        if self.handoff.as_ref().is_some_and(|h| self.heard_position() >= h.starts_at) {
            self.end_handoff();
            self.publish(true);
        }
    }

    /// Finish a handoff now: the previous track's listen ends, the new one's starts.
    fn end_handoff(&mut self) {
        let Some(handoff) = self.handoff.take() else { return };
        self.finish_listen();
        self.start_listen(&handoff.next);
    }

    /// The sleep timer ran out: pause. Returns whether it did (also when nothing was
    /// playing; the timer is cleared either way). Before that, fade out.
    fn sleep_due(&mut self) -> bool {
        match self.sleep.tick(Instant::now(), self.playing) {
            Tick::Waiting => false,
            Tick::Fade(level) => {
                if let Some(s) = self.sink.as_mut() {
                    s.set_volume(self.volume * level);
                }
                false
            }
            Tick::Due { restore } => {
                if self.playing && (self.stream.is_some() || self.retry.is_some()) {
                    log_info!("sleep timer: pausing");
                    self.toggle();
                }
                // Back to the listener's volume, so the next play isn't silent.
                if restore {
                    self.restore_volume();
                }
                true
            }
        }
    }

    /// The sink plays at the listener's volume again (after a fade).
    fn restore_volume(&mut self) {
        if let Some(s) = self.sink.as_mut() {
            s.set_volume(self.volume);
        }
    }

    /// Whether the sleep timer stops the music when the current track ends.
    fn stops_here(&self) -> bool {
        self.sleep.stops_after(self.queue.current(), self.upcoming(), !self.queue.has_next())
    }

    /// The track ended with the sleep timer set to its end: stop, with the next track
    /// waiting at its start for play.
    fn sleep_now(&mut self) {
        log_info!("sleep timer: stopping at the end of the {}", self.sleep.end_of());
        self.sleep.clear();
        self.end_handoff();
        self.stop();
        if let Some(s) = self.sink.as_mut() {
            s.pause();
        }
        if self.forward() {
            self.restored_at = Some(0.0);
        }
        self.publish(true);
    }

    /// Play from `library` from now on. Another source (or family member) than before
    /// ends playback and empties the queue: its tracks, and listens, belong to the old
    /// one.
    fn set_source(&mut self, key: String, library: SharedLibrary) {
        if self.source.as_ref().is_some_and(|s| *s != key) {
            log_info!("music source changed: stopping and clearing the queue");
            self.stop();
            if let Some(s) = self.sink.as_mut() {
                s.pause();
            }
            self.pending.clear();
            self.reset_dsp();
            self.queue.replace(Vec::new(), 0);
            self.restored_at = None;
        }
        self.source = Some(key);
        self.library = Some(library);
    }

    fn stop(&mut self) {
        // The track switched to (if any) was never heard: only the previous one's
        // listen is reported.
        self.handoff = None;
        self.preload = None;
        self.outgoing = None;
        self.finish_listen();
        self.finish_on_air();
        self.stream = None;
        self.retry = None;
        self.playing = false;
    }

    fn seek(&mut self, t: f64) {
        // A station plays live: there's nowhere to go.
        if self.queue.current().is_some_and(Track::is_radio) {
            return;
        }
        // Restored and not started yet, or waiting for the network: just move where
        // play will begin.
        if self.stream.is_none()
            && let Some(at) = self.restored_at.as_mut()
        {
            *at = t.max(0.0);
            if let Some(retry) = self.retry.as_mut() {
                retry.opening = None; // opened where it was before
                self.listens.seeked();
            }
            return;
        }
        // A seek lands in the track switched to, so its listen is the one that counts it.
        self.end_handoff();
        self.listens.seeked();
        self.reposition(t);
    }

    /// Move the stream to `t` without counting it as the listener seeking (pausing a
    /// speaker or reconnecting to it starts it again from where it was).
    fn reposition(&mut self, t: f64) {
        if let Some(r) = self.reconnect.as_mut() {
            r.position = t.max(0.0);
        }
        // The previous track's rest is flushed below: the new one is what plays.
        self.end_handoff();
        if self.stream.is_none() {
            return;
        }
        self.pending.clear();
        self.reset_dsp();
        let Some(stream) = self.stream.as_mut() else { return };
        log_debug!("seek to {t:.1} s");
        let t = t.max(0.0);
        if stream.needs_reopen_for(t) {
            match stream.reopen(t) {
                Ok(reopened) => self.stream = Some(reopened),
                Err(e @ (OpenError::Transient(_) | OpenError::Blocked(_))) => {
                    self.hold(&e, t);
                    return;
                }
                Err(OpenError::Unavailable(_)) => {
                    // The CDN URL may have expired; resolve it again.
                    self.start_track(t);
                    return;
                }
            }
        } else {
            stream.skip_to(t);
        }
        if let Some(sink) = self.sink.as_mut() {
            sink.flush();
        }
    }

    // ------------------------------------------------------------ audio

    fn ensure_sink(&mut self) {
        if self.sink.is_some() {
            return;
        }
        match (self.make_sink)(&self.output, self.volume) {
            Ok(s) => self.sink = Some(s),
            Err(e) => {
                self.error(format!("{}: {e}", self.output.name()));
                if self.output != Output::Local {
                    self.output = Output::Local;
                    self.sink = (self.make_sink)(&Output::Local, self.volume).ok();
                }
            }
        }
    }

    /// One unit of work while playing: feed the sink, or decode the next packet.
    fn step(&mut self) {
        self.settle_handoff();
        if self.sink.is_none() {
            self.playing = false;
            return;
        }
        if !self.pending.is_empty() {
            self.feed();
            return;
        }
        self.update_preload();
        if self.fade_due() && self.hand_over(true) {
            self.publish(true);
        }
        let Some(stream) = self.stream.as_mut() else { return };
        if stream.finished() {
            // What the stretcher still holds is the episode's last moments.
            if let Some(s) = self.stretcher.as_mut().filter(|s| s.held() > 0) {
                s.finish(&mut self.pending);
                self.level_pending();
                self.eq.process(&mut self.pending);
                return;
            }
            self.end_of_stream();
            return;
        }
        match stream.decode_next(&mut self.pending) {
            Decoded::Audio { ends_at } => {
                self.pending_end = ends_at;
                self.process();
            }
            Decoded::Nothing | Decoded::End => {}
            Decoded::Broken(why) => self.resume_broken(why),
        }
    }

    /// The stream broke off mid-track: open it again where the audio handed to the
    /// sink ends, so it plays on without a gap. With no network to open it over, wait
    /// for it (see [`Engine::hold`]); breaking off at the same place again stops
    /// there, with play trying again from it.
    fn resume_broken(&mut self, why: OpenError) {
        let Some(stream) = self.stream.as_ref() else { return };
        let at = stream.written();
        if self.broken_at == Some(at) {
            self.track_error(why);
            self.halt(at);
            return;
        }
        log_warn!("stream broke off at {at:.1} s ({why}); opening it again");
        self.broken_at = Some(at);
        match stream.reopen(at) {
            Ok(reopened) => self.stream = Some(reopened),
            Err(e @ (OpenError::Transient(_) | OpenError::Blocked(_))) => self.hold(&e, at),
            // The stream's URL may have expired; resolve it again, still minding
            // where it broke off (the fresh stream may break there too).
            Err(OpenError::Unavailable(_)) => {
                self.start_track(at);
                if self.stream.is_some() {
                    self.broken_at = Some(at);
                }
            }
        }
    }

    /// Hand the decoded samples to the sink, or wait a moment for room.
    fn feed(&mut self) {
        let (Some(sink), Some(stream)) = (self.sink.as_mut(), self.stream.as_mut()) else { return };
        let part = self.pending.len().min(WRITE_CHUNK);
        if sink.write(&self.pending[..part]) == 0 {
            self.wait(ROOM_WAIT);
            return;
        }
        self.pending.drain(..part);
        if self.pending.is_empty() {
            stream.set_written(self.pending_end);
        }
    }

    /// The current track is decoded and handed to the sink: switch to the preloaded
    /// next track, wait for the one being preloaded, or else let the sink drain and
    /// open the next one here (also how open errors are reported).
    fn end_of_stream(&mut self) {
        if !self.stops_here() {
            if self.hand_over(false) {
                self.publish(true);
                return;
            }
            if self.preload.as_ref().is_some_and(Preload::is_pending) {
                self.wait(PRELOAD_WAIT);
                return;
            }
        }
        if self.sink.as_ref().is_none_or(|s| s.pending_frames() == 0) {
            self.continue_after_end();
            self.publish(true);
        } else {
            self.wait(DRAIN_WAIT);
        }
    }

    /// Sleep up to `d` but wake immediately for commands.
    fn wait(&mut self, d: Duration) {
        match self.rx.recv_timeout(d) {
            Ok(cmd) => self.handle(cmd),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => self.alive = false,
        }
    }

    /// A packet just decoded into `pending`, on its way to the sink: played at the
    /// podcast speed, the previous track mixed in during a crossfade, equalized.
    fn process(&mut self) {
        if let Some(s) = self.stretcher.as_mut() {
            s.process(&mut self.pending);
        }
        self.level_pending();
        self.mix_outgoing();
        self.eq.process(&mut self.pending);
        // All of it held back by the stretcher: it's decoded, all the same.
        if self.pending.is_empty()
            && let Some(stream) = self.stream.as_mut()
        {
            stream.set_written(self.pending_end);
        }
    }

    /// How much `track` is turned up or down: by its `gain` with loudness evened
    /// out, else (or with no `gain`) not at all.
    fn level_of(&self, track: Option<&Track>) -> f32 {
        match track {
            Some(t) if self.even_loudness => dsp::level_factor(t.gain.unwrap_or(if !t.is_song() { 0.0 } else { UNKNOWN_GAIN })),
            _ => 1.0,
        }
    }

    /// Turn what's decoded of the current track up or down (see [`Engine::level_of`]).
    fn level_pending(&mut self) {
        let level = self.level_of(self.queue.current());
        dsp::level(&mut self.pending, level);
    }

    /// Mix the track crossfading out into `pending`, and let it go once the fade
    /// is over (or it ends).
    fn mix_outgoing(&mut self) {
        let Some(out) = self.outgoing.as_mut() else { return };
        let need = self.pending.len();
        while out.buf.len() < need && !out.broken && !out.stream.finished() {
            match out.stream.decode_next(&mut out.buf) {
                Decoded::Audio { ends_at } => out.stream.set_written(ends_at),
                Decoded::Broken(why) => {
                    log_warn!("the track fading out broke off: {why}");
                    out.broken = true;
                }
                Decoded::Nothing | Decoded::End => {}
            }
        }
        let take = need.min(out.buf.len());
        dsp::crossfade(&mut self.pending, &out.buf[..take], out.level, out.done, out.total);
        out.buf.drain(..take);
        out.done += need / 2;
        let ended = out.buf.is_empty() && (out.broken || out.stream.finished());
        if out.done >= out.total || ended {
            self.outgoing = None;
        }
    }

    /// Where to open `track` when asked for `at`: an episode opened from its start
    /// begins where it was left, unless it's the one playing (`again`), started over.
    fn start_of(&self, track: &Track, at: f64, again: Option<&TrackId>) -> f64 {
        if at > 0.0 || !track.is_episode() || again == Some(&track.id) {
            return at;
        }
        self.episode_starts.get(&track.id).copied().unwrap_or(0.0)
    }

    /// Play episodes at `speed` from now on. An episode playing goes on from what's
    /// heard now: the output's queue, made at the old speed, is let go so the
    /// position stays right.
    fn set_speed(&mut self, speed: f64) {
        if speed == self.podcast_speed {
            return;
        }
        // Where it is, worked out at the speed what's queued was made at.
        let at = self.position();
        self.podcast_speed = speed;
        self.fit_stretcher();
        if self.stream.is_some() && self.handoff.is_none() && self.queue.current().is_some_and(Track::is_episode) {
            self.reposition(at);
        }
    }

    /// How fast `track` plays.
    fn speed_of(&self, track: &Track) -> f64 {
        if track.is_episode() { self.podcast_speed } else { 1.0 }
    }

    /// Have a stretcher while the current track plays at other than 1, at its speed.
    fn fit_stretcher(&mut self) {
        let speed = self.queue.current().map_or(1.0, |t| self.speed_of(t));
        match self.stretcher.as_mut() {
            _ if (speed - 1.0).abs() < 1e-3 => self.stretcher = None,
            Some(s) => s.set_speed(speed),
            None => self.stretcher = Some(Stretcher::new(speed)),
        }
    }

    /// Forget the processing's memory of what played: what comes next cuts in.
    fn reset_dsp(&mut self) {
        self.outgoing = None;
        self.eq.reset();
        if let Some(s) = self.stretcher.as_mut() {
            s.reset();
        }
    }

    // ------------------------------------------------------------ status

    /// Playback position in the current stream of what is audible now.
    fn position(&self) -> f64 {
        self.heard_position().max(0.0)
    }

    /// The current stream's time at what is audible now (sink buffering and latency
    /// removed); before its start while the sink still plays what came before.
    fn heard_position(&self) -> f64 {
        let Some(s) = &self.stream else { return 0.0 };
        let delay = self.sink.as_ref().map_or(0, |k| k.pending_frames() + k.latency_frames());
        // What the stretcher holds is track time; what the sink holds plays at speed.
        let (held, speed) = self.stretcher.as_ref().map_or((0, 1.0), |s| (s.held(), s.speed()));
        s.written() - (held as f64 + delay as f64 * speed) / RATE as f64
    }

    /// The position the status shows: in the previous track while it plays out.
    fn shown_position(&self) -> f64 {
        if let Some(r) = &self.reconnect {
            return r.position;
        }
        match &self.handoff {
            Some(h) => (h.ended_at + self.heard_position() - h.starts_at).max(0.0),
            None => self.position(),
        }
    }

    fn publish(&mut self, repaint: bool) {
        self.last_publish = Instant::now();
        let position = self.restored_at.unwrap_or_else(|| self.shown_position());
        let restored = self.restored_at.is_some();
        let mut st = lock(&self.status);
        st.position = position;
        st.track = match &self.handoff {
            Some(h) => Some(h.track.clone()),
            None => self.queue.current().cloned().filter(|_| self.stream.is_some() || self.playing || restored),
        };
        st.state = match (&self.stream, self.playing) {
            (None, true) => State::Loading,
            (None, false) if restored => State::Paused,
            (None, false) => State::Stopped,
            (Some(_), true) => State::Playing,
            (Some(_), false) => State::Paused,
        };
        st.output = self.output.name().to_string();
        st.volume = self.volume;
        st.shuffle = self.queue.shuffled();
        st.repeat = self.repeat;
        st.sleep = self.sleep.get();
        st.speed = self.stretcher.as_ref().map_or(1.0, |s| s.speed() as f32);
        st.index = self.handoff.as_ref().map_or(self.queue.index(), |h| h.index);
        if let Some(snapshot) = self.queue.take_snapshot() {
            st.queue = Arc::new(snapshot);
            st.queue_version += 1;
        }
        st.flow = self.queue.flow.clone();
        let live = self.stream.as_ref().and_then(|s| s.live()).and_then(|live| live.title());
        // A station's new song shows at once, as the track playing.
        let repaint = repaint || live != st.live;
        if let (Some(title), Some(station)) = (&live, st.track.as_mut().filter(|t| t.is_radio())) {
            *station = on_air(station, title);
        }
        st.live = live;
        drop(st);
        if self.playing != self.awake.is_some() {
            log_debug!("{} keeping the system awake", if self.playing { "start" } else { "stop" });
            self.awake = self.playing.then(Awake::begin);
        }
        if repaint {
            self.ctx.request_repaint();
        }
    }

    /// `e`, about the current track.
    fn track_error(&mut self, e: impl std::fmt::Display) {
        let track = self.queue.current().map_or_else(String::new, |t| format!("{} – {}: ", t.artist, t.title));
        self.error(format!("{track}{e}"));
    }

    fn error(&mut self, e: String) {
        log_error!("{e}");
        lock(&self.status).error = Some(e);
        self.ctx.request_repaint();
    }
}

/// The status shared with the UI, also after a thread panicked holding it (each
/// change to it is whole).
fn lock(status: &Mutex<Status>) -> std::sync::MutexGuard<'_, Status> {
    status.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// What a station says is on, as heard here.
struct OnAir {
    station_id: TrackId,
    station: String,
    title: String,
    started_unix: u64,
    /// Played (not paused) since it began.
    heard: Duration,
    /// Handed over already (playback stopped while it was on, and it's still on
    /// now): not again.
    handed: bool,
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A station as shown while it plays `live` ("Artist - Title"): the song's title
/// and artist, the station's name as the album (the artist, when the station
/// gives no artist).
fn on_air(station: &Track, live: &str) -> Track {
    let (artist, title) = crate::radio::split_title(live);
    let (artist, album) = match artist {
        Some(artist) => (artist.to_string(), station.title.clone()),
        None => (station.title.clone(), String::new()),
    };
    Track { title: title.to_string(), artist, album, ..station.clone() }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Format, Listen, Origin, TrackId};
    use crate::player::library::Library;
    use crate::player::{SLEEP_FADE, Sleep};
    use std::sync::mpsc::{Sender, channel};

    /// The number a test track was made with.
    fn n(id: &TrackId) -> u64 {
        id.as_str().parse().expect("a test track")
    }

    fn track(id: u64, secs: u32) -> Track {
        Track {
            title: format!("t{id}"),
            artist: String::new(),
            album: String::new(),
            album_id: String::new(),
            duration: secs,
            ..Track::test(id)
        }
    }

    /// Tracks yield one "packet" per second; ids in `unplayable` fail to open, and
    /// every track fails while `offline` is set.
    #[derive(Default)]
    struct FakeLibrary {
        unplayable: Vec<u64>,
        offline: std::sync::atomic::AtomicBool,
        next_flow_id: Mutex<u64>,
        /// Every track opened (in the order asked), on the player thread or a preload.
        opened: Mutex<Vec<u64>>,
        /// A track whose stream breaks off at a second: once, or every time.
        breaks: Option<(u64, f64, Breaks)>,
        started: Mutex<Vec<u64>>,
        listens: Mutex<Vec<Listen>>,
        /// What the station opened last says is on.
        live: Mutex<Option<Arc<crate::radio::Live>>>,
    }

    impl Library for FakeLibrary {
        fn open(&self, track: &Track, _: Quality, at: f64) -> Result<Box<dyn Playback>, OpenError> {
            self.opened.lock().unwrap().push(n(&track.id));
            if self.offline.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(OpenError::Transient("offline".into()));
            }
            if self.unplayable.contains(&n(&track.id)) {
                return Err(OpenError::Unavailable("not available".into()));
            }
            let breaks = self.breaks.filter(|(id, ..)| *id == n(&track.id)).map(|(_, at, how)| (at, how));
            // A station plays on and on, saying what's on.
            let (secs, live) = if track.is_radio() {
                let live = crate::radio::Live::new();
                *self.live.lock().unwrap() = Some(live.clone());
                (f64::INFINITY, Some(live))
            } else {
                (track.duration as f64, None)
            };
            Ok(Box::new(FakePlayback { id: track.id.clone(), secs, written: at, done: false, breaks, live }))
        }

        fn flow(&self, _: Option<&str>) -> Result<Vec<Track>, crate::model::Error> {
            if self.offline.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(crate::deezer::SERVICE.network("offline"));
            }
            let mut next = self.next_flow_id.lock().unwrap();
            let batch = (0..3).map(|i| track(100 + *next + i, 2)).collect();
            *next += 3;
            Ok(batch)
        }

        fn report_listen_start(&self, song_id: TrackId) {
            self.started.lock().unwrap().push(n(&song_id));
        }

        fn report_listen(&self, listen: Listen) {
            self.listens.lock().unwrap().push(listen);
        }
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Breaks {
        Once,
        Always,
        /// Every time, and opening it again where it broke off fails as an
        /// expired address does, so the track is opened afresh.
        Expired,
        /// Opening it again finds no network.
        Offline,
    }

    struct FakePlayback {
        id: TrackId,
        secs: f64,
        written: f64,
        done: bool,
        /// Where the bytes stop coming, and whether opened again they do again.
        breaks: Option<(f64, Breaks)>,
        live: Option<Arc<crate::radio::Live>>,
    }

    impl Playback for FakePlayback {
        fn song_id(&self) -> TrackId {
            self.id.clone()
        }
        fn format(&self) -> Format {
            Format::Mp3(320)
        }
        fn written(&self) -> f64 {
            self.written
        }
        fn set_written(&mut self, t: f64) {
            self.written = t;
        }
        fn finished(&self) -> bool {
            self.done
        }
        fn decode_next(&mut self, out: &mut Vec<i16>) -> Decoded {
            if self.breaks.is_some_and(|(at, _)| self.written >= at) {
                return Decoded::Broken(OpenError::Transient("connection reset".into()));
            }
            if self.written >= self.secs {
                self.done = true;
                return Decoded::End;
            }
            out.extend([0, 0]);
            Decoded::Audio { ends_at: self.written + 1.0 }
        }
        fn needs_reopen_for(&self, _: f64) -> bool {
            true
        }
        fn skip_to(&mut self, t: f64) {
            self.written = t;
        }
        fn reopen(&self, at: f64) -> Result<Box<dyn Playback>, OpenError> {
            if self.breaks.is_some_and(|(_, how)| how == Breaks::Expired) {
                return Err(OpenError::Unavailable("link expired".into()));
            }
            if self.breaks.is_some_and(|(_, how)| how == Breaks::Offline) {
                return Err(OpenError::Transient("offline".into()));
            }
            let breaks = self.breaks.filter(|(_, how)| *how == Breaks::Always);
            Ok(Box::new(FakePlayback { id: self.id.clone(), secs: self.secs, written: at, done: false, breaks, live: self.live.clone() }))
        }
        fn live(&self) -> Option<Arc<crate::radio::Live>> {
            self.live.clone()
        }
    }

    /// Accepts everything immediately; no buffering, no latency.
    struct FakeSink;

    impl Sink for FakeSink {
        fn write(&mut self, samples: &[i16]) -> usize {
            samples.len()
        }
        fn pending_frames(&self) -> usize {
            0
        }
        fn latency_frames(&self) -> usize {
            0
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
        fn flush(&mut self) {}
        fn set_volume(&mut self, _: f32) {}
    }

    /// An engine on these outputs, playing from Deezer, whose preloads run inline,
    /// as soon as started.
    fn with_outputs(rx: Receiver<Cmd>, status: Arc<Mutex<Status>>, volume: f32, make_sink: SinkFactory) -> Engine {
        let mut e = Engine::with_outputs(rx, status, egui::Context::default(), volume, make_sink);
        e.spawn = Box::new(|job| job());
        e.source = Some(crate::deezer::ID.key.into());
        e
    }

    fn engine(library: FakeLibrary) -> (Engine, Arc<FakeLibrary>, Sender<Cmd>) {
        let (tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let mut e = with_outputs(rx, status, 0.5, Box::new(|_, _| Ok(Box::new(FakeSink) as _)));
        let library = Arc::new(library);
        e.library = Some(library.clone());
        (e, library, tx)
    }

    /// Run the engine until it stops playing (bounded).
    fn play_out(e: &mut Engine) {
        for _ in 0..10_000 {
            if !e.playing || e.stream.is_none() {
                return;
            }
            e.step();
        }
        panic!("engine never stopped");
    }

    fn now_playing(e: &Engine) -> Option<u64> {
        e.stream.as_ref().map(|s| n(&s.song_id()))
    }

    /// A radio station (id `id`): no length, played live.
    fn station(id: u64) -> Track {
        let station = crate::model::Station { uuid: id.to_string(), url: "http://s.example/live".into(), ..Default::default() };
        Track { title: "Jazz FM".into(), origin: crate::model::Origin::Radio(Box::new(station)), ..track(id, 0) }
    }

    #[test]
    fn a_station_plays_on_shows_its_song_and_is_not_reported() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![station(7)], 0));
        for _ in 0..20 {
            e.step();
        }
        // Nowhere to seek to: the stream isn't opened again.
        e.handle(Cmd::Seek(100.0));
        assert_eq!(*library.opened.lock().unwrap(), [7]);
        let live = library.live.lock().unwrap().clone().unwrap();
        live.say("Daft Punk - One More Time");
        e.publish(false);
        let shown = lock(&e.status).track.clone().unwrap();
        assert_eq!((shown.title.as_str(), shown.artist.as_str(), shown.album.as_str()), ("One More Time", "Daft Punk", "Jazz FM"));
        assert_eq!(lock(&e.status).live.as_deref(), Some("Daft Punk - One More Time"));
        live.say("Station ID");
        e.publish(false);
        let shown = lock(&e.status).track.clone().unwrap();
        assert_eq!((shown.title.as_str(), shown.artist.as_str(), shown.album.as_str()), ("Station ID", "Jazz FM", ""));
        e.finish_listen();
        assert!(library.started.lock().unwrap().is_empty() && library.listens.lock().unwrap().is_empty(), "not a song of the source");
        assert!(lock(&e.status).played.is_empty(), "nor in the play history");
    }

    #[test]
    fn each_song_a_station_plays_is_handed_over_when_it_ends() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![station(7)], 0));
        e.step();
        let live = library.live.lock().unwrap().clone().unwrap();
        live.say("A - One");
        e.station_tick();
        // Played again after a pause: the same song goes on.
        e.handle(Cmd::Toggle);
        e.handle(Cmd::Toggle);
        e.station_tick();
        assert!(lock(&e.status).live_songs.is_empty());
        library.live.lock().unwrap().clone().unwrap().say("B - Two");
        e.station_tick();
        e.stop();
        let songs: Vec<(String, String)> = lock(&e.status).live_songs.iter().map(|s| (s.station.clone(), s.title.clone())).collect();
        assert_eq!(songs, [("Jazz FM".to_string(), "A - One".to_string()), ("Jazz FM".into(), "B - Two".into())]);
    }

    #[test]
    fn a_song_still_on_after_a_stop_is_not_handed_over_twice() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![station(7)], 0));
        e.step();
        library.live.lock().unwrap().clone().unwrap().say("A - One");
        e.station_tick();
        e.stop();
        e.handle(Cmd::Toggle);
        library.live.lock().unwrap().clone().unwrap().say("A - One");
        e.station_tick();
        library.live.lock().unwrap().clone().unwrap().say("B - Two");
        e.station_tick();
        e.stop();
        let titles: Vec<String> = lock(&e.status).live_songs.iter().map(|s| s.title.clone()).collect();
        assert_eq!(titles, ["A - One", "B - Two"]);
    }

    #[test]
    fn a_paused_station_picks_up_live() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![station(7)], 0));
        e.step();
        e.handle(Cmd::Toggle);
        e.handle(Cmd::Toggle);
        assert!(e.playing);
        assert_eq!(*library.opened.lock().unwrap(), [7, 7], "connected again on play");
    }

    #[test]
    fn sleep_at_the_end_of_the_track_is_the_end_of_the_stations_song() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![station(7)], 0));
        e.step();
        e.handle(Cmd::Sleep(Some(Sleep::EndOfTrack)));
        let live = library.live.lock().unwrap().clone().unwrap();
        live.say("A - One");
        e.station_tick();
        assert!(e.playing, "the song plays on");
        live.say("B - Two");
        e.station_tick();
        assert!(!e.playing, "stopped when it ended");
    }

    fn speaker() -> Output {
        Output::AirPlay(crate::output::airplay::Device {
            id: "office".into(),
            name: "Office".into(),
            addrs: Vec::new(),
            supported: true,
            password: false,
            auth_setup: false,
            ap2: true,
            ptp: true,
            model: String::new(),
        })
    }

    /// A sink that stops working when `broken` is set; counts how many were made.
    struct FlakySink(Arc<std::sync::atomic::AtomicBool>);

    impl Sink for FlakySink {
        fn write(&mut self, samples: &[i16]) -> usize {
            samples.len()
        }
        fn pending_frames(&self) -> usize {
            0
        }
        fn latency_frames(&self) -> usize {
            0
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
        fn flush(&mut self) {}
        fn set_volume(&mut self, _: f32) {}
        fn healthy(&self) -> bool {
            !self.0.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    #[test]
    fn quitting_lets_go_of_the_output() {
        let (mut e, _, _) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        assert!(e.sink.is_some());
        let (done, finished) = channel();
        e.handle(Cmd::Quit(done));
        assert!(e.sink.is_none() && !e.alive);
        assert!(finished.try_recv().is_ok(), "the UI is told it's done");
    }

    #[test]
    fn lost_output_reconnects_and_keeps_playing() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let broken = Arc::new(AtomicBool::new(false));
        let made = Arc::new(AtomicUsize::new(0));
        let (flag, count) = (broken.clone(), made.clone());
        let (_tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let factory: SinkFactory = Box::new(move |_, _| {
            count.fetch_add(1, Ordering::Relaxed);
            flag.store(false, Ordering::Relaxed); // a fresh connection works
            Ok(Box::new(FlakySink(flag.clone())) as _)
        });
        let mut e = with_outputs(rx, status, 0.5, factory);
        e.library = Some(Arc::new(FakeLibrary::default()));
        e.handle(Cmd::Play(vec![track(1, 60), track(2, 60)], 0));
        for _ in 0..6 {
            e.step();
        }
        assert_eq!(made.load(Ordering::Relaxed), 1);
        broken.store(true, Ordering::Relaxed);
        e.recover_output();
        assert_eq!(made.load(Ordering::Relaxed), 2, "set up again");
        assert_eq!(now_playing(&e), Some(1), "same track");
        assert!(e.playing);
        // Rate limited: a second failure right away waits.
        broken.store(true, Ordering::Relaxed);
        e.recover_output();
        assert_eq!(made.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn an_unreachable_output_is_tried_again_before_falling_back() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let broken = Arc::new(AtomicBool::new(false));
        let unreachable = Arc::new(AtomicBool::new(false));
        let tries = Arc::new(AtomicUsize::new(0));
        let (flag, down, count) = (broken.clone(), unreachable.clone(), tries.clone());
        let (_tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let factory: SinkFactory = Box::new(move |output, _| {
            if *output != Output::Local {
                count.fetch_add(1, Ordering::Relaxed);
                if down.load(Ordering::Relaxed) {
                    return Err("No route to host".into());
                }
            }
            flag.store(false, Ordering::Relaxed);
            Ok(Box::new(FlakySink(flag.clone())) as _)
        });
        let mut e = with_outputs(rx, status, 0.5, factory);
        e.library = Some(Arc::new(FakeLibrary::default()));
        let speaker = speaker();
        e.handle(Cmd::Output(speaker.clone()));
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        assert_eq!(tries.load(Ordering::Relaxed), 1);

        // The network drops: the first try fails, but it stays on the speaker.
        unreachable.store(true, Ordering::Relaxed);
        broken.store(true, Ordering::Relaxed);
        e.recover_output();
        assert_eq!(tries.load(Ordering::Relaxed), 2);
        assert_eq!(e.output, speaker, "not given up yet");
        assert!(e.reconnect.is_some() && e.playing);

        // A seek while waiting is where it carries on; it doesn't try the speaker.
        e.handle(Cmd::Seek(20.0));
        assert_eq!(tries.load(Ordering::Relaxed), 2, "rate limited");
        assert_eq!(lock(&e.status).position, 20.0);

        // The first tries again come quickly, then every few seconds.
        assert_eq!(e.recover_gap(), FIRST_RETRIES[0]);
        e.last_recover = Some(Instant::now() - FIRST_RETRIES[0]);
        e.recover_output();
        assert_eq!(tries.load(Ordering::Relaxed), 3);
        assert_eq!(e.recover_gap(), FIRST_RETRIES[1]);
        for _ in 1..FIRST_RETRIES.len() {
            e.last_recover = Some(Instant::now() - RECOVER_EVERY);
            e.recover_output();
        }
        assert_eq!(e.recover_gap(), RECOVER_EVERY);

        // It comes back: the next try reconnects and plays on.
        unreachable.store(false, Ordering::Relaxed);
        e.last_recover = Some(Instant::now() - RECOVER_EVERY);
        e.recover_output();
        assert_eq!(tries.load(Ordering::Relaxed), 6);
        assert!((e.position() - 20.0).abs() < 1.0, "from the seek: {}", e.position());
        assert_eq!(e.output, speaker);
        assert!(e.reconnect.is_none() && e.sink.is_some() && e.playing);
        assert_eq!(now_playing(&e), Some(1));

        // Lost for good: past the time allowed, this computer plays instead.
        unreachable.store(true, Ordering::Relaxed);
        broken.store(true, Ordering::Relaxed);
        e.last_recover = None;
        e.recover_output();
        e.reconnect.as_mut().unwrap().since = Instant::now() - RECONNECT_FOR;
        e.last_recover = Some(Instant::now() - RECOVER_EVERY);
        e.recover_output();
        assert_eq!(e.output, Output::Local);
        assert!(e.reconnect.is_none() && e.sink.is_some());
        assert!(lock(&e.status).error.as_deref().is_some_and(|m| m.contains("No route to host")));
    }

    #[test]
    fn reconnecting_is_not_a_skip() {
        use std::sync::atomic::AtomicBool;
        let broken = Arc::new(AtomicBool::new(false));
        let flag = broken.clone();
        let (_tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let factory: SinkFactory = Box::new(move |_, _| {
            flag.store(false, std::sync::atomic::Ordering::Relaxed);
            Ok(Box::new(FlakySink(flag.clone())) as _)
        });
        let mut e = with_outputs(rx, status, 0.5, factory);
        let library = Arc::new(FakeLibrary::default());
        e.library = Some(library.clone());
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        broken.store(true, std::sync::atomic::Ordering::Relaxed);
        e.recover_output();
        e.listens.heard(Duration::from_secs(60));
        play_out(&mut e);
        let listens = library.listens.lock().unwrap();
        assert_eq!(listens.len(), 1);
        assert!(!listens[0].skipped, "heard to the end");
    }

    #[test]
    fn sleep_timer_at_end_of_track_waits_at_the_next() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 5)], 0));
        e.handle(Cmd::Sleep(Some(Sleep::EndOfTrack)));
        play_out(&mut e);
        {
            let st = e.status.lock().unwrap();
            assert_eq!((st.state, st.track.as_ref().map(|t| n(&t.id)), st.position), (State::Paused, Some(2), 0.0));
            assert_eq!(st.sleep, None, "used up");
        }
        e.handle(Cmd::Toggle);
        assert_eq!(now_playing(&e), Some(2));
        assert!(e.playing);
    }

    #[test]
    fn a_guests_pick_plays_with_nothing_queued_else_waits_its_turn() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        let ana = Arc::new(crate::model::Guest { id: "g".into(), name: "Ana".into() });
        let guest = |id| Track { guest: Some(ana.clone()), ..track(id, 5) };
        e.handle(Cmd::GuestPick(Box::new(guest(1))));
        assert_eq!(now_playing(&e), Some(1), "nothing was queued: it plays");
        e.handle(Cmd::Enqueue(vec![track(2, 5)]));
        e.handle(Cmd::GuestPick(Box::new(guest(3))));
        e.handle(Cmd::GuestPick(Box::new(guest(4))));
        let order: Vec<u64> = (0..4).filter_map(|i| e.queue.get(i)).map(|t| n(&t.id)).collect();
        assert_eq!(order, [1, 3, 4, 2]);
        play_out(&mut e);
        assert_eq!(now_playing(&e), None, "the queue played out");
        e.handle(Cmd::GuestPick(Box::new(guest(5))));
        assert_eq!(now_playing(&e), Some(5), "the music had stopped: it plays");
    }

    fn on_album(id: u64, album: &str) -> Track {
        Track { album_id: album.into(), ..track(id, 5) }
    }

    #[test]
    fn sleep_timer_at_end_of_album_plays_the_album_out_then_waits_at_the_next() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![on_album(1, "a"), on_album(2, "a"), on_album(3, "b")], 0));
        e.handle(Cmd::Sleep(Some(Sleep::EndOfAlbum)));
        play_out(&mut e);
        let st = e.status.lock().unwrap();
        assert_eq!((st.state, st.track.as_ref().map(|t| n(&t.id))), (State::Paused, Some(3)), "both tracks of a, then waits at b");
        assert_eq!(st.sleep, None, "used up");
    }

    #[test]
    fn sleep_timer_at_end_of_album_stops_when_repeat_starts_over() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![on_album(1, "a"), on_album(2, "a")], 0));
        e.handle(Cmd::Repeat(Repeat::All));
        e.handle(Cmd::Sleep(Some(Sleep::EndOfAlbum)));
        play_out(&mut e);
        let st = e.status.lock().unwrap();
        assert_eq!((st.state, st.track.as_ref().map(|t| n(&t.id))), (State::Paused, Some(1)));
        assert_eq!(st.sleep, None);
    }

    #[test]
    fn sleep_timer_at_end_of_queue_stops_even_with_repeat_on() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![on_album(1, "a"), on_album(2, "b"), on_album(3, "c")], 0));
        e.handle(Cmd::Repeat(Repeat::All));
        e.handle(Cmd::Sleep(Some(Sleep::EndOfQueue)));
        play_out(&mut e);
        let st = e.status.lock().unwrap();
        assert_eq!((st.state, st.track.as_ref().map(|t| n(&t.id))), (State::Paused, Some(1)), "all three played, back at the first");
        assert_eq!(st.sleep, None);
    }

    /// Remembers every volume it was given.
    struct VolumeSink(Arc<Mutex<Vec<f32>>>);

    impl Sink for VolumeSink {
        fn write(&mut self, samples: &[i16]) -> usize {
            samples.len()
        }
        fn pending_frames(&self) -> usize {
            0
        }
        fn latency_frames(&self) -> usize {
            0
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
        fn flush(&mut self) {}
        fn set_volume(&mut self, v: f32) {
            self.0.lock().unwrap().push(v);
        }
    }

    /// Counts flushes; may drop its buffer on pause like an AirPlay receiver.
    struct PausingSink {
        drops_buffer: bool,
        flushes: Arc<Mutex<usize>>,
    }

    impl Sink for PausingSink {
        fn write(&mut self, samples: &[i16]) -> usize {
            samples.len()
        }
        fn pending_frames(&self) -> usize {
            0
        }
        fn latency_frames(&self) -> usize {
            0
        }
        fn drops_buffer_on_pause(&self) -> bool {
            self.drops_buffer
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
        fn flush(&mut self) {
            *self.flushes.lock().unwrap() += 1;
        }
        fn set_volume(&mut self, _: f32) {}
    }

    #[test]
    fn pause_seeks_back_only_on_sinks_that_drop_their_buffer() {
        for drops_buffer in [false, true] {
            let flushes = Arc::new(Mutex::new(0));
            let counted = flushes.clone();
            let (_tx, rx) = channel();
            let status = Arc::new(Mutex::new(Status::default()));
            let factory: SinkFactory = Box::new(move |_, _| Ok(Box::new(PausingSink { drops_buffer, flushes: counted.clone() }) as _));
            let mut e = with_outputs(rx, status, 0.5, factory);
            e.library = Some(Arc::new(FakeLibrary::default()));
            e.handle(Cmd::Play(vec![track(1, 60)], 0));
            for _ in 0..10 {
                e.step();
            }
            let (at, before) = (e.position(), *flushes.lock().unwrap());
            e.handle(Cmd::Pause);
            assert_eq!(*flushes.lock().unwrap() - before, drops_buffer as usize, "drops_buffer={drops_buffer}");
            assert_eq!(e.position(), at, "paused where it was");
            e.handle(Cmd::Resume);
            assert!(e.playing);
        }
    }

    #[test]
    fn timed_sleep_fades_out_then_restores_the_volume() {
        let volumes = Arc::new(Mutex::new(Vec::new()));
        let seen = volumes.clone();
        let (_tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let factory: SinkFactory = Box::new(move |_, _| Ok(Box::new(VolumeSink(seen.clone())) as _));
        let mut e = with_outputs(rx, status, 0.8, factory);
        e.library = Some(Arc::new(FakeLibrary::default()));
        e.handle(Cmd::Play(vec![track(1, 600)], 0));
        let last = || *volumes.lock().unwrap().last().unwrap();

        // Long before the deadline nothing changes.
        e.sleep.set(Some(Sleep::At(Instant::now() + Duration::from_secs(120))));
        let before = volumes.lock().unwrap().len();
        assert!(!e.sleep_due());
        assert_eq!(volumes.lock().unwrap().len(), before);

        // Halfway through the fade: about half the volume.
        e.sleep.reset_deadline(Sleep::At(Instant::now() + SLEEP_FADE / 2));
        e.sleep_due();
        assert!((last() - 0.4).abs() < 0.05, "half volume, got {}", last());
        // Repeated checks within the same step send nothing new.
        let sent = volumes.lock().unwrap().len();
        e.sleep_due();
        assert_eq!(volumes.lock().unwrap().len(), sent);

        // Just before the deadline: nearly silent.
        e.sleep.reset_deadline(Sleep::At(Instant::now() + Duration::from_millis(400)));
        e.sleep_due();
        assert!(last() < 0.05, "nearly silent, got {}", last());

        // At the deadline: paused, and the volume is back for the next play.
        e.sleep.reset_deadline(Sleep::At(Instant::now()));
        assert!(e.sleep_due());
        assert!(!e.playing);
        assert_eq!(last(), 0.8);
        assert_eq!(e.volume, 0.8);
    }

    #[test]
    fn turning_the_timer_off_mid_fade_restores_the_volume() {
        let volumes = Arc::new(Mutex::new(Vec::new()));
        let seen = volumes.clone();
        let (_tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let factory: SinkFactory = Box::new(move |_, _| Ok(Box::new(VolumeSink(seen.clone())) as _));
        let mut e = with_outputs(rx, status, 0.6, factory);
        e.library = Some(Arc::new(FakeLibrary::default()));
        e.handle(Cmd::Play(vec![track(1, 600)], 0));
        e.sleep.set(Some(Sleep::At(Instant::now() + Duration::from_secs(5))));
        e.sleep_due();
        assert!(*volumes.lock().unwrap().last().unwrap() < 0.2);
        e.handle(Cmd::Sleep(None));
        assert_eq!(*volumes.lock().unwrap().last().unwrap(), 0.6);
        assert!(e.playing);
    }

    #[test]
    fn sleep_timer_pauses_when_due() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        e.handle(Cmd::Sleep(Some(Sleep::At(Instant::now() + Duration::from_secs(60)))));
        assert!(!e.sleep_due() && e.playing, "not yet");
        e.sleep.set(Some(Sleep::At(Instant::now())));
        assert!(e.sleep_due());
        assert!(!e.playing && e.stream.is_some(), "paused, not stopped");
        assert_eq!(e.sleep.get(), None);
    }

    #[test]
    fn episodes_are_not_reported_as_listens() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        let episode = crate::model::Episode { url: "https://example.com/ep.mp3".into(), show_id: "1".into(), published: String::new() };
        e.handle(Cmd::Play(vec![Track { origin: Origin::Episode(episode), ..track(1, 5) }, track(2, 5)], 0));
        e.listens.heard(Duration::from_secs(5));
        e.handle(Cmd::Next);
        e.listens.heard(Duration::from_secs(5));
        play_out(&mut e);
        assert_eq!(*library.started.lock().unwrap(), vec![2]);
        assert_eq!(library.listens.lock().unwrap().iter().map(|l| n(&l.song_id)).collect::<Vec<_>>(), vec![2]);
    }

    #[test]
    fn switching_source_clears_the_queue() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.set_source(crate::deezer::ID.key.into(), library.clone());
        e.handle(Cmd::Play(vec![track(1, 60), track(2, 60)], 0));
        assert_eq!(now_playing(&e), Some(1));
        // Logging in again to the same source keeps playing.
        e.set_source(crate::deezer::ID.key.into(), library.clone());
        assert_eq!(now_playing(&e), Some(1));
        e.set_source(crate::subsonic::ID.key.into(), library);
        e.publish(true);
        assert_eq!(now_playing(&e), None);
        assert!(!e.playing && e.queue.is_empty());
        assert_eq!(e.status.lock().unwrap().state, State::Stopped);
    }

    #[test]
    fn restored_queue_waits_paused_then_resumes_at_its_position() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        let tracks = vec![track(1, 200), track(2, 200)];
        e.handle(Cmd::Restore { tracks, index: 1, position: 80.0, flow: Some(Flow { mood: Some("chill".into()) }) });
        {
            let st = e.status.lock().unwrap();
            assert_eq!((st.state, st.track.as_ref().map(|t| n(&t.id)), st.position), (State::Paused, Some(2), 80.0));
            assert_eq!(st.flow, Some(Flow { mood: Some("chill".into()) }));
        }
        assert_eq!(now_playing(&e), None, "nothing streams before play");
        e.handle(Cmd::Seek(95.0));
        assert_eq!(e.status.lock().unwrap().position, 95.0, "seeking while restored moves the start");
        e.handle(Cmd::Toggle);
        assert_eq!(now_playing(&e), Some(2));
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(95.0), "starts where it was");
    }

    #[test]
    fn restore_never_replaces_a_live_queue() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 200)], 0));
        e.handle(Cmd::Restore { tracks: vec![track(7, 200)], index: 0, position: 10.0, flow: None });
        assert_eq!(now_playing(&e), Some(1));
    }

    #[test]
    fn plays_through_the_queue_then_stops() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 2), track(2, 2)], 0));
        assert_eq!(now_playing(&e), Some(1));
        play_out(&mut e);
        assert_eq!(*library.started.lock().unwrap(), [1, 2]);
        assert_eq!(e.status.lock().unwrap().state, State::Stopped);
    }

    /// Step until `n` tracks have started (bounded).
    fn play_until_started(e: &mut Engine, library: &FakeLibrary, n: usize) {
        for _ in 0..10_000 {
            if library.started.lock().unwrap().len() >= n || !e.playing {
                return;
            }
            e.step();
        }
        panic!("never got to {n} tracks");
    }

    #[test]
    fn repeat_all_starts_over_and_repeat_one_stays() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Repeat(Repeat::All));
        e.handle(Cmd::Play(vec![track(1, 2), track(2, 2)], 0));
        play_until_started(&mut e, &library, 4);
        assert_eq!(*library.started.lock().unwrap(), [1, 2, 1, 2]);
        e.handle(Cmd::Repeat(Repeat::One));
        play_until_started(&mut e, &library, 6);
        assert_eq!(library.started.lock().unwrap()[4..], [2, 2]);
        e.handle(Cmd::Next);
        assert_eq!(now_playing(&e), Some(1), "next still moves on (and wraps)");
        e.handle(Cmd::Repeat(Repeat::Off));
        play_out(&mut e);
        assert_eq!(e.status.lock().unwrap().state, State::Stopped);
    }

    #[test]
    fn skips_unplayable_tracks() {
        let (mut e, _library, _tx) = engine(FakeLibrary { unplayable: vec![1], ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 2), track(2, 2)], 0));
        assert_eq!(now_playing(&e), Some(2));
        assert!(e.status.lock().unwrap().error.is_some());
    }

    #[test]
    fn gives_up_after_repeated_failures() {
        let (mut e, _library, _tx) = engine(FakeLibrary { unplayable: vec![1, 2, 3], ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 2), track(2, 2), track(3, 2), track(4, 2)], 0));
        assert_eq!(now_playing(&e), None);
        assert!(!e.playing);
    }

    #[test]
    fn network_errors_stop_at_the_track_instead_of_skipping() {
        let offline = FakeLibrary { offline: true.into(), ..Default::default() };
        let (mut e, library, _tx) = engine(offline);
        e.handle(Cmd::Play(vec![track(1, 2), track(2, 2)], 0));
        assert_eq!((now_playing(&e), e.queue.index()), (None, 0), "stayed on the first track");
        assert!(e.status.lock().unwrap().error.as_deref().is_some_and(|m| m.contains("offline")));
        assert_eq!(e.status.lock().unwrap().state, State::Loading, "waits for the network");
        e.handle(Cmd::Toggle);
        assert!(!e.playing);
        assert_eq!(e.status.lock().unwrap().state, State::Paused, "waits for play");
        library.offline.store(false, std::sync::atomic::Ordering::Relaxed);
        try_again(&mut e);
        assert_eq!(now_playing(&e), None, "paused: doesn't start by itself");

        // Back online: play tries the same track again.
        e.handle(Cmd::Toggle);
        assert_eq!(now_playing(&e), Some(1));
        assert!(e.status.lock().unwrap().error.is_none());
    }

    /// Have a track waiting for the network tried again now.
    fn try_again(e: &mut Engine) {
        if let Some(retry) = e.retry.as_mut() {
            retry.next = Instant::now();
        }
        e.retry_open(); // starts the try
        e.retry_open(); // sees how it went
    }

    #[test]
    fn a_network_drop_mid_track_plays_on_once_it_is_back() {
        use std::sync::atomic::Ordering;
        let (mut e, library, _tx) = engine(FakeLibrary { breaks: Some((1, 2.0, Breaks::Offline)), ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 60), track(2, 60)], 0));
        e.listens.heard(Duration::from_secs(2));
        library.offline.store(true, Ordering::Relaxed);
        play_out(&mut e);
        try_again(&mut e);
        e.publish(false);
        let shown = |e: &Engine| {
            let st = lock(&e.status);
            (st.state, st.position, st.error.is_some())
        };
        assert_eq!(shown(&e), (State::Loading, 2.0, true), "still waiting there");
        assert!(library.listens.lock().unwrap().is_empty(), "the listen isn't over");

        library.offline.store(false, Ordering::Relaxed);
        try_again(&mut e);
        assert_eq!(e.stream.as_ref().map(|s| (n(&s.song_id()), s.written())), Some((1, 2.0)));
        assert_eq!(shown(&e), (State::Playing, 2.0, false));
        e.listens.heard(Duration::from_secs(58));
        e.handle(Cmd::Next);
        let listens = library.listens.lock().unwrap();
        assert_eq!(listens.iter().map(|l| (n(&l.song_id), l.listened_secs, l.skipped)).collect::<Vec<_>>(), [(1, 60, false)], "one listen");
    }

    #[test]
    fn a_track_breaking_off_there_again_after_the_wait_stops() {
        let (mut e, _library, _tx) = engine(FakeLibrary { breaks: Some((1, 2.0, Breaks::Offline)), ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        play_out(&mut e);
        try_again(&mut e);
        assert_eq!(now_playing(&e), Some(1));
        play_out(&mut e);
        assert!(e.retry.is_none() && !e.playing, "not over and over");
        assert_eq!(e.restored_at, Some(2.0));
    }

    #[test]
    fn waiting_for_the_network_ends() {
        use std::sync::atomic::Ordering;
        let offline = || engine(FakeLibrary { offline: true.into(), ..Default::default() });
        // Too long.
        let (mut e, _library, _tx) = offline();
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 5)], 0));
        e.retry.as_mut().unwrap().since = Instant::now().checked_sub(RETRY_FOR).unwrap();
        try_again(&mut e);
        assert_eq!((e.status.lock().unwrap().state, e.restored_at), (State::Paused, Some(0.0)));
        assert!(e.retry.is_none());

        // Another track picked.
        let (mut e, library, _tx) = offline();
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 5)], 0));
        library.offline.store(false, Ordering::Relaxed);
        e.handle(Cmd::Next);
        assert_eq!(now_playing(&e), Some(2));
        assert!(e.retry.is_none());

        // Seeked: opens there.
        let (mut e, library, _tx) = offline();
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        e.handle(Cmd::Seek(20.0));
        library.offline.store(false, Ordering::Relaxed);
        try_again(&mut e);
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(20.0));

        // Flow asked for instead, which can't be fetched either: nothing left to play.
        let (mut e, _library, _tx) = offline();
        e.handle(Cmd::Play(vec![track(1, 5)], 0));
        e.handle(Cmd::PlayFlow(None));
        assert!(e.retry.is_none());
        assert_eq!(e.status.lock().unwrap().state, State::Stopped);

        // Logged out: nothing to wait for.
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.library = None;
        e.handle(Cmd::Play(vec![track(1, 5)], 0));
        assert!(e.retry.is_none() && !e.playing);
    }

    #[test]
    fn a_speaker_lost_with_the_network_is_waited_for_too() {
        use std::sync::atomic::Ordering;
        let (mut e, library, _tx) = engine(FakeLibrary { offline: true.into(), ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        e.output = speaker();
        e.sink = None;
        library.offline.store(false, Ordering::Relaxed);
        try_again(&mut e);
        assert!(e.reconnect.is_some() && e.output != Output::Local, "not on this computer meanwhile");
        e.recover_output();
        assert!(e.sink.is_some() && e.reconnect.is_none());
        assert_eq!(now_playing(&e), Some(1));
    }

    #[test]
    fn network_error_on_the_next_track_keeps_the_queue_there() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 2), track(2, 2), track(3, 2)], 0));
        library.offline.store(true, std::sync::atomic::Ordering::Relaxed);
        play_out(&mut e);
        assert_eq!((now_playing(&e), e.queue.index()), (None, 1), "stopped at the second track, not past it");
    }

    #[test]
    fn previous_restarts_late_in_a_track_else_goes_back() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 30), track(2, 30)], 1));
        for _ in 0..12 {
            e.step(); // decode + hand off ~6 s
        }
        e.handle(Cmd::Prev);
        assert_eq!((now_playing(&e), e.queue.index()), (Some(2), 1), "restarted the same track");
        e.handle(Cmd::Prev);
        assert_eq!(now_playing(&e), Some(1), "went back to the previous track");
    }

    #[test]
    fn flow_refills_the_queue() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::PlayFlow(Some("chill".into())));
        assert_eq!(now_playing(&e), Some(100));
        for _ in 0..200 {
            e.step();
        }
        assert!(e.playing, "Flow keeps going");
        assert!(e.queue.index() >= 3, "moved past the first batch");
        assert_eq!(e.status.lock().unwrap().flow, Some(Flow { mood: Some("chill".into()) }));
    }

    #[test]
    fn skipping_reports_a_skipped_listen() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 60), track(2, 60)], 0));
        e.listens.heard(Duration::from_secs(10));
        e.handle(Cmd::Next);
        let listens = library.listens.lock().unwrap();
        assert_eq!(listens.len(), 1);
        assert_eq!((n(&listens[0].song_id), listens[0].listened_secs, listens[0].skipped), (1, 10, true));
    }

    #[test]
    fn removing_the_current_track_plays_the_next() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 5), track(3, 5)], 1));
        e.handle(Cmd::Remove(1));
        assert_eq!(now_playing(&e), Some(3));
        e.handle(Cmd::Remove(1));
        assert_eq!(now_playing(&e), None);
        assert!(!e.playing);
    }

    #[test]
    fn listen_reports_can_be_turned_off() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::ReportListens(false));
        e.handle(Cmd::Play(vec![track(1, 2)], 0));
        e.listens.heard(Duration::from_secs(2));
        play_out(&mut e);
        assert!(library.started.lock().unwrap().is_empty());
        assert!(library.listens.lock().unwrap().is_empty());
        let played = std::mem::take(&mut e.status.lock().unwrap().played);
        assert_eq!(played.iter().map(|p| (n(&p.track.id), p.heard_secs)).collect::<Vec<_>>(), [(1, 2)], "still in the play history");
    }

    #[test]
    fn heard_tracks_go_to_the_play_history() {
        let (mut e, _library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 60), track(2, 60), track(3, 60), track(4, 60)], 0));
        e.listens.heard(Duration::from_secs(10));
        e.handle(Cmd::Next);
        e.handle(Cmd::Next);
        e.listens.heard(Duration::from_secs(40));
        e.handle(Cmd::Next);
        let played = std::mem::take(&mut e.status.lock().unwrap().played);
        let shape: Vec<_> = played.iter().map(|p| (n(&p.track.id), p.heard_secs, p.skipped, p.flow.is_some())).collect();
        assert_eq!(shape, [(1, 10, true, false), (3, 40, false, false)], "2 wasn't heard; 3 was heard past half");
    }

    #[test]
    fn a_stream_that_breaks_off_plays_on_from_there() {
        let (mut e, library, _tx) = engine(FakeLibrary { breaks: Some((1, 2.0, Breaks::Once)), ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 3)], 0));
        e.listens.heard(Duration::from_secs(5));
        play_out(&mut e);
        let played = std::mem::take(&mut e.status.lock().unwrap().played);
        assert_eq!(played.iter().map(|p| (n(&p.track.id), p.skipped)).collect::<Vec<_>>(), [(1, false)], "heard to the end");
        assert_eq!(*library.opened.lock().unwrap(), [1, 2], "then the next one, as usual");
        assert_eq!(e.status.lock().unwrap().error, None);
    }

    #[test]
    fn a_stream_breaking_off_after_a_fresh_open_still_stops_there() {
        let (mut e, library, _tx) = engine(FakeLibrary { breaks: Some((1, 2.0, Breaks::Expired)), ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 3)], 0));
        play_out(&mut e);
        assert_eq!(e.restored_at, Some(2.0), "waiting where it broke off");
        let opened = library.opened.lock().unwrap().iter().filter(|&&id| id == 1).count();
        assert_eq!(opened, 2, "opened afresh once, not over and over (track 2 is preloaded meanwhile)");
    }

    #[test]
    fn a_stream_that_keeps_breaking_off_stops_there() {
        let (mut e, _library, _tx) = engine(FakeLibrary { breaks: Some((1, 2.0, Breaks::Always)), ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 3)], 0));
        play_out(&mut e);
        assert_eq!(e.restored_at, Some(2.0), "waiting where it broke off, not on the next track");
        assert_eq!(e.queue.index(), 0);
        assert!(e.status.lock().unwrap().error.as_deref().is_some_and(|m| m.contains("connection reset")));
    }

    /// Takes writes of up to `WRITE_CHUNK` samples: a small buffer.
    struct SmallSink(Arc<Mutex<usize>>);

    impl Sink for SmallSink {
        fn write(&mut self, samples: &[i16]) -> usize {
            if samples.len() > WRITE_CHUNK {
                return 0;
            }
            *self.0.lock().unwrap() += samples.len();
            samples.len()
        }
        fn pending_frames(&self) -> usize {
            0
        }
        fn latency_frames(&self) -> usize {
            0
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
        fn flush(&mut self) {}
        fn set_volume(&mut self, _: f32) {}
    }

    #[test]
    fn a_packet_bigger_than_the_sink_goes_in_parts() {
        let taken = Arc::new(Mutex::new(0));
        let sink = taken.clone();
        let (_tx, rx) = channel();
        let factory: SinkFactory = Box::new(move |_, _| Ok(Box::new(SmallSink(sink.clone())) as _));
        let mut e = with_outputs(rx, Arc::new(Mutex::new(Status::default())), 0.5, factory);
        e.library = Some(Arc::new(FakeLibrary::default()));
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        *taken.lock().unwrap() = 0;
        e.pending = vec![0; 3 * WRITE_CHUNK + 2];
        e.pending_end = 1.0;
        for _ in 0..4 {
            e.feed();
        }
        assert_eq!(*taken.lock().unwrap(), 3 * WRITE_CHUNK + 2, "all of it, in four writes");
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(1.0), "and only then counted as written");
    }

    #[test]
    fn a_listen_cut_by_a_source_switch_is_credited_to_its_own_source() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        e.listens.heard(Duration::from_secs(20));
        e.set_source(crate::subsonic::ID.key.into(), library);
        let played = std::mem::take(&mut e.status.lock().unwrap().played);
        assert_eq!(played.iter().map(|p| p.source.as_str()).collect::<Vec<_>>(), [crate::deezer::ID.key]);
    }

    #[test]
    fn the_player_tells_family_members_apart() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        let member = |profile| Cmd::Client(Arc::new(crate::deezer::Deezer::offline_family("P", &[(1, "P"), (2, "K")], profile)));
        e.handle(member(None));
        e.library = Some(library.clone()); // the fake's tracks, not Deezer's
        e.handle(Cmd::Play(vec![track(1, 60)], 0));
        e.handle(member(Some(1)));
        assert_eq!(now_playing(&e), Some(1), "the owner picked is the same listener");
        e.library = Some(library);
        e.handle(member(Some(2)));
        assert!(e.queue.is_empty() && !e.playing, "another member: stopped");
    }

    #[test]
    fn another_family_member_stops_the_last_ones_track() {
        let (mut e, library, _tx) = engine(FakeLibrary::default());
        e.set_source("deezer".into(), library.clone());
        e.handle(Cmd::Play(vec![track(1, 60), track(2, 60)], 0));
        e.listens.heard(Duration::from_secs(20));
        e.set_source("deezer:2".into(), library);
        assert!(!e.playing && e.queue.is_empty(), "the owner's queue isn't the kid's");
        let played = std::mem::take(&mut e.status.lock().unwrap().played);
        assert_eq!(played.iter().map(|p| p.source.as_str()).collect::<Vec<_>>(), ["deezer"], "the listen is the owner's");
    }

    // ------------------------------------------------------------ preloading

    /// A sink with a buffer the test plays out by hand. A fake track's one frame per
    /// second counts as a second of audio here.
    #[derive(Default)]
    struct Buffer {
        /// Seconds of audio queued.
        queued: f64,
        flushes: usize,
    }

    struct BufferSink(Arc<Mutex<Buffer>>);

    impl Sink for BufferSink {
        fn write(&mut self, samples: &[i16]) -> usize {
            self.0.lock().unwrap().queued += (samples.len() / 2) as f64;
            samples.len()
        }
        fn pending_frames(&self) -> usize {
            (self.0.lock().unwrap().queued * RATE as f64) as usize
        }
        fn latency_frames(&self) -> usize {
            0
        }
        fn pause(&mut self) {}
        fn resume(&mut self) {}
        fn flush(&mut self) {
            let mut b = self.0.lock().unwrap();
            b.queued = 0.0;
            b.flushes += 1;
        }
        fn set_volume(&mut self, _: f32) {}
    }

    /// Preload jobs started but not run yet.
    type Jobs = std::rc::Rc<std::cell::RefCell<Vec<preload::Job>>>;

    /// An engine on a [`BufferSink`] whose preloads wait for [`run_jobs`].
    fn buffered(library: FakeLibrary) -> (Engine, Arc<FakeLibrary>, Arc<Mutex<Buffer>>, Jobs) {
        let buffer = Arc::new(Mutex::new(Buffer::default()));
        let shared = buffer.clone();
        let (_tx, rx) = channel();
        let status = Arc::new(Mutex::new(Status::default()));
        let factory: SinkFactory = Box::new(move |_, _| Ok(Box::new(BufferSink(shared.clone())) as _));
        let mut e = Engine::with_outputs(rx, status, egui::Context::default(), 0.5, factory);
        let jobs = Jobs::default();
        let queued = jobs.clone();
        e.spawn = Box::new(move |job| queued.borrow_mut().push(job));
        e.source = Some(crate::deezer::ID.key.into());
        let library = Arc::new(library);
        e.library = Some(library.clone());
        (e, library, buffer, jobs)
    }

    fn run_jobs(jobs: &Jobs) -> usize {
        let started: Vec<_> = jobs.borrow_mut().drain(..).collect();
        let n = started.len();
        started.into_iter().for_each(|job| job());
        n
    }

    /// Step until the current stream is decoded to its end (bounded).
    fn decode_to_end(e: &mut Engine) {
        for _ in 0..10_000 {
            if e.stream.as_ref().is_none_or(|s| s.finished()) && e.pending.is_empty() {
                return;
            }
            e.step();
        }
        panic!("never reached the end");
    }

    fn opened(library: &FakeLibrary) -> Vec<u64> {
        library.opened.lock().unwrap().clone()
    }

    fn shown(e: &Engine) -> (Option<u64>, usize, f64) {
        let st = e.status.lock().unwrap();
        (st.track.as_ref().map(|t| n(&t.id)), st.index, st.position)
    }

    #[test]
    fn switches_to_the_preloaded_track_without_draining() {
        let (mut e, library, buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 20), track(2, 20)], 0));
        for _ in 0..12 {
            e.step(); // ~6 s decoded: not near the end yet
        }
        assert_eq!(jobs.borrow().len(), 0, "too early to preload");
        decode_to_end(&mut e);
        assert_eq!(run_jobs(&jobs), 1, "the next track was preloaded once");
        assert_eq!(opened(&library), [1, 2]);

        e.listens.heard(Duration::from_secs(20));
        e.step();
        assert_eq!(now_playing(&e), Some(2), "switched at once");
        assert_eq!(buffer.lock().unwrap().queued, 20.0, "the sink still has all of the first track");
        assert_eq!(buffer.lock().unwrap().flushes, 1, "only the flush of the first start");
        e.publish(false);
        assert_eq!(shown(&e), (Some(1), 0, 0.0), "the first track shows while it plays out");
        buffer.lock().unwrap().queued = 5.0;
        e.publish(false);
        assert_eq!(shown(&e), (Some(1), 0, 15.0));
        assert_eq!(*library.started.lock().unwrap(), [1], "not heard yet");
        assert!(library.listens.lock().unwrap().is_empty());

        buffer.lock().unwrap().queued = 0.0; // the first track has played out
        e.step();
        assert_eq!(*library.started.lock().unwrap(), [1, 2]);
        let listens = library.listens.lock().unwrap();
        assert_eq!(listens.iter().map(|l| (n(&l.song_id), l.skipped)).collect::<Vec<_>>(), [(1, false)]);
        drop(listens);
        let (track, index, _) = shown(&e);
        assert_eq!((track, index), (Some(2), 1));
        assert_eq!(opened(&library), [1, 2], "nothing opened on the player thread");
    }

    #[test]
    fn waits_for_a_preload_still_opening() {
        let (mut e, library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 3), track(2, 3)], 0));
        decode_to_end(&mut e);
        for _ in 0..3 {
            e.step();
        }
        assert_eq!(now_playing(&e), Some(1), "waits for the preload");
        assert_eq!(opened(&library), [1], "doesn't open it a second time");
        run_jobs(&jobs);
        e.step();
        assert_eq!(now_playing(&e), Some(2));
        assert_eq!(opened(&library), [1, 2]);
    }

    #[test]
    fn a_queue_change_during_a_preload_opens_the_new_next() {
        let (mut e, library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 5), track(3, 5)], 0));
        e.step();
        assert_eq!(jobs.borrow().len(), 1, "preloading 2");
        e.handle(Cmd::Remove(1));
        e.step(); // feeds the sink
        e.step();
        assert_eq!(run_jobs(&jobs), 2, "the stale one is dropped, 3 started");
        decode_to_end(&mut e);
        e.step();
        assert_eq!(now_playing(&e), Some(3));
        assert_eq!(e.queue.index(), 1);
        // Inserted after the preload was ready: the new next is opened instead.
        e.handle(Cmd::PlayNext(vec![track(4, 5)]));
        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.step();
        assert_eq!(now_playing(&e), Some(4));
        assert_eq!(opened(&library), [1, 2, 3, 4]);
    }

    #[test]
    fn shuffle_and_repeat_changes_are_followed() {
        let (mut e, _library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play((1..=8).map(|i| track(i, 5)).collect(), 0));
        e.step();
        e.handle(Cmd::Shuffle(true));
        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.step();
        assert_eq!(e.queue.index(), 1);
        assert_eq!(now_playing(&e), e.queue.current().map(|t| n(&t.id)), "the shuffled next track");

        e.handle(Cmd::Repeat(Repeat::One));
        let current = now_playing(&e);
        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.step();
        assert_eq!((now_playing(&e), e.queue.index()), (current, 1), "repeat one plays it again");
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(0.0), "from the start");
    }

    #[test]
    fn flow_is_refilled_ahead_off_the_player_thread() {
        let (mut e, library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::PlayFlow(None));
        assert_eq!(e.queue.get(2).map(|t| n(&t.id)), Some(102));
        e.handle(Cmd::JumpTo(2));
        e.step();
        assert_eq!(*library.next_flow_id.lock().unwrap(), 3, "not fetched on the player thread");
        assert_eq!(run_jobs(&jobs), 1, "more Flow fetched ahead");
        assert_eq!(*library.next_flow_id.lock().unwrap(), 6);
        e.step(); // feeds the sink
        e.step();
        assert_eq!(e.queue.get(3).map(|t| n(&t.id)), Some(103));
        assert_eq!(run_jobs(&jobs), 1, "then the next track preloaded");
        decode_to_end(&mut e);
        e.step();
        assert_eq!(now_playing(&e), Some(103));
        assert_eq!(*library.next_flow_id.lock().unwrap(), 6, "fetched once");
    }

    fn queued(e: &Engine) -> Vec<u64> {
        (0..).map_while(|i| e.queue.get(i)).map(|t| n(&t.id)).collect()
    }

    fn banned(tracks: &[Track]) -> Cmd {
        Cmd::Banned(Arc::new(crate::model::Banned::new(tracks.iter().map(crate::model::BanEntry::track).collect())))
    }

    #[test]
    fn flow_leaves_out_what_is_banned_and_skips_it_when_playing() {
        let (mut e, _library, _buffer, _jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::PlayFlow(None));
        assert_eq!(now_playing(&e), Some(100));
        e.handle(banned(&[track(100, 2), track(101, 2), track(104, 2)]));
        assert_eq!(now_playing(&e), Some(100), "known bans alone don't skip");
        assert!(!queued(&e).contains(&101), "the queued banned one dropped");
        e.handle(Cmd::SkipBanned);
        assert_eq!(now_playing(&e), Some(102));
        assert!(e.playing);
        e.handle(Cmd::Next);
        assert_eq!(queued(&e), [100, 102, 103, 105], "the next batch without it");
    }

    #[test]
    fn a_list_the_listener_started_keeps_what_is_banned() {
        let (mut e, _library, _buffer, _jobs) = buffered(FakeLibrary::default());
        e.handle(banned(&[track(1, 30), track(3, 30)]));
        e.handle(Cmd::Play(vec![track(1, 30), track(2, 30), track(3, 30)], 0));
        assert_eq!(now_playing(&e), Some(1), "played as asked");
        assert_eq!(queued(&e), [1, 2, 3], "nothing taken out");
        e.handle(banned(&[track(2, 30)]));
        e.handle(Cmd::SkipBanned);
        assert_eq!(now_playing(&e), Some(1), "only the track playing is skipped");
    }

    #[test]
    fn skipping_a_banned_track_keeps_a_pause_and_stops_at_the_end() {
        let (mut e, _library, _buffer, _jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 30), track(2, 30)], 0));
        e.handle(Cmd::Pause);
        e.handle(banned(&[track(1, 30)]));
        e.handle(Cmd::SkipBanned);
        assert!(!e.playing && e.queue.current().map(|t| n(&t.id)) == Some(2), "on to the next, still paused");
        e.handle(Cmd::Toggle);
        assert_eq!(now_playing(&e), Some(2));
        assert!(e.playing);
        e.handle(banned(&[track(1, 30), track(2, 30)]));
        e.handle(Cmd::SkipBanned);
        assert!(!e.playing && e.stream.is_none(), "nothing after it: stopped");
    }

    #[test]
    fn bans_loaded_after_a_restore_do_not_start_playing() {
        let (mut e, _library, _buffer, _jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Restore { tracks: vec![track(7, 200), track(8, 200)], index: 0, position: 10.0, flow: None });
        e.handle(banned(&[]));
        e.handle(banned(&[track(7, 200)]));
        assert!(!e.playing && e.stream.is_none() && e.queue.current().map(|t| n(&t.id)) == Some(7));
    }

    #[test]
    fn clearing_the_queue_stops_and_empties_it() {
        let (mut e, _library, _buffer, _jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 30), track(2, 30)], 0));
        e.handle(Cmd::Clear);
        assert!(!e.playing && e.stream.is_none() && e.queue.is_empty());
        let st = lock(&e.status).clone();
        assert!(st.track.is_none() && st.queue.is_empty() && st.state == State::Stopped);
        e.handle(Cmd::Toggle);
        assert!(!e.playing, "nothing to play");

        e.handle(Cmd::Restore { tracks: vec![track(7, 200)], index: 0, position: 10.0, flow: None });
        e.handle(Cmd::Clear);
        assert!(lock(&e.status).track.is_none(), "a restored, paused queue goes too");
    }

    #[test]
    fn flow_fetched_after_it_was_cleared_is_dropped() {
        let (mut e, _library, buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::PlayFlow(None));
        e.handle(Cmd::JumpTo(2));
        e.step();
        e.handle(Cmd::ClearUpcoming);
        run_jobs(&jobs);
        e.step();
        assert!(e.queue.get(3).is_none(), "nothing added");
        decode_to_end(&mut e);
        buffer.lock().unwrap().queued = 0.0;
        e.step();
        assert!(!e.playing && now_playing(&e).is_none(), "the queue ended");
    }

    #[test]
    fn skipping_seeking_back_and_switching_source_drop_the_preload() {
        let (mut e, library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 30), track(2, 30), track(3, 30)], 0));
        decode_to_end(&mut e);
        run_jobs(&jobs);
        assert!(e.preload.is_some());
        e.handle(Cmd::Seek(0.0));
        e.step();
        assert!(e.preload.is_none(), "far from the end again");

        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.handle(Cmd::Next);
        assert!(e.preload.is_none());
        assert_eq!(now_playing(&e), Some(2), "opened as usual");

        decode_to_end(&mut e);
        e.set_source(crate::subsonic::ID.key.into(), library.clone());
        e.set_source(crate::deezer::ID.key.into(), library.clone());
        assert!(e.preload.is_none() && e.handoff.is_none());
        run_jobs(&jobs);
        assert!(e.preload.is_none(), "a late result goes nowhere");
    }

    #[test]
    fn skipping_while_the_previous_track_plays_out_never_starts_the_one_skipped() {
        let (mut e, library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 5), track(3, 5)], 0));
        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.listens.heard(Duration::from_secs(5));
        e.step();
        assert!(e.handoff.is_some());
        e.handle(Cmd::Next);
        assert_eq!(now_playing(&e), Some(3));
        assert_eq!(*library.started.lock().unwrap(), [1, 3], "2 was never heard");
        assert_eq!(library.listens.lock().unwrap().iter().map(|l| n(&l.song_id)).collect::<Vec<_>>(), [1]);
    }

    #[test]
    fn seeking_while_the_previous_track_plays_out_seeks_the_new_one() {
        let (mut e, library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 5), track(2, 30)], 0));
        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.listens.heard(Duration::from_secs(5));
        e.step();
        e.handle(Cmd::Seek(10.0));
        assert!(e.handoff.is_none());
        assert_eq!(e.stream.as_ref().map(|s| (n(&s.song_id()), s.written())), Some((2, 10.0)));
        assert_eq!(*library.started.lock().unwrap(), [1, 2]);
        let listens = library.listens.lock().unwrap();
        assert_eq!(listens.iter().map(|l| (n(&l.song_id), l.skipped)).collect::<Vec<_>>(), [(1, false)], "the seek isn't 1's");
    }

    #[test]
    fn a_failed_preload_is_opened_again_at_the_end() {
        // Unplayable: skipped, as without preloading.
        let (mut e, library, _tx) = engine(FakeLibrary { unplayable: vec![2], ..Default::default() });
        e.handle(Cmd::Play(vec![track(1, 3), track(2, 3), track(3, 3)], 0));
        play_out(&mut e);
        assert_eq!(*library.started.lock().unwrap(), [1, 3]);
        assert!(e.status.lock().unwrap().error.as_deref().is_some_and(|m| m.contains("not available")));

        // Offline while preloading but back by the end: plays on.
        let (mut e, library, buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 3), track(2, 3)], 0));
        library.offline.store(true, std::sync::atomic::Ordering::Relaxed);
        decode_to_end(&mut e);
        run_jobs(&jobs);
        e.step();
        library.offline.store(false, std::sync::atomic::Ordering::Relaxed);
        buffer.lock().unwrap().queued = 0.0;
        e.step();
        assert_eq!(now_playing(&e), Some(2));
        assert!(e.status.lock().unwrap().error.is_none());
    }

    #[test]
    fn sleep_at_the_end_of_the_track_preloads_nothing() {
        let (mut e, _library, _buffer, jobs) = buffered(FakeLibrary::default());
        e.handle(Cmd::Play(vec![track(1, 3), track(2, 3)], 0));
        e.handle(Cmd::Sleep(Some(Sleep::EndOfTrack)));
        decode_to_end(&mut e);
        assert_eq!(jobs.borrow().len(), 0);
    }

    fn album_track(id: u64, secs: u32, album: &str) -> Track {
        Track { album_id: album.into(), ..track(id, secs) }
    }

    fn episode(id: u64, secs: u32) -> Track {
        let episode = crate::model::Episode { url: format!("https://example.com/{id}.mp3"), show_id: "1".into(), published: String::new() };
        Track { origin: Origin::Episode(episode), ..track(id, secs) }
    }

    /// Step until the stream is track `id`; where the one before had got to.
    fn step_until_playing(e: &mut Engine, id: u64) -> f64 {
        for _ in 0..10_000 {
            let before = e.stream.as_ref().map_or(0.0, |s| s.written());
            e.step();
            if now_playing(e) == Some(id) {
                return before;
            }
        }
        panic!("{id} never started");
    }

    #[test]
    fn a_crossfade_starts_that_long_before_the_end_and_plays_the_old_track_out() {
        let (mut e, _, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Crossfade(3.0));
        e.handle(Cmd::Play(vec![album_track(1, 10, "a"), album_track(2, 10, "b")], 0));
        let at = step_until_playing(&mut e, 2);
        assert!((7.0..8.0).contains(&at), "switched at {at}");
        assert!(e.outgoing.is_some(), "the first plays out under the second");
        for _ in 0..20 {
            e.step();
        }
        assert!(e.outgoing.is_none(), "and lets go once it ends");
        assert_eq!(now_playing(&e), Some(2));
        play_out(&mut e);
    }

    #[test]
    fn evening_out_loudness_turns_each_track_by_its_own_gain() {
        let (mut e, _, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Crossfade(3.0));
        let quiet = Track { gain: Some(6.0), ..album_track(1, 10, "a") };
        let loud = Track { gain: Some(-6.0), ..album_track(2, 10, "b") };
        e.handle(Cmd::Play(vec![quiet, loud, track(3, 10)], 0));
        let decoded = |e: &mut Engine| {
            e.pending = vec![10_000, -10_000];
            e.process();
            std::mem::take(&mut e.pending)
        };
        assert_eq!(decoded(&mut e), [10_000, -10_000], "off: as mastered");

        e.handle(Cmd::EvenLoudness(true));
        let up = decoded(&mut e);
        assert!(up[0] > 15_000 && up[0] < i16::MAX && up[1] == -up[0], "the quiet one turned up, rounded off: {up:?}");

        step_until_playing(&mut e, 2);
        let out = e.outgoing.as_mut().expect("crossfading");
        assert!((out.level - dsp::level_factor(6.0)).abs() < 1e-6, "the old track keeps its own level");
        out.buf.clear();
        out.done = out.total;
        assert_eq!(decoded(&mut e), [5012, -5012], "the loud one turned down");

        e.handle(Cmd::Next);
        let unknown = (10_000.0 * dsp::level_factor(UNKNOWN_GAIN)).round() as i16;
        assert_eq!(decoded(&mut e), [unknown, -unknown], "a song of unknown loudness turned down like a typical one");
        e.handle(Cmd::Play(vec![episode(4, 10)], 0));
        assert_eq!(decoded(&mut e), [10_000, -10_000], "an episode as it is");
    }

    #[test]
    fn no_crossfade_within_an_album_or_into_an_episode() {
        for next in [album_track(2, 10, "a"), Track { album_id: "b".into(), ..episode(2, 10) }] {
            let (mut e, _, _tx) = engine(FakeLibrary::default());
            e.handle(Cmd::Crossfade(3.0));
            e.handle(Cmd::Play(vec![album_track(1, 10, "a"), next], 0));
            assert_eq!(step_until_playing(&mut e, 2), 10.0, "the first played to its end");
            assert!(e.outgoing.is_none());
        }
    }

    #[test]
    fn skipping_during_a_crossfade_cuts_it() {
        let (mut e, _, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Crossfade(3.0));
        e.handle(Cmd::Play(vec![album_track(1, 10, "a"), album_track(2, 10, "b"), album_track(3, 10, "c")], 0));
        step_until_playing(&mut e, 2);
        assert!(e.outgoing.is_some());
        e.handle(Cmd::Next);
        assert!(e.outgoing.is_none());
        assert_eq!(now_playing(&e), Some(3));
    }

    #[test]
    fn episodes_play_at_the_podcast_speed_and_music_at_one() {
        let (mut e, lib, _tx) = engine(FakeLibrary::default());
        e.handle(Cmd::Speed(1.5));
        e.handle(Cmd::Play(vec![episode(1, 5), track(2, 5)], 0));
        assert_eq!(e.stretcher.as_ref().map(Stretcher::speed), Some(1.5));
        e.publish(false);
        assert_eq!(e.status.lock().unwrap().speed, 1.5);
        step_until_playing(&mut e, 2);
        assert!(e.stretcher.is_none(), "music isn't stretched");
        play_out(&mut e);
        assert_eq!(*lib.opened.lock().unwrap(), [1, 2], "the episode drained, then the music started");

        e.handle(Cmd::Play(vec![episode(3, 5)], 0));
        e.handle(Cmd::Speed(1.0));
        assert!(e.stretcher.is_none(), "back to 1: nothing to stretch");
    }

    #[test]
    fn the_position_counts_what_the_output_holds_at_speed() {
        struct Holding;
        impl Sink for Holding {
            fn write(&mut self, samples: &[i16]) -> usize {
                samples.len()
            }
            fn pending_frames(&self) -> usize {
                RATE as usize
            }
            fn latency_frames(&self) -> usize {
                0
            }
            fn pause(&mut self) {}
            fn resume(&mut self) {}
            fn flush(&mut self) {}
            fn set_volume(&mut self, _: f32) {}
        }
        let (tx, rx) = channel();
        drop(tx);
        let mut e = with_outputs(rx, Arc::new(Mutex::new(Status::default())), 0.5, Box::new(|_, _| Ok(Box::new(Holding) as _)));
        e.library = Some(Arc::new(FakeLibrary::default()));
        e.handle(Cmd::Speed(2.0));
        e.handle(Cmd::Play(vec![episode(1, 60)], 0));
        e.stream.as_mut().unwrap().set_written(30.0);
        assert_eq!(e.heard_position(), 28.0, "a second held at 2× is two seconds of the episode");
    }

    #[test]
    fn an_episode_opens_where_it_was_left_but_starting_over_starts_over() {
        let (mut e, _, _tx) = engine(FakeLibrary::default());
        let starts = [(TrackId::from(1), 120.0), (TrackId::from(2), 300.0), (TrackId::from(3), 50.0)];
        e.handle(Cmd::EpisodeStarts(Arc::new(starts.into_iter().collect())));
        e.handle(Cmd::Play(vec![episode(1, 600), episode(2, 600), track(3, 600)], 0));
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(120.0));
        e.handle(Cmd::Seek(0.0));
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(0.0), "a seek goes where asked");
        e.handle(Cmd::JumpTo(0));
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(0.0), "the one playing, started over");
        e.handle(Cmd::Next);
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(300.0));
        e.handle(Cmd::Next);
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(0.0), "music starts at its start");
    }

    #[test]
    fn a_new_speed_carries_on_from_what_is_heard() {
        struct Holding;
        impl Sink for Holding {
            fn write(&mut self, samples: &[i16]) -> usize {
                samples.len()
            }
            fn pending_frames(&self) -> usize {
                RATE as usize
            }
            fn latency_frames(&self) -> usize {
                0
            }
            fn pause(&mut self) {}
            fn resume(&mut self) {}
            fn flush(&mut self) {}
            fn set_volume(&mut self, _: f32) {}
        }
        let (_tx, rx) = channel();
        let mut e = with_outputs(rx, Arc::new(Mutex::new(Status::default())), 0.5, Box::new(|_, _| Ok(Box::new(Holding) as _)));
        e.library = Some(Arc::new(FakeLibrary::default()));
        e.handle(Cmd::Speed(2.0));
        e.handle(Cmd::Play(vec![episode(1, 600)], 0));
        e.stream.as_mut().unwrap().set_written(30.0);
        e.handle(Cmd::Speed(1.0));
        assert_eq!(e.stream.as_ref().map(|s| s.written()), Some(28.0), "from 28 s, heard at 2×");
        assert!(e.stretcher.is_none());
    }
}
