//! Queue bookkeeping: the tracks, which one is current, shuffle and endless Flow.
//! Pure data manipulation — no audio, no network — so it is fully unit-testable.

use super::LastHeard;
use crate::model::{Banned, Track, TrackId};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Endless Flow (a music server's Radio): the queue refills itself from the source
/// as it runs out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Flow {
    /// Mood/genre config ("chill", ...); None for plain Flow.
    pub mood: Option<String>,
}

/// What removing an entry did to the current track.
#[derive(Debug, PartialEq)]
pub enum Removed {
    Nothing,
    /// An entry other than the current one.
    Other,
    /// The current track; `current` now points at what took its place, if anything.
    Current {
        replaced: bool,
    },
}

#[derive(Default)]
pub struct Queue {
    tracks: Vec<Track>,
    index: usize,
    pub flow: Option<Flow>,
    /// Shuffled: the track ids in the order before shuffling, to put it back.
    unshuffled: Option<Vec<TrackId>>,
    /// When each track was last heard, for the shuffled order; None with the play
    /// history off.
    heard: Option<Arc<LastHeard>>,
    /// What Flow leaves out.
    banned: Option<Arc<Banned>>,
    /// Changed since the UI last took a copy.
    dirty: bool,
}

impl Queue {
    pub fn current(&self) -> Option<&Track> {
        self.tracks.get(self.index)
    }

    /// The entry at `i`.
    pub fn get(&self, i: usize) -> Option<&Track> {
        self.tracks.get(i)
    }

    pub fn index(&self) -> usize {
        self.index
    }

    pub fn is_empty(&self) -> bool {
        self.tracks.is_empty()
    }

    pub fn shuffled(&self) -> bool {
        self.unshuffled.is_some()
    }

    pub fn has_next(&self) -> bool {
        self.index + 1 < self.tracks.len()
    }

    /// Copy for the UI if anything changed since the last call.
    pub fn take_snapshot(&mut self) -> Option<Vec<Track>> {
        std::mem::take(&mut self.dirty).then(|| self.tracks.clone())
    }

    /// Take over a queue as it is (e.g. restored from the last session).
    pub fn replace(&mut self, tracks: Vec<Track>, index: usize) {
        self.tracks = tracks;
        self.index = index;
        self.flow = None;
        if self.unshuffled.is_some() {
            self.unshuffled = Some(Vec::new());
        }
        self.dirty = true;
    }

    /// A new queue to play from `index`; when shuffled, that track goes first and
    /// the rest follow in random order.
    pub fn play(&mut self, tracks: Vec<Track>, index: usize) {
        self.replace(tracks, index);
        if self.shuffled() {
            self.unshuffled = Some(self.tracks.iter().map(|t| t.id.clone()).collect());
            if index < self.tracks.len() {
                let first = self.tracks.remove(index);
                self.tracks.insert(0, first);
            }
            self.index = 0;
            self.shuffle_upcoming();
        }
    }

    /// Shuffle on: everything after the current track in random order. Off: back to
    /// the order before shuffling, still on the current track (tracks added while
    /// shuffled keep their order at the end).
    pub fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffled() {
            return;
        }
        if on {
            self.unshuffled = Some(self.tracks.iter().map(|t| t.id.clone()).collect());
            self.shuffle_upcoming();
            return;
        }
        let order = self.unshuffled.take().unwrap_or_default();
        let mut rank: HashMap<&TrackId, usize> = HashMap::with_capacity(order.len());
        for (i, id) in order.iter().enumerate() {
            rank.entry(id).or_insert(i);
        }
        let mut entries: Vec<usize> = (0..self.tracks.len()).collect();
        entries.sort_by_key(|&i| rank.get(&self.tracks[i].id).copied().unwrap_or(usize::MAX));
        self.index = entries.iter().position(|&i| i == self.index).unwrap_or(0);
        self.tracks = entries.into_iter().map(|i| self.tracks[i].clone()).collect();
        self.dirty = true;
    }

    /// The play history the shuffled order goes by, from the next shuffle on.
    pub fn set_heard(&mut self, heard: Option<Arc<LastHeard>>) {
        self.heard = heard;
    }

    /// What Flow leaves out from now on.
    pub fn set_banned(&mut self, banned: Arc<Banned>) {
        self.banned = Some(banned);
    }

    /// Whether `track` is kept out of Flow.
    pub fn is_banned(&self, track: &Track) -> bool {
        self.banned.as_ref().is_some_and(|b| b.blocks(track))
    }

    /// Take what's banned out of what's still to come (in Flow; a list the
    /// listener started is theirs to keep).
    pub fn drop_banned_upcoming(&mut self) {
        let Some(banned) = self.banned.clone() else { return };
        let start = (self.index + 1).min(self.tracks.len());
        let before = self.tracks.len();
        let upcoming = self.tracks.split_off(start);
        self.tracks.extend(upcoming.into_iter().filter(|t| !banned.blocks(t)));
        self.dirty |= self.tracks.len() != before;
    }

    /// Everything after the current track in shuffled order (see [`super::shuffle`]).
    fn shuffle_upcoming(&mut self) {
        // Guests' picks waiting next stay first, in their order.
        let start = (self.index + 1).min(self.tracks.len()) + self.guest_picks_next();
        let mut upcoming = self.tracks.split_off(start);
        let now = crate::clock::unix_now();
        super::shuffle::shuffle(&mut upcoming, self.current(), self.heard.as_deref(), now, &mut fastrand::Rng::new());
        self.tracks.append(&mut upcoming);
        self.dirty = true;
    }

    /// Start endless Flow with an empty queue (filled by [`Queue::extend_unique`]).
    pub fn start_flow(&mut self, flow: Flow) {
        self.tracks.clear();
        self.index = 0;
        self.flow = Some(flow);
        if self.unshuffled.is_some() {
            self.unshuffled = Some(Vec::new());
        }
        self.dirty = true;
    }

    pub fn enqueue(&mut self, tracks: Vec<Track>) {
        if self.tracks.is_empty() {
            self.index = 0;
        }
        self.tracks.extend(tracks);
        self.dirty = true;
    }

    pub fn play_next(&mut self, tracks: Vec<Track>) {
        let at = if self.tracks.is_empty() { 0 } else { self.index + 1 };
        self.tracks.splice(at..at, tracks);
        self.dirty = true;
    }

    /// How many guests' picks wait right after the track playing.
    fn guest_picks_next(&self) -> usize {
        self.tracks.iter().skip(self.index + 1).take_while(|t| t.guest.is_some()).count()
    }

    /// A guest's pick from the phone remote's party page: after the guests' picks
    /// waiting right after the track playing, so they play in the order asked.
    /// Where it went; None (nothing added) when it's already waiting.
    pub fn add_guest(&mut self, track: Track) -> Option<usize> {
        if self.tracks.is_empty() {
            self.index = 0;
            if let Some(order) = &mut self.unshuffled {
                order.push(track.id.clone());
            }
            self.tracks.push(track);
            self.dirty = true;
            return Some(0);
        }
        let next = self.index + 1;
        if self.tracks.iter().skip(next).any(|t| t.id == track.id) {
            return None;
        }
        let ahead = self.guest_picks_next();
        let at = next + ahead;
        // Shuffled: in the order to go back to, as far after the track playing.
        if let Some(order) = &mut self.unshuffled {
            let current = &self.tracks[self.index].id;
            let after = order.iter().position(|id| id == current).map_or(order.len(), |i| i + 1);
            order.insert((after + ahead).min(order.len()), track.id.clone());
        }
        self.tracks.insert(at, track);
        self.dirty = true;
        Some(at)
    }

    /// Append tracks not already queued (Flow batches overlap) and not banned.
    /// Returns whether any were added.
    pub fn extend_unique(&mut self, tracks: Vec<Track>) -> bool {
        let mut queued: HashSet<TrackId> = self.tracks.iter().map(|t| t.id.clone()).collect();
        let before = self.tracks.len();
        let banned = self.banned.clone();
        let wanted = |t: &Track| banned.as_ref().is_none_or(|b| !b.blocks(t));
        self.tracks.extend(tracks.into_iter().filter(|t| wanted(t) && queued.insert(t.id.clone())));
        let added = self.tracks.len() > before;
        self.dirty |= added;
        added
    }

    pub fn remove(&mut self, i: usize) -> Removed {
        if i >= self.tracks.len() {
            return Removed::Nothing;
        }
        self.tracks.remove(i);
        self.dirty = true;
        if i < self.index {
            self.index -= 1;
            Removed::Other
        } else if i == self.index {
            let replaced = self.index < self.tracks.len();
            if !replaced {
                self.index = self.tracks.len().saturating_sub(1);
            }
            Removed::Current { replaced }
        } else {
            Removed::Other
        }
    }

    pub fn move_entry(&mut self, from: usize, to: usize) {
        if from >= self.tracks.len() || to >= self.tracks.len() || from == to {
            return;
        }
        let track = self.tracks.remove(from);
        self.tracks.insert(to, track);
        self.index = index_after_move(self.index, from, to);
        self.dirty = true;
    }

    /// Make entry `i` current. Returns false if it doesn't exist.
    pub fn jump_to(&mut self, i: usize) -> bool {
        let valid = i < self.tracks.len();
        if valid {
            self.index = i;
        }
        valid
    }

    /// Move to the next entry. Returns false at the end of the queue.
    pub fn advance(&mut self) -> bool {
        let moved = self.has_next();
        if moved {
            self.index += 1;
        }
        moved
    }

    /// Move to the previous entry. Returns false at the start.
    pub fn back(&mut self) -> bool {
        let moved = self.index > 0;
        if moved {
            self.index -= 1;
        }
        moved
    }

    /// Drop everything after the current track and stop endless Flow.
    pub fn clear_upcoming(&mut self) {
        self.flow = None;
        self.tracks.truncate(self.index + 1);
        self.dirty = true;
    }
}

/// Where the current track ends up after moving the entry at `from` to `to`.
fn index_after_move(current: usize, from: usize, to: usize) -> usize {
    if current == from {
        to
    } else if from < current && to >= current {
        current - 1
    } else if from > current && to <= current {
        current + 1
    } else {
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(id: u64) -> Track {
        Track {
            title: id.to_string(),
            artist: String::new(),
            album: String::new(),
            album_id: String::new(),
            duration: 1,
            ..Track::test(id)
        }
    }

    /// The number a test track was made with.
    fn number(t: &Track) -> u64 {
        t.id.as_str().parse().unwrap()
    }

    fn ids(q: &Queue) -> Vec<u64> {
        q.tracks.iter().map(number).collect()
    }

    /// Simulate on a real Vec and compare with the bookkeeping.
    #[test]
    fn move_keeps_current_track() {
        for len in 1..6 {
            for current in 0..len {
                for from in 0..len {
                    for to in 0..len {
                        let mut v: Vec<usize> = (0..len).collect();
                        let x = v.remove(from);
                        v.insert(to, x);
                        let expected = v.iter().position(|&t| t == current).unwrap();
                        assert_eq!(index_after_move(current, from, to), expected, "len {len} cur {current} {from}->{to}");
                    }
                }
            }
        }
    }

    #[test]
    fn adding_only_queued_tracks_changes_nothing() {
        let mut q = Queue::default();
        q.replace(vec![t(1), t(2)], 0);
        let _ = q.take_snapshot();
        assert!(!q.extend_unique(vec![t(2), t(1)]));
        assert!(q.take_snapshot().is_none(), "no new queue to show or save");
        assert!(q.extend_unique(vec![t(2), t(3), t(3)]));
        assert_eq!(ids(&q), [1, 2, 3]);
    }

    #[test]
    fn play_next_and_enqueue() {
        let mut q = Queue::default();
        q.enqueue(vec![t(1)]);
        q.play_next(vec![t(2)]);
        q.enqueue(vec![t(3)]);
        assert_eq!(ids(&q), [1, 2, 3]);
        assert_eq!(q.current().map(number), Some(1));
    }

    #[test]
    fn guests_picks_wait_in_the_order_asked_before_the_rest() {
        let mut q = Queue::default();
        assert_eq!(q.add_guest(guest(9)), Some(0), "an empty queue takes it");
        assert_eq!((ids(&q), q.index()), (vec![9], 0));
        let mut q = Queue::default();
        q.replace((1..=4).map(t).collect(), 1);
        assert_eq!(q.add_guest(guest(7)), Some(2));
        assert_eq!(q.add_guest(guest(8)), Some(3));
        assert_eq!(ids(&q), [1, 2, 7, 8, 3, 4], "after the one playing, then after the guests' picks");
        assert_eq!(q.add_guest(guest(8)), None, "already waiting");
        assert_eq!(q.add_guest(guest(3)), None, "already queued");
        assert_eq!(q.add_guest(guest(1)), Some(4), "played already: may come again");
        assert_eq!(ids(&q), [1, 2, 7, 8, 1, 3, 4]);
        assert_eq!(q.current().map(number), Some(2));
    }

    fn guest(id: u64) -> Track {
        Track { guest: Some(Arc::new(crate::model::Guest { id: "g".into(), name: "Ana".into() })), ..t(id) }
    }

    #[test]
    fn guests_picks_keep_their_place_through_shuffle() {
        let mut q = Queue::default();
        q.replace((1..=20).map(t).collect(), 0);
        q.add_guest(guest(30));
        q.set_shuffle(true);
        q.add_guest(guest(31));
        assert_eq!(ids(&q)[..3], [1, 30, 31], "shuffling leaves them next");
        q.set_shuffle(false);
        assert_eq!(ids(&q)[..4], [1, 30, 31, 2], "and so does going back to the order");
    }

    #[test]
    fn remove_adjusts_current() {
        let mut q = Queue::default();
        q.replace((1..=4).map(t).collect(), 2);
        assert_eq!(q.remove(0), Removed::Other);
        assert_eq!(q.current().map(number), Some(3));
        assert_eq!(q.remove(1), Removed::Current { replaced: true });
        assert_eq!(q.current().map(number), Some(4));
        assert_eq!(q.remove(1), Removed::Current { replaced: false });
        assert_eq!(q.remove(9), Removed::Nothing);
    }

    #[test]
    fn flow_extends_without_duplicates() {
        let mut q = Queue::default();
        q.start_flow(Flow { mood: Some("chill".into()) });
        assert!(q.extend_unique(vec![t(1), t(2)]));
        assert!(!q.extend_unique(vec![t(2)]));
        assert_eq!(ids(&q), [1, 2]);
        q.clear_upcoming();
        assert_eq!(ids(&q), [1]);
        assert!(q.flow.is_none());
    }

    #[test]
    fn shuffle_keeps_current_and_restores_order() {
        let mut q = Queue::default();
        q.replace((1..=20).map(t).collect(), 4);
        q.set_shuffle(true);
        assert_eq!(q.current().map(number), Some(5));
        assert_eq!(ids(&q)[..5], [1, 2, 3, 4, 5]);
        let mut sorted = ids(&q);
        sorted.sort();
        assert_eq!(sorted, (1..=20).collect::<Vec<_>>());
        q.advance();
        let now = number(q.current().unwrap());
        q.enqueue(vec![t(30), t(31)]);
        q.set_shuffle(false);
        assert_eq!(ids(&q), (1..=20).chain([30, 31]).collect::<Vec<_>>());
        assert_eq!(q.current().map(number), Some(now));
    }

    #[test]
    fn shuffled_play_starts_with_the_chosen_track() {
        let mut q = Queue::default();
        q.set_shuffle(true);
        q.play((1..=10).map(t).collect(), 6);
        assert_eq!((q.index(), q.current().map(number)), (0, Some(7)));
        q.set_shuffle(false);
        assert_eq!(ids(&q), (1..=10).collect::<Vec<_>>());
        assert_eq!(q.current().map(number), Some(7));
        q.play((1..=3).map(t).collect(), 1);
        assert_eq!(ids(&q), [1, 2, 3]);
    }

    #[test]
    fn shuffled_queues_keep_artists_apart_from_the_current_track_on() {
        let by = |id: u64, artist: &str| Track { artist: artist.into(), ..t(id) };
        for _ in 0..50 {
            let mut q = Queue::default();
            q.set_shuffle(true);
            q.play(vec![by(1, "a"), by(2, "a"), by(3, "b"), by(4, "c"), by(5, "a")], 0);
            let artists: Vec<&str> = q.tracks.iter().map(|t| t.artist.as_str()).collect();
            assert_eq!(artists[0], "a", "the chosen track first");
            assert!(artists.windows(2).all(|w| w[0] != w[1]), "{artists:?}");
        }
    }

    #[test]
    fn snapshot_only_when_changed() {
        let mut q = Queue::default();
        assert!(q.take_snapshot().is_none());
        q.enqueue(vec![t(1)]);
        assert_eq!(q.take_snapshot().map(|v| v.len()), Some(1));
        assert!(q.take_snapshot().is_none());
    }
}
