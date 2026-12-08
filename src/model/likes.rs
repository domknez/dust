//! What the listener likes (tracks, albums and artists), and what they never want
//! to hear (tracks and artists banned from Flow and mixes).

use super::{Track, TrackId};
use std::collections::HashSet;

/// Something the listener can like: favourite tracks, albums and followed artists on
/// Deezer, starred ones on a music server.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Likeable {
    Track(TrackId),
    Album(String),
    Artist(String),
}

/// Everything the account likes, by id.
#[derive(Clone, Debug, Default)]
pub struct Likes {
    pub tracks: HashSet<TrackId>,
    pub albums: HashSet<String>,
    pub artists: HashSet<String>,
}

impl Likes {
    pub fn contains(&self, what: &Likeable) -> bool {
        match what {
            Likeable::Track(id) => self.tracks.contains(id),
            Likeable::Album(id) => self.albums.contains(id),
            Likeable::Artist(id) => self.artists.contains(id),
        }
    }

    /// Record a like or unlike locally.
    pub fn set(&mut self, what: &Likeable, liked: bool) {
        fn apply<T: Eq + std::hash::Hash + Clone>(set: &mut HashSet<T>, id: &T, liked: bool) {
            if liked {
                set.insert(id.clone());
            } else {
                set.remove(id);
            }
        }
        match what {
            Likeable::Track(id) => apply(&mut self.tracks, id, liked),
            Likeable::Album(id) => apply(&mut self.albums, id, liked),
            Likeable::Artist(id) => apply(&mut self.artists, id, liked),
        }
    }
}

/// Something the listener doesn't want played: Deezer's "Don't recommend" for a
/// track or an artist.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ban {
    Track(TrackId),
    Artist(String),
}

/// A ban with what it's shown as: a track's title and artist, or an artist's name.
#[derive(Clone, Debug, PartialEq)]
pub struct BanEntry {
    pub what: Ban,
    pub title: String,
    /// The track's artist; empty for an artist.
    pub subtitle: String,
}

impl BanEntry {
    pub fn track(track: &Track) -> BanEntry {
        BanEntry { what: Ban::Track(track.id.clone()), title: track.title.clone(), subtitle: track.artist.clone() }
    }

    /// The track's main artist, if the source said who it is.
    pub fn artist_of(track: &Track) -> Option<BanEntry> {
        let artist = track.artists.first().filter(|a| !a.id.is_empty())?;
        Some(BanEntry { what: Ban::Artist(artist.id.clone()), title: artist.name.clone(), subtitle: String::new() })
    }
}

/// Everything the account has banned, the latest first.
#[derive(Clone, Debug, Default)]
pub struct Banned {
    entries: Vec<BanEntry>,
    tracks: HashSet<TrackId>,
    artists: HashSet<String>,
}

impl Banned {
    pub fn new(entries: Vec<BanEntry>) -> Banned {
        let mut banned = Banned::default();
        for entry in entries.into_iter().rev() {
            banned.set(entry, true);
        }
        banned
    }

    pub fn entries(&self) -> &[BanEntry] {
        &self.entries
    }

    pub fn contains(&self, what: &Ban) -> bool {
        match what {
            Ban::Track(id) => self.tracks.contains(id),
            Ban::Artist(id) => self.artists.contains(id),
        }
    }

    /// Ban (newest first) or lift a ban, locally.
    pub fn set(&mut self, entry: BanEntry, banned: bool) {
        self.entries.retain(|e| e.what != entry.what);
        match &entry.what {
            Ban::Track(id) if banned => self.tracks.insert(id.clone()),
            Ban::Track(id) => self.tracks.remove(id),
            Ban::Artist(id) if banned => self.artists.insert(id.clone()),
            Ban::Artist(id) => self.artists.remove(id),
        };
        if banned {
            self.entries.insert(0, entry);
        }
    }

    /// Whether `track` mustn't be played: it's banned, or its main artist is. A
    /// banned artist featured on someone else's track doesn't keep it out.
    pub fn blocks(&self, track: &Track) -> bool {
        self.tracks.contains(&track.id) || track.artists.first().is_some_and(|a| self.artists.contains(&a.id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn likes_track_toggles() {
        let mut likes = Likes::default();
        let (song, album, artist) = (Likeable::Track(TrackId::from(7)), Likeable::Album("302127".into()), Likeable::Artist("27".into()));
        assert!(!likes.contains(&song));
        likes.set(&song, true);
        likes.set(&album, true);
        likes.set(&artist, true);
        assert!(likes.contains(&song) && likes.contains(&album) && likes.contains(&artist));
        likes.set(&album, false);
        assert!(!likes.contains(&album) && likes.contains(&song));
    }

    #[test]
    fn a_ban_keeps_out_the_track_or_the_main_artists_tracks() {
        use crate::model::ArtistRef;
        let artist = |id: &str| ArtistRef { id: id.into(), name: format!("A{id}") };
        let song = |id: u64, artists: Vec<ArtistRef>| Track { artists, ..Track::test(id) };
        let (a, b) = (song(1, vec![artist("10")]), song(2, vec![artist("20"), artist("10")]));
        let mut banned = Banned::new(vec![BanEntry::artist_of(&a).unwrap(), BanEntry::track(&song(3, vec![]))]);
        assert_eq!(banned.entries()[0].title, "A10", "in the order given");
        assert!(banned.blocks(&a) && banned.blocks(&song(3, vec![])));
        assert!(!banned.blocks(&b), "only featured");
        banned.set(BanEntry::track(&b), true);
        assert!(banned.blocks(&b) && banned.entries()[0].what == Ban::Track(b.id.clone()), "newest first");
        banned.set(BanEntry::artist_of(&a).unwrap(), false);
        assert!(!banned.blocks(&a) && !banned.contains(&Ban::Artist("10".into())));
        assert_eq!(banned.entries().len(), 2);
    }
}
