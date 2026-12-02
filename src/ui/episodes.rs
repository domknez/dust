//! Where each podcast episode was left, so it starts there next time, and which
//! were heard to the end. Kept in `episodes.json` next to the settings, from the
//! player's status: every [`SAVE_EVERY`] while an episode plays, when it pauses,
//! and when another track takes over.

use crate::model::{Track, TrackId};
use crate::player::{State, Status};
use serde_json::{Map, Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};

const FILE: &str = "episodes.json";
const SAVE_EVERY: Duration = Duration::from_secs(15);
/// Episodes remembered, the latest first.
const KEEP: usize = 500;
/// Less than this far in isn't worth coming back to.
const MIN_AT: f64 = 30.0;
/// This close to the end, it was heard.
const DONE_LEFT: f64 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    /// Where it was left, seconds (0 once heard).
    pub at: f64,
    pub duration: u32,
    pub done: bool,
    /// When it was last listened to, Unix seconds.
    pub updated: u64,
}

#[derive(Default)]
pub struct Episodes {
    /// The file; None keeps them in memory (tests).
    file: Option<PathBuf>,
    marks: HashMap<String, Mark>,
    /// The episode the status showed last, and where.
    last: Option<(Track, f64, State)>,
    saved: Option<Instant>,
}

impl Episodes {
    /// The ones kept in `dir` (none when it has none, or it's unreadable).
    pub fn load(dir: Option<PathBuf>) -> Episodes {
        let file = dir.map(|d| d.join(FILE));
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        Episodes { file, marks: parse(&text), ..Default::default() }
    }

    /// Where `track` was left, if it was.
    fn mark(&self, track: &Track) -> Option<&Mark> {
        self.marks.get(track.id.as_str())
    }

    /// Where each episode not heard to the end starts next time: for the player.
    pub fn starts(&self) -> HashMap<TrackId, f64> {
        self.marks.iter().filter(|(_, m)| !m.done && m.at > 0.0).map(|(id, m)| (TrackId::new(id), m.at)).collect()
    }

    /// "23m left" or "Played" (and whether it was), for an episode's row.
    pub fn left(&self, track: &Track) -> Option<(String, bool)> {
        let mark = self.mark(track)?;
        if mark.done {
            return Some(("Played".into(), true));
        }
        let left = (f64::from(mark.duration.max(track.duration)) - mark.at).max(60.0);
        Some((format!("{}m left", (left / 60.0).round()), false))
    }

    /// The player's status this frame. Returns whether where episodes start changed
    /// (the player should be told).
    pub fn update(&mut self, st: &Status, now: Instant) -> bool {
        let current = st
            .track
            .as_ref()
            .filter(|t| t.is_episode() && matches!(st.state, State::Playing | State::Paused))
            .map(|t| (t.clone(), st.position, st.state));
        let mut changed = false;
        // Another track took over (or nothing plays): the one before stays where it was left.
        if let Some((before, at, _)) = self.last.take_if(|(t, ..)| current.as_ref().is_none_or(|(c, ..)| c.id != t.id)) {
            changed |= self.record(&before, at);
        }
        if let Some((track, at, state)) = current {
            let paused_now = state == State::Paused && self.last.as_ref().is_some_and(|(.., was)| *was == State::Playing);
            let due = state == State::Playing && self.saved.is_none_or(|s| now.duration_since(s) >= SAVE_EVERY);
            if paused_now || due {
                changed |= self.record(&track, at);
                self.saved = Some(now);
            }
            self.last = Some((track, at, state));
        }
        changed
    }

    /// dust is quitting: keep where the episode playing is.
    pub fn flush(&mut self) {
        if let Some((track, at, _)) = self.last.take() {
            self.record(&track, at);
        }
    }

    /// `track` was left at `at`: keep that (or that it was heard, or forget it when
    /// it had barely started). Returns whether anything changed.
    fn record(&mut self, track: &Track, at: f64) -> bool {
        let key = track.id.as_str().to_string();
        let done = track.duration > 0 && at >= f64::from(track.duration) - DONE_LEFT;
        let before = self.marks.get(&key).cloned();
        let mark = match &before {
            _ if done => Some(Mark { at: 0.0, duration: track.duration, done: true, updated: crate::clock::unix_now() }),
            // Played again from the start: it stays heard until it's further in.
            Some(m) if at < MIN_AT && m.done => Some(m.clone()),
            _ if at < MIN_AT => None,
            _ => Some(Mark { at, duration: track.duration, done: false, updated: crate::clock::unix_now() }),
        };
        let same = |a: &Option<Mark>, b: &Option<Mark>| match (a, b) {
            (Some(a), Some(b)) => a.at == b.at && a.done == b.done,
            (None, None) => true,
            _ => false,
        };
        if same(&before, &mark) {
            return false;
        }
        match mark {
            Some(m) => self.marks.insert(key, m),
            None => self.marks.remove(&key),
        };
        self.save();
        true
    }

    fn save(&mut self) {
        if self.marks.len() > KEEP {
            let mut by_age: Vec<(String, u64)> = self.marks.iter().map(|(k, m)| (k.clone(), m.updated)).collect();
            by_age.sort_by_key(|(_, at)| std::cmp::Reverse(*at));
            for (old, _) in by_age.into_iter().skip(KEEP) {
                self.marks.remove(&old);
            }
        }
        let Some(file) = &self.file else { return };
        let all: Map<String, Value> = self
            .marks
            .iter()
            .map(|(id, m)| (id.clone(), json!({ "at": m.at, "duration": m.duration, "done": m.done, "updated": m.updated })))
            .collect();
        if let Err(e) = crate::atomic_file::write(file, Value::Object(all).to_string()) {
            log_warn!("could not save podcast positions to {}: {e}", file.display());
        }
    }
}

fn parse(text: &str) -> HashMap<String, Mark> {
    let Ok(Value::Object(all)) = serde_json::from_str::<Value>(text) else { return HashMap::new() };
    all.into_iter()
        .filter_map(|(id, m)| {
            let mark = Mark {
                at: m["at"].as_f64()?,
                duration: m["duration"].as_u64().unwrap_or(0) as u32,
                done: m["done"].as_bool().unwrap_or(false),
                updated: m["updated"].as_u64().unwrap_or(0),
            };
            Some((id, mark))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Episode, Origin};

    fn episode(id: u64, secs: u32) -> Track {
        let episode = Episode { url: format!("https://example.com/{id}.mp3"), show_id: "1".into(), published: String::new() };
        Track { origin: Origin::Episode(episode), duration: secs, ..Track::test(id) }
    }

    fn status(track: Option<Track>, state: State, position: f64) -> Status {
        Status { track, state, position, ..Default::default() }
    }

    #[test]
    fn an_episode_is_kept_where_it_was_left_and_forgotten_once_heard() {
        let mut eps = Episodes::default();
        let t0 = Instant::now();
        let ep = episode(1, 3600);
        assert!(!eps.update(&status(Some(ep.clone()), State::Playing, 10.0), t0), "barely started");
        assert!(eps.update(&status(Some(ep.clone()), State::Playing, 120.0), t0 + SAVE_EVERY));
        assert!(!eps.update(&status(Some(ep.clone()), State::Playing, 125.0), t0 + SAVE_EVERY + Duration::from_secs(5)), "not yet again");
        assert!(eps.update(&status(Some(ep.clone()), State::Paused, 130.0), t0 + SAVE_EVERY + Duration::from_secs(6)), "pausing keeps it");
        assert_eq!(eps.starts().get(&ep.id), Some(&130.0));
        assert_eq!(eps.left(&ep), Some(("58m left".into(), false)));

        // Another track: where the episode was is kept.
        let other = episode(2, 600);
        eps.update(&status(Some(ep.clone()), State::Playing, 900.0), t0 + Duration::from_secs(60));
        eps.update(&status(Some(other), State::Playing, 0.0), t0 + Duration::from_secs(61));
        assert_eq!(eps.starts().get(&ep.id), Some(&900.0));

        // Heard to the end.
        eps.update(&status(Some(ep.clone()), State::Playing, 3590.0), t0 + Duration::from_secs(120));
        assert!(eps.starts().is_empty());
        assert_eq!(eps.left(&ep), Some(("Played".into(), true)));
        eps.update(&status(Some(ep.clone()), State::Playing, 5.0), t0 + Duration::from_secs(200));
        assert_eq!(eps.left(&ep), Some(("Played".into(), true)), "played again from the start: still heard");
    }

    #[test]
    fn music_is_not_kept_and_the_file_round_trips() {
        let mut eps = Episodes::default();
        let song = Track { duration: 300, ..Track::test(3) };
        assert!(!eps.update(&status(Some(song), State::Playing, 200.0), Instant::now()));
        let dir = std::env::temp_dir().join(format!("dust-episodes-{}", std::process::id()));
        let mut kept = Episodes::load(Some(dir.clone()));
        kept.update(&status(Some(episode(4, 3000)), State::Playing, 400.0), Instant::now());
        kept.flush();
        let read = Episodes::load(Some(dir.clone()));
        assert_eq!(read.starts().get(&TrackId::from(4)), Some(&400.0));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
