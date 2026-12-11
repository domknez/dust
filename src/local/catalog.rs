//! Browsing the music folders: home shelves, albums, artists, search, Flow and
//! mixes, all from the library in memory.

use super::Local;
use super::flow::{self, Tuning};
use super::library::{Album, Library, Song, fold};
use crate::model::{
    AlbumInfo, ArtistPage, ArtistRef, Ban, FileSong, Item, ItemKind, Origin, ReleaseInfo, ReleaseKind, SearchResults, Section, Track,
    TrackId,
};

/// Cards per home shelf.
const SHELF: usize = 20;
/// Songs in a Flow batch or mix.
const MIX: usize = 50;
/// Popular-track stand-ins on an artist page: from their newest albums.
const TOP_SONGS: usize = 10;
/// Genres offered on the Flow panel, the ones with the most songs first; a
/// genre needs `FLOW_MIN_SONGS` songs to be one.
const FLOW_GENRES: usize = 12;
const FLOW_MIN_SONGS: usize = 10;
/// Search results of each kind.
const FOUND_SONGS: usize = 100;
const FOUND_CARDS: usize = 40;

pub fn track(lib: &Library, song: &Song) -> Track {
    Track {
        id: TrackId::new(song.path.to_string_lossy()),
        title: song.title.clone(),
        artist: song.artists.join(", "),
        artists: song.artists.iter().map(|name| ArtistRef { id: super::library::artist_id(name), name: name.clone() }).collect(),
        album: song.album.clone(),
        album_id: song.album_key(),
        duration: song.duration,
        art: lib.art(song),
        available: true,
        available_from: String::new(),
        gain: song.gain,
        guest: None,
        origin: Origin::File(FileSong { suffix: song.suffix() }),
    }
}

fn release(album: &Album) -> ReleaseInfo {
    let kind = if album.compilation { ReleaseKind::Compilation } else { ReleaseKind::Album };
    ReleaseInfo::new(kind, &if album.year > 0 { format!("{:04}", album.year) } else { String::new() })
}

/// An album's card, `subtitle` under its title.
fn album_card(lib: &Library, album: &Album, subtitle: String) -> Item {
    Item {
        kind: ItemKind::Album,
        id: album.id.clone(),
        title: album.title.clone(),
        subtitle,
        picture: album.songs.first().and_then(|&i| lib.art(&lib.songs[i])),
        release: None,
    }
}

fn album_cards<'a>(lib: &'a Library, albums: impl Iterator<Item = &'a Album>) -> Vec<Item> {
    albums.map(|a| album_card(lib, a, a.artist.clone())).collect()
}

fn artist_card(lib: &Library, artist: &super::library::Artist) -> Item {
    let albums = artist.albums.len();
    // Their newest album's cover stands for them.
    let newest = artist.albums.iter().chain(&artist.appears_on).map(|&a| &lib.albums[a]).max_by_key(|a| a.year);
    Item {
        kind: ItemKind::Artist,
        id: artist.id.clone(),
        title: artist.name.clone(),
        subtitle: match albums {
            0 => String::new(),
            1 => "1 album".into(),
            n => format!("{n} albums"),
        },
        picture: newest.and_then(|a| a.songs.first()).and_then(|&i| lib.art(&lib.songs[i])),
        release: None,
    }
}

impl Local {
    /// Home: the Flow panel with its moods and the library's genres, then albums added
    /// lately and some at random.
    pub fn home(&self) -> Vec<Section> {
        let lib = self.library();
        let mut recent: Vec<&Album> = lib.albums.iter().collect();
        recent.sort_by_key(|a| std::cmp::Reverse(a.added));
        let mut random: Vec<&Album> = lib.albums.iter().collect();
        fastrand::shuffle(&mut random);
        [
            Section::new("Flow", flow_moods(&lib)),
            Section::new("Recently added", album_cards(&lib, recent.into_iter().take(SHELF))),
            Section::new("Random albums", album_cards(&lib, random.into_iter().take(SHELF))),
        ]
        .into_iter()
        .filter(|s| !s.items.is_empty())
        .collect()
    }

    pub fn album_page(&self, id: &str) -> Option<(Vec<Track>, AlbumInfo)> {
        let lib = self.library();
        let album = lib.album(id)?;
        let tracks = lib.album_songs(album).map(|s| track(&lib, s)).collect();
        // The artist's other albums, with just the year under each.
        let more = lib
            .artist(&super::library::artist_id(&album.artist))
            .map(|artist| {
                artist
                    .albums
                    .iter()
                    .map(|&a| &lib.albums[a])
                    .filter(|a| a.id != album.id)
                    .map(|a| album_card(&lib, a, release(a).year.unwrap_or_default()))
                    .collect()
            })
            .unwrap_or_default();
        let year = if album.year > 0 { album.year.to_string() } else { String::new() };
        Some((tracks, AlbumInfo { year, label: String::new(), kind: release(album).kind.label().into(), more }))
    }

    /// Artist page: tracks from their newest albums, their discography, and
    /// the albums they're on.
    pub fn artist(&self, id: &str) -> Option<ArtistPage> {
        let lib = self.library();
        let artist = lib.artist(id)?;
        let releases = artist.albums.iter().map(|&a| {
            let album = &lib.albums[a];
            let info = release(album);
            let date = info.year.clone().unwrap_or_default();
            (date, Item { release: Some(info.clone()), ..album_card(&lib, album, info.subtitle()) })
        });
        let mut sections = crate::model::discography(releases.collect());
        let appears = album_cards(&lib, artist.appears_on.iter().map(|&a| &lib.albums[a]));
        if !appears.is_empty() {
            sections.push(Section::new("Appears on", appears));
        }
        let card = artist_card(&lib, artist);
        Some(ArtistPage { name: artist.name.clone(), picture: card.picture, fans: 0, top: top_songs(&lib, artist), sections })
    }

    pub fn artist_top(&self, id: &str) -> Vec<Track> {
        let lib = self.library();
        lib.artist(id).map(|a| top_songs(&lib, a)).unwrap_or_default()
    }

    /// Every artist with albums of their own, A–Z.
    pub fn artists(&self) -> Vec<Item> {
        let lib = self.library();
        lib.artists.iter().filter(|a| !a.albums.is_empty()).map(|a| artist_card(&lib, a)).collect()
    }

    /// Every album, A–Z by title.
    pub fn albums(&self) -> Vec<Item> {
        let lib = self.library();
        let mut albums: Vec<&Album> = lib.albums.iter().collect();
        albums.sort_by_cached_key(|a| fold(&a.title));
        album_cards(&lib, albums.into_iter())
    }

    /// Songs, artists and albums whose names hold every word of `query`, case
    /// and accents aside.
    pub fn search(&self, query: &str) -> SearchResults {
        let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
        if words.is_empty() {
            return SearchResults::default();
        }
        let matches = |text: &str| words.iter().all(|w| text.contains(w.as_str()));
        let lib = self.library();
        let tracks = lib
            .songs
            .iter()
            .filter(|s| matches(&fold(&format!("{} {} {}", s.title, s.artists.join(" "), s.album))))
            .take(FOUND_SONGS)
            .map(|s| track(&lib, s))
            .collect();
        let artists: Vec<Item> = lib.artists.iter().filter(|a| matches(&a.id)).take(FOUND_CARDS).map(|a| artist_card(&lib, a)).collect();
        let albums =
            album_cards(&lib, lib.albums.iter().filter(|a| matches(&fold(&format!("{} {}", a.title, a.artist)))).take(FOUND_CARDS));
        let sections = [("Artists", artists), ("Albums", albums)]
            .into_iter()
            .filter(|(_, items)| !items.is_empty())
            .map(|(title, items)| Section::new(title, items))
            .collect();
        SearchResults { tracks, sections }
    }

    /// The next batch of Flow, tuned to a mood or genre (see [`flow`]).
    pub fn flow(&self, tuning: Option<&str>) -> Vec<Track> {
        let lib = self.library();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let heard = self.heard(now);
        // Copies, so liking and banning don't wait while the library is gone through.
        let (likes, banned) = (self.likes().clone(), self.banned().clone());
        let picked = flow::pick(&lib, &heard, &likes, &banned, &Tuning::of(tuning), now, MIX, &mut fastrand::Rng::new());
        picked.into_iter().map(|s| track(&lib, s)).collect()
    }

    /// An artist's songs and ones of their genres, shuffled; "Don't play this"
    /// songs and artists left out (a banned artist's mix is only the others').
    pub fn artist_mix(&self, id: &str) -> Vec<Track> {
        let lib = self.library();
        let Some(artist) = lib.artist(id) else { return Vec::new() };
        let banned = self.banned().clone();
        let song_banned = |s: &Song| banned.contains(&Ban::Track(TrackId::new(s.path.to_string_lossy())));
        let artist_banned = |s: &Song| s.artists.first().is_some_and(|a| banned.contains(&Ban::Artist(super::library::artist_id(a))));
        let theirs = |s: &&Song| s.artists.iter().any(|a| super::library::artist_id(a) == artist.id);
        let all_theirs: Vec<&Song> = lib.songs.iter().filter(theirs).collect();
        let genres: Vec<String> = all_theirs.iter().map(|s| fold(&s.genre)).filter(|g| !g.is_empty()).collect();
        let mut own: Vec<&Song> = all_theirs.into_iter().filter(|s| !song_banned(s) && !artist_banned(s)).collect();
        let mut like: Vec<&Song> =
            lib.songs.iter().filter(|s| !theirs(s) && genres.contains(&fold(&s.genre)) && !song_banned(s) && !artist_banned(s)).collect();
        fastrand::shuffle(&mut own);
        fastrand::shuffle(&mut like);
        // About half theirs, then the others, mixed.
        let half = MIX / 2;
        let mut mix: Vec<&Song> = own.iter().take(half).chain(like.iter().take(MIX - own.len().min(half))).copied().collect();
        fastrand::shuffle(&mut mix);
        mix.into_iter().map(|s| track(&lib, s)).collect()
    }

    /// The tracks of these files that are in the library, in this order.
    pub fn tracks(&self, ids: &[TrackId]) -> Vec<Track> {
        let lib = self.library();
        ids.iter().filter_map(|id| lib.song(id.as_str())).map(|s| track(&lib, s)).collect()
    }
}

/// The songs of an artist's newest albums.
fn top_songs(lib: &Library, artist: &super::library::Artist) -> Vec<Track> {
    let mut albums: Vec<&Album> = artist.albums.iter().map(|&a| &lib.albums[a]).collect();
    albums.sort_by_key(|a| std::cmp::Reverse(a.year));
    albums.into_iter().flat_map(|a| lib.album_songs(a)).take(TOP_SONGS).map(|s| track(lib, s)).collect()
}

/// The Flow panel's moods, then the biggest genres (each card's id is its
/// [`Tuning`]); none for an empty library.
fn flow_moods(lib: &Library) -> Vec<Item> {
    if lib.songs.is_empty() {
        return Vec::new();
    }
    let mut counts: std::collections::HashMap<String, (String, usize)> = std::collections::HashMap::new();
    for song in lib.songs.iter().filter(|s| !s.genre.is_empty()) {
        counts.entry(fold(&song.genre)).or_insert_with(|| (song.genre.clone(), 0)).1 += 1;
    }
    let mut genres: Vec<(String, usize)> = counts.into_values().filter(|(_, n)| *n >= FLOW_MIN_SONGS).collect();
    genres.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mood = |id: String, title: &str| Item {
        kind: ItemKind::Flow { mood: Some(id.clone()) },
        id,
        title: title.into(),
        subtitle: String::new(),
        picture: None,
        release: None,
    };
    flow::MOODS
        .iter()
        .map(|(id, title)| mood(id.to_string(), title))
        .chain(genres.iter().take(FLOW_GENRES).map(|(name, _)| mood(flow::genre_id(name), name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::library::testing::song;
    use super::super::library::{Library, album_id};
    use super::*;

    fn local() -> Local {
        let mut songs = vec![
            song("/m/bjork/homogenic/1.flac", "Hunter", "Björk", "Homogenic", 1),
            song("/m/bjork/homogenic/2.flac", "Jóga", "Björk", "Homogenic", 2),
            Song { year: 2001, ..song("/m/bjork/vespertine/1.flac", "Hidden Place", "Björk", "Vespertine", 1) },
            Song { artists: vec!["Thom".into(), "Björk".into()], ..song("/m/va/x/1.mp3", "Duet", "Various", "Hits", 1) },
        ];
        // Eleven jazz songs make a station; three of ambient don't.
        songs.extend((0..11).map(|i| Song { genre: "Jazz".into(), ..song(&format!("/m/j/{i}.mp3"), "J", "Jazzer", "Jazz", i) }));
        songs.extend((0..3).map(|i| Song { genre: "Ambient".into(), ..song(&format!("/m/a/{i}.mp3"), "A", "Amb", "Amb", i) }));
        Local::of(Library::new(songs, Vec::new(), 0), Vec::new())
    }

    #[test]
    fn tracks_are_files_with_their_tags() {
        let t = local().tracks(&[TrackId::new("/m/bjork/homogenic/2.flac"), TrackId::new("/gone.mp3")]);
        assert_eq!(t.len(), 1, "files not in the library are left out");
        assert_eq!(
            (t[0].title.as_str(), t[0].artist.as_str(), t[0].album_id.as_str()),
            ("Jóga", "Björk", album_id("Björk", "Homogenic").as_str())
        );
        assert_eq!(t[0].origin, Origin::File(FileSong { suffix: "flac".into() }));
        assert_eq!(t[0].art.as_ref().unwrap().as_str(), "embedded:/m/bjork/homogenic/1.flac", "the album's first file has its picture");
    }

    #[test]
    fn search_ignores_case_and_accents() {
        let found = local().search("bjork JOGA");
        assert_eq!(found.tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), vec!["Jóga"]);
        let found = local().search("björk");
        assert_eq!(found.tracks.len(), 4, "her own songs and the duet");
        assert_eq!(found.sections[0].title, "Artists");
        assert!(local().search("  ").tracks.is_empty());
    }

    #[test]
    fn home_has_flow_with_moods_and_genres_then_shelves() {
        let home = local().home();
        let titles: Vec<&str> = home.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, vec!["Flow", "Recently added", "Random albums"]);
        let moods: Vec<(&str, &str)> = home[0].items.iter().map(|i| (i.kind.tuning().unwrap(), i.title.as_str())).collect();
        assert_eq!(
            moods,
            vec![("favourites", "Favourites"), ("discover", "Discover"), ("rediscover", "Rediscover"), ("genre-jazz", "Jazz")],
            "a genre needs ten songs"
        );
        for id in ["genre-jazz", "Jazz"] {
            // "Jazz": as the Radio before Flow saved it. Its eleven songs, then the rest.
            let flow = local().flow(Some(id));
            assert_eq!((flow.len(), flow.iter().filter(|t| t.artist == "Jazzer").count()), (18, 11), "{id}");
        }
        assert_eq!(local().flow(None).len(), 18);
        assert!(Local::of(Library::default(), Vec::new()).home().is_empty());
    }

    #[test]
    fn artist_pages_have_their_albums_and_others_they_are_on() {
        let page = local().artist("bjork").unwrap();
        assert_eq!(page.name, "Björk");
        let sections: Vec<(&str, usize)> = page.sections.iter().map(|s| (s.title.as_str(), s.items.len())).collect();
        assert_eq!(sections, vec![("Albums", 2), ("Appears on", 1)]);
        assert_eq!(page.sections[0].items[0].title, "Vespertine", "newest first");
        assert_eq!(page.top[0].title, "Hidden Place", "from the newest album");
        let (tracks, info) = local().album_page(&album_id("björk", "homogenic")).unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!((info.year.as_str(), info.more.len()), ("2000", 1));
        assert!(local().artist_mix("bjork").iter().all(|t| t.artist.contains("Björk")), "no other songs of her genre");
    }
}
