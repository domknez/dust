//! Flow for the music folders: endless play picked from the library by what the
//! listener likes, plays and skips on this computer (the play history in
//! [`dust.db`](crate::db)), never leaving it.
//!
//! Plain Flow is mostly songs the listener knows and likes, then ones by the
//! artists and genres they play but rarely heard, then a few never heard at all.
//! The moods narrow that: *Favourites* (liked or played often), *Discover*
//! (never played, the listener's artists and genres first) and *Rediscover*
//! (liked or played often, but not for months). A genre is plain Flow within it.
//!
//! Left out every time: "Don't play this" songs and artists, what played in the
//! last hours, and songs mostly skipped.

use super::library::{Library, Song, artist_id, fold};
use crate::model::{Ban, Banned, GENRE_FLOW, Likes, TrackId};
use rusqlite::Connection;
use std::collections::{HashMap, HashSet};

/// The moods: (id, title). Ids are kept in the play history, so never change.
pub const MOODS: [(&str, &str); 3] = [(FAVOURITES, "Favourites"), (DISCOVER, "Discover"), (REDISCOVER, "Rediscover")];
const FAVOURITES: &str = "favourites";
const DISCOVER: &str = "discover";
const REDISCOVER: &str = "rediscover";

const HOUR: u64 = 3600;
const DAY: u64 = 24 * HOUR;
/// A play counts as heard after this many seconds unskipped.
const HEARD_SECS: u64 = 30;
/// A song played this recently is left out.
const RESTING: u64 = 12 * HOUR;
/// A song played in the last this many days counts less, the more recently.
const COOLDOWN_DAYS: f64 = 7.0;
const FAVOURITE_COOLDOWN_DAYS: f64 = 3.0;
/// Skips this recent count against a song.
const RECENT_SKIPS: u64 = 30 * DAY;
/// What Rediscover counts as not heard for a while.
const FORGOTTEN: u64 = 90 * DAY;
/// Plays that make a song a favourite.
const OFTEN: u32 = 3;
/// Plain Flow's shares (of ten): known songs, then related ones, the rest new.
const KNOWN_SHARE: usize = 5;
const RELATED_SHARE: usize = 3;

/// One song's plays on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    /// Times heard (not skipped, past the first seconds).
    pub plays: u32,
    pub skips: u32,
    /// Skips in the last [`RECENT_SKIPS`].
    pub recent_skips: u32,
    /// The last play's start, Unix seconds.
    pub last: u64,
}

/// The local files' plays, by track (file path).
pub fn heard(conn: &Connection, now: u64) -> rusqlite::Result<HashMap<String, Heard>> {
    let mut statement = conn.prepare_cached(
        "SELECT track_id, SUM(NOT skipped AND heard >= ?1), SUM(skipped), SUM(skipped AND at > ?2), MAX(at)
         FROM plays WHERE source = ?3 GROUP BY track_id",
    )?;
    let since = now.saturating_sub(RECENT_SKIPS) as i64;
    let rows = statement.query_map(rusqlite::params![HEARD_SECS as i64, since, super::ID.key], |r| {
        let count = |i: usize| -> rusqlite::Result<u32> { Ok(r.get::<_, i64>(i)?.clamp(0, u32::MAX as i64) as u32) };
        Ok((
            r.get::<_, String>(0)?,
            Heard { plays: count(1)?, skips: count(2)?, recent_skips: count(3)?, last: r.get::<_, i64>(4)?.max(0) as u64 },
        ))
    })?;
    rows.collect()
}

/// What a Flow is tuned to.
#[derive(Clone, Debug, PartialEq)]
pub enum Tuning {
    Flow,
    Favourites,
    Discover,
    Rediscover,
    /// A genre, folded.
    Genre(String),
}

impl Tuning {
    /// A mood or genre id; anything else is taken as a genre's name (the Radio
    /// before Flow kept those in saved queues).
    pub fn of(id: Option<&str>) -> Tuning {
        match id {
            None => Tuning::Flow,
            Some(FAVOURITES) => Tuning::Favourites,
            Some(DISCOVER) => Tuning::Discover,
            Some(REDISCOVER) => Tuning::Rediscover,
            Some(id) => Tuning::Genre(fold(id.strip_prefix(GENRE_FLOW).unwrap_or(id))),
        }
    }
}

/// A genre's Flow id.
pub fn genre_id(genre: &str) -> String {
    format!("{GENRE_FLOW}{}", fold(genre))
}

/// What's known of a song when picking.
#[derive(Clone)]
struct Known {
    song: usize,
    heard: Heard,
    liked: bool,
    album_liked: bool,
    /// One of its artists is liked.
    artist_liked: bool,
    /// How much the listener plays its artists and genre, -1..=1: below 0 when
    /// they're mostly skipped.
    taste: f64,
}

impl Known {
    fn favourite(&self) -> bool {
        self.liked || self.album_liked || self.heard.plays >= OFTEN
    }

    /// Liked (or by an artist liked), or played more than once.
    fn known(&self) -> bool {
        self.liked || self.album_liked || self.artist_liked || self.heard.plays >= 2
    }

    fn own(&self) -> f64 {
        3.0 * f64::from(u8::from(self.liked))
            + 1.5 * f64::from(u8::from(self.album_liked))
            + f64::from(self.heard.plays).ln_1p() / 2f64.ln()
    }

    /// The taste for it, 0..=1.
    fn liking(&self) -> f64 {
        self.taste.max(0.0)
    }

    /// Less, the more its artists and genre are skipped: 1 down to 0.
    fn disliking(&self) -> f64 {
        1.0 + self.taste.min(0.0)
    }

    fn skip_damping(&self) -> f64 {
        if self.heard.recent_skips > 0 { 0.3 } else { 1.0 }
    }

    /// Less, the more recently it played (within `days`).
    fn cooldown(&self, now: u64, days: f64) -> f64 {
        if self.heard.last == 0 {
            return 1.0;
        }
        let since = now.saturating_sub(self.heard.last) as f64 / DAY as f64;
        (since / days).min(1.0)
    }
}

/// The main artist, as bans and spreading know it.
fn main_artist(song: &Song) -> String {
    song.artists.first().map(|a| artist_id(a)).unwrap_or_default()
}

/// `count` songs for a Flow `tuning`: picked at random, weighted by the
/// listener's likes and plays, and spread so an artist doesn't play twice in a row.
#[allow(clippy::too_many_arguments)]
pub fn pick<'a>(
    lib: &'a Library,
    heard: &HashMap<String, Heard>,
    likes: &Likes,
    banned: &Banned,
    tuning: &Tuning,
    now: u64,
    count: usize,
    rng: &mut fastrand::Rng,
) -> Vec<&'a Song> {
    let (songs, resting) = known(lib, heard, likes, banned, now);
    let mut picked = match tuning {
        Tuning::Flow => flow(&songs, now, count, rng),
        Tuning::Genre(genre) => {
            let within: Vec<Known> = songs.iter().filter(|k| fold(&lib.songs[k.song].genre) == *genre).cloned().collect();
            flow(&within, now, count, rng)
        }
        Tuning::Favourites => {
            let weight = |k: &Known| k.own() * k.cooldown(now, FAVOURITE_COOLDOWN_DAYS) * k.skip_damping();
            sample(songs.iter().filter(|k| k.favourite()), weight, count, rng)
        }
        Tuning::Discover => {
            sample(songs.iter().filter(|k| k.heard.plays == 0 && k.heard.skips == 0), |k| (k.liking() + 0.2) * k.disliking(), count, rng)
        }
        Tuning::Rediscover => {
            let forgotten = |k: &&Known| {
                k.favourite() && (k.heard.last == 0 || now.saturating_sub(k.heard.last) > FORGOTTEN) && (k.heard.last > 0 || k.liked)
            };
            sample(songs.iter().filter(forgotten), |k| k.own() * k.skip_damping(), count, rng)
        }
    };
    // A mood or genre with too few songs goes on as plain Flow (rather than
    // stopping), and a library too small for a batch plays songs resting too, the
    // longest rested first.
    if picked.len() < count {
        let taken: HashSet<usize> = picked.iter().copied().collect();
        let rest: Vec<Known> = songs.iter().filter(|k| !taken.contains(&k.song)).cloned().collect();
        picked.extend(flow(&rest, now, count - picked.len(), rng));
    }
    if picked.len() < count {
        let mut resting = resting;
        resting.sort_by_key(|k| k.heard.last);
        picked.extend(resting.iter().take(count - picked.len()).map(|k| k.song));
    }
    spread(picked.into_iter().map(|i| &lib.songs[i]).collect())
}

/// The songs that may play, with what's known of them, and apart those resting
/// (played in the last hours). Banned songs and those mostly skipped are left out,
/// though the skips still count against their artists and genres.
fn known(lib: &Library, heard: &HashMap<String, Heard>, likes: &Likes, banned: &Banned, now: u64) -> (Vec<Known>, Vec<Known>) {
    let mut songs: Vec<Known> = lib
        .songs
        .iter()
        .enumerate()
        .filter_map(|(i, song)| {
            let path = song.path.to_string_lossy();
            let heard = heard.get(path.as_ref()).copied().unwrap_or_default();
            let id = TrackId::new(path.as_ref());
            if banned.contains(&Ban::Track(id.clone())) || banned.contains(&Ban::Artist(main_artist(song))) {
                return None;
            }
            Some(Known {
                song: i,
                heard,
                liked: likes.tracks.contains(&id),
                album_liked: likes.albums.contains(&song.album_key()),
                artist_liked: song.artists.iter().any(|a| likes.artists.contains(&artist_id(a))),
                taste: 0.0,
            })
        })
        .collect();

    // How much each artist and genre is played and liked.
    let mut artists: HashMap<String, f64> = HashMap::new();
    let mut genres: HashMap<String, f64> = HashMap::new();
    for k in &songs {
        let song = &lib.songs[k.song];
        let score = f64::from(k.heard.plays) + 3.0 * f64::from(u8::from(k.liked)) + 0.5 * f64::from(u8::from(k.album_liked))
            - 1.5 * f64::from(k.heard.skips);
        for artist in &song.artists {
            *artists.entry(artist_id(artist)).or_default() += score;
        }
        if !song.genre.is_empty() {
            *genres.entry(fold(&song.genre)).or_default() += score;
        }
    }
    // Played and liked up to 1, skipped down to -1.
    let scale = |map: &mut HashMap<String, f64>| {
        let top = map.values().fold(0.0f64, |a, &b| a.max(b));
        let bottom = map.values().fold(0.0f64, |a, &b| a.min(b));
        for v in map.values_mut() {
            *v = if *v > 0.0 {
                *v / top
            } else if *v < 0.0 {
                -*v / bottom
            } else {
                0.0
            };
        }
    };
    scale(&mut artists);
    scale(&mut genres);
    // An artist liked is as much to the listener's taste as any.
    for artist in &likes.artists {
        artists.insert(artist.clone(), 1.0);
    }
    for k in &mut songs {
        let song = &lib.songs[k.song];
        let artist = song.artists.iter().map(|a| artists.get(&artist_id(a)).copied().unwrap_or(0.0)).reduce(f64::max).unwrap_or(0.0);
        let genre = if song.genre.is_empty() { 0.0 } else { genres.get(&fold(&song.genre)).copied().unwrap_or(0.0) };
        k.taste = (artist + 0.5 * genre) / 1.5;
    }
    songs.retain(|k| !(k.heard.skips >= 2 && k.heard.skips > k.heard.plays));
    songs.into_iter().partition(|k| !(k.heard.last > 0 && now.saturating_sub(k.heard.last) < RESTING))
}

/// Plain Flow: songs known and liked, then related ones, then new ones; a share
/// left short is made up from the others.
fn flow(songs: &[Known], now: u64, count: usize, rng: &mut fastrand::Rng) -> Vec<usize> {
    let (known, rest): (Vec<&Known>, Vec<&Known>) = songs.iter().partition(|k| k.known());
    let (related, new): (Vec<&Known>, Vec<&Known>) = rest.into_iter().partition(|k| k.liking() > 0.0);
    let known_count = count * KNOWN_SHARE / 10;
    let mut picked = sample(
        known.iter().copied(),
        |k| (k.own() + 2.0 * k.liking()) * k.disliking().max(0.2) * k.cooldown(now, COOLDOWN_DAYS) * k.skip_damping(),
        known_count,
        rng,
    );
    // Known songs too few: related ones make up for them before new ones.
    let related_count = count * (KNOWN_SHARE + RELATED_SHARE) / 10 - picked.len();
    picked.extend(sample(
        related.iter().copied(),
        |k| (0.1 + k.liking()) * k.cooldown(now, COOLDOWN_DAYS) * k.skip_damping(),
        related_count,
        rng,
    ));
    let new_count = count - picked.len();
    picked.extend(sample(new.iter().copied(), |k| k.skip_damping() * k.disliking(), new_count, rng));
    if picked.len() < count {
        let taken: HashSet<usize> = picked.iter().copied().collect();
        let mut left: Vec<usize> = songs.iter().map(|k| k.song).filter(|i| !taken.contains(i)).collect();
        rng.shuffle(&mut left);
        picked.extend(left.into_iter().take(count - picked.len()));
    }
    rng.shuffle(&mut picked);
    picked
}

/// Up to `count` of `songs`, at random, each as likely as its weight (none with
/// none): weighted sampling without replacement (Efraimidis–Spirakis).
fn sample<'k>(songs: impl Iterator<Item = &'k Known>, weight: impl Fn(&Known) -> f64, count: usize, rng: &mut fastrand::Rng) -> Vec<usize> {
    let mut keyed: Vec<(f64, usize)> = songs
        .filter_map(|k| {
            let w = weight(k);
            // ln(u) / w: the largest are the picks (u^(1/w), without underflow).
            (w > 0.0 && w.is_finite()).then(|| (rng.f64().max(f64::MIN_POSITIVE).ln() / w, k.song))
        })
        .collect();
    keyed.sort_by(|a, b| b.0.total_cmp(&a.0));
    keyed.into_iter().take(count).map(|(_, i)| i).collect()
}

/// The same songs, reordered so an artist doesn't play twice in a row where
/// another can come between.
fn spread(mut songs: Vec<&Song>) -> Vec<&Song> {
    let mut left: HashMap<String, usize> = HashMap::new();
    for song in &songs {
        *left.entry(main_artist(song)).or_default() += 1;
    }
    let mut out: Vec<&Song> = Vec::with_capacity(songs.len());
    let mut last: Option<String> = None;
    while !songs.is_empty() {
        // The first song by someone else, unless that would leave an artist with
        // too many songs to keep apart: then the one with the most left.
        let fits = |artist: &str| {
            let rest = songs.len() - 1;
            left.iter().all(|(a, &n)| {
                let n = if a == artist { n - 1 } else { n };
                if a == artist { n <= rest - n } else { n <= rest - n + 1 }
            })
        };
        let others = || songs.iter().enumerate().filter(|(_, s)| last.as_deref() != Some(main_artist(s).as_str()));
        let next = others()
            .find(|(_, s)| fits(&main_artist(s)))
            .or_else(|| others().max_by_key(|(i, s)| (left[&main_artist(s)], std::cmp::Reverse(*i))))
            .map_or(0, |(i, _)| i);
        let song = songs.remove(next);
        let artist = main_artist(song);
        *left.get_mut(&artist).expect("counted") -= 1;
        last = Some(artist);
        out.push(song);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::library::testing::song;
    use super::*;
    use crate::model::BanEntry;

    const NOW: u64 = 1_800_000_000;

    /// Ten artists of ten songs each; artists 0–4 play rock, the rest jazz.
    fn library() -> Library {
        let songs = (0..10)
            .flat_map(|a| {
                (0..10).map(move |n| Song {
                    genre: if a < 5 { "Rock".into() } else { "Jazz".into() },
                    ..song(&format!("/m/{a}/{n}.flac"), &format!("S{a}-{n}"), &format!("Artist {a}"), &format!("Album {a}"), n)
                })
            })
            .collect();
        Library::new(songs, Vec::new(), 0)
    }

    fn path(a: u32, n: u32) -> String {
        format!("/m/{a}/{n}.flac")
    }

    fn picks(lib: &Library, heard: &HashMap<String, Heard>, likes: &Likes, banned: &Banned, tuning: &Tuning, seed: u64) -> Vec<String> {
        picks_of(50, lib, heard, likes, banned, tuning, seed)
    }

    fn picks_of(
        count: usize,
        lib: &Library,
        heard: &HashMap<String, Heard>,
        likes: &Likes,
        banned: &Banned,
        tuning: &Tuning,
        seed: u64,
    ) -> Vec<String> {
        pick(lib, heard, likes, banned, tuning, NOW, count, &mut fastrand::Rng::with_seed(seed))
            .into_iter()
            .map(|s| s.path.to_string_lossy().into_owned())
            .collect()
    }

    fn played(plays: u32, days_ago: u64) -> Heard {
        Heard { plays, skips: 0, recent_skips: 0, last: NOW - days_ago * DAY }
    }

    #[test]
    fn with_nothing_known_it_is_the_whole_library_at_random() {
        let lib = library();
        let got = picks(&lib, &HashMap::new(), &Likes::default(), &Banned::default(), &Tuning::Flow, 1);
        assert_eq!(got.len(), 50);
        let mut unique = got.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), 50, "no song twice");
    }

    #[test]
    fn bans_recent_plays_and_skipped_songs_are_left_out() {
        let lib = library();
        let mut heard = HashMap::new();
        heard.insert(path(1, 0), Heard { last: NOW - HOUR, ..played(5, 0) });
        heard.insert(path(1, 1), Heard { plays: 0, skips: 2, recent_skips: 2, last: NOW - 3 * DAY });
        let banned = Banned::new(vec![
            BanEntry { what: Ban::Artist("artist 2".into()), title: "Artist 2".into(), subtitle: String::new() },
            BanEntry { what: Ban::Track(TrackId::new(path(3, 3))), title: "S3-3".into(), subtitle: "Artist 3".into() },
        ]);
        for seed in 0..20 {
            for tuning in [Tuning::Flow, Tuning::Favourites, Tuning::Discover, Tuning::Rediscover] {
                let got = picks(&lib, &heard, &Likes::default(), &banned, &tuning, seed);
                assert!(!got.iter().any(|p| p.starts_with("/m/2/")), "banned artist");
                assert!(!got.contains(&path(3, 3)), "banned song");
                assert!(!got.contains(&path(1, 0)), "played an hour ago");
                assert!(!got.contains(&path(1, 1)), "mostly skipped");
            }
        }
    }

    #[test]
    fn favourites_are_liked_or_often_played() {
        let lib = library();
        let mut heard = HashMap::new();
        heard.insert(path(4, 4), played(OFTEN, 20));
        heard.insert(path(4, 5), played(1, 20));
        let mut likes = Likes::default();
        likes.tracks.insert(TrackId::new(path(6, 0)));
        likes.albums.insert(lib.songs.iter().find(|s| s.path.to_string_lossy() == path(7, 0)).unwrap().album_key());
        let mut want = vec![path(4, 4), path(6, 0)];
        want.extend((0..10).map(|n| path(7, n)));
        want.sort();
        let mut got = picks_of(want.len(), &lib, &heard, &likes, &Banned::default(), &Tuning::Favourites, 3);
        got.sort();
        assert_eq!(got, want);
        // Too few for a batch: plain Flow goes on after them.
        let got = picks(&lib, &heard, &likes, &Banned::default(), &Tuning::Favourites, 3);
        assert_eq!(got.len(), 50);
        assert!(want.iter().all(|p| got.contains(p)));
    }

    #[test]
    fn discover_is_never_played_songs_with_the_listeners_artists_first() {
        let lib = library();
        let mut heard = HashMap::new();
        for n in 0..5 {
            heard.insert(path(8, n), played(4, 30));
        }
        // Artist 8's five unplayed songs are almost always among the picks.
        let mut picked = 0;
        for seed in 0..40 {
            let got = picks(&lib, &heard, &Likes::default(), &Banned::default(), &Tuning::Discover, seed);
            assert!(got.iter().all(|p| !heard.contains_key(p)), "only never played");
            picked += got.iter().filter(|p| p.starts_with("/m/8/")).count();
        }
        assert!(picked >= 40 * 4, "{picked}");
    }

    #[test]
    fn rediscover_is_favourites_not_heard_for_months() {
        let lib = library();
        let mut heard = HashMap::new();
        heard.insert(path(0, 0), played(5, 200));
        heard.insert(path(0, 1), played(5, 10));
        heard.insert(path(0, 2), played(1, 200));
        let mut likes = Likes::default();
        likes.tracks.insert(TrackId::new(path(5, 5)));
        let mut got = picks_of(2, &lib, &heard, &likes, &Banned::default(), &Tuning::Rediscover, 1);
        got.sort();
        assert_eq!(got, vec![path(0, 0), path(5, 5)], "liked and never played here counts too");
    }

    #[test]
    fn flow_leans_on_what_is_liked_and_played() {
        let lib = library();
        let mut heard = HashMap::new();
        for n in 0..10 {
            heard.insert(path(9, n), played(6, 30));
        }
        let mut likes = Likes::default();
        likes.artists.insert("artist 0".into());
        let got = picks(&lib, &heard, &likes, &Banned::default(), &Tuning::Flow, 7);
        let of = |a: u32| got.iter().filter(|p| p.starts_with(&format!("/m/{a}/"))).count();
        assert_eq!(of(9), 10, "all of the much-played artist");
        assert_eq!(of(0), 10, "and of the liked artist");
    }

    #[test]
    fn a_genre_is_flow_within_it_by_id_or_old_name() {
        let lib = library();
        for id in [genre_id("Jazz"), "Jazz".to_string()] {
            let got = picks(&lib, &HashMap::new(), &Likes::default(), &Banned::default(), &Tuning::of(Some(&id)), 2);
            assert_eq!(got.len(), 50);
            assert!(got.iter().all(|p| p[3..4].parse::<u32>().unwrap() >= 5), "{id}");
        }
        assert_eq!(Tuning::of(None), Tuning::Flow);
        assert_eq!(Tuning::of(Some("discover")), Tuning::Discover);
    }

    #[test]
    fn an_artist_does_not_play_twice_in_a_row_when_another_can_come_between() {
        let lib = library();
        for seed in 0..20 {
            let got = picks(&lib, &HashMap::new(), &Likes::default(), &Banned::default(), &Tuning::Flow, seed);
            assert!(got.windows(2).all(|w| w[0][..4] != w[1][..4]), "{got:?}");
        }
    }

    #[test]
    fn a_small_library_plays_songs_resting_the_longest_rested_first() {
        let lib = Library::new((0..4).map(|n| song(&format!("/s/{n}.flac"), "S", &format!("A{n}"), "X", n)).collect(), Vec::new(), 0);
        let mut heard = HashMap::new();
        heard.insert("/s/0.flac".to_string(), Heard { last: NOW - 3 * HOUR, ..played(1, 0) });
        heard.insert("/s/1.flac".to_string(), Heard { last: NOW - HOUR, ..played(1, 0) });
        let got = picks_of(3, &lib, &heard, &Likes::default(), &Banned::default(), &Tuning::Flow, 1);
        let mut sorted = got.clone();
        sorted.sort();
        assert_eq!(sorted, vec!["/s/0.flac", "/s/2.flac", "/s/3.flac"], "the one played an hour ago waits");
    }

    #[test]
    fn skips_of_songs_left_out_still_count_against_their_artist() {
        let lib = library();
        let mut heard = HashMap::new();
        for n in 0..5 {
            heard.insert(path(3, n), Heard { plays: 0, skips: 4, recent_skips: 4, last: NOW - 2 * DAY });
            heard.insert(path(6, n), played(2, 20));
        }
        let mut skipped_artist = 0;
        for seed in 0..20 {
            skipped_artist += picks(&lib, &heard, &Likes::default(), &Banned::default(), &Tuning::Discover, seed)
                .iter()
                .filter(|p| p.starts_with("/m/3/"))
                .count();
        }
        assert!(skipped_artist < 20 * 2, "{skipped_artist}");
    }

    #[test]
    fn an_artist_with_most_of_the_songs_is_kept_apart_to_the_end() {
        let songs: Vec<Song> = (0..6)
            .map(|n| song(&format!("/a/{n}"), "A", "A", "A", n))
            .chain((0..5).map(|n| song(&format!("/b/{n}"), "B", &format!("B{n}"), "B", n)))
            .collect();
        let order: Vec<String> = spread(songs.iter().collect()).iter().map(|s| main_artist(s)).collect();
        assert_eq!(order.len(), 11);
        assert!(order.windows(2).all(|w| w[0] != w[1]), "{order:?}");
        assert_eq!(order[0], "a", "it has to start");
    }

    #[test]
    fn plays_are_counted_from_the_database() {
        let db = crate::db::Db::memory();
        db.with(|c| {
            let insert = |at: u64, heard: u64, skipped: bool| {
                c.execute(
                    "INSERT INTO plays (at, source, track_id, album_id, heard, skipped, track) VALUES (?1, 'local', '/a.flac', 'x', ?2, ?3, '{}')",
                    rusqlite::params![at as i64, heard as i64, skipped],
                )
                .unwrap();
            };
            insert(NOW - 100 * DAY, 200, false);
            insert(NOW - 50 * DAY, 10, true);
            insert(NOW - 2 * DAY, 5, true);
            insert(NOW - DAY, 180, false);
            insert(NOW - DAY + 1, 3, false);
            c.execute("INSERT INTO plays (at, source, track_id, album_id, heard, skipped, track) VALUES (1, 'deezer', '/a.flac', 'x', 200, 0, '{}')", [])
                .unwrap();
        });
        let heard = db.with(|c| super::heard(c, NOW)).unwrap();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard["/a.flac"], Heard { plays: 2, skips: 2, recent_skips: 1, last: NOW - DAY + 1 });
    }
}
