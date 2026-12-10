//! Models from the Subsonic API's JSON (`f=json`). Servers differ in which optional
//! fields they fill, so everything falls back to the classic Subsonic fields.

use super::api;
use crate::model::{
    Art, ArtistRef, Item, ItemKind, LyricLine, Lyrics, Origin, Playlist, PlaylistId, REFERENCE_ABOVE_REPLAYGAIN, ReleaseInfo, ReleaseKind,
    Result, Section, ServerSong, Track, TrackId,
};
use serde_json::Value;

/// The `subsonic-response` object of a reply, or the server's error.
pub fn response(mut body: Value) -> Result<Value> {
    let r = body.get_mut("subsonic-response").map(Value::take).ok_or_else(|| api("not a Subsonic server"))?;
    if r["status"] == "ok" {
        return Ok(r);
    }
    let message = text(&r["error"]["message"]);
    Err(api(if message.is_empty() { format!("server error {}", r["error"]["code"]) } else { message }))
}

pub use crate::source::json::text;
use crate::source::json::{decimal, number};

/// The entries under `key`, which servers send as a list (or, with one entry, an
/// object).
pub fn list<'a>(v: &'a Value, key: &str) -> Vec<&'a Value> {
    match &v[key] {
        Value::Array(a) => a.iter().collect(),
        Value::Null => Vec::new(),
        one => vec![one],
    }
}

/// The picture of a song, album, artist or playlist: its cover art id.
pub fn cover(v: &Value) -> Option<Art> {
    Art::new(text(&v["coverArt"]))
}

/// The artists credited on a song or album: OpenSubsonic's list, else the single
/// classic artist.
fn artists(v: &Value) -> Vec<ArtistRef> {
    let listed: Vec<ArtistRef> = list(v, "artists")
        .into_iter()
        .filter_map(|a| Some(ArtistRef { id: Some(text(&a["id"])).filter(|i| !i.is_empty())?, name: text(&a["name"]) }))
        .collect();
    if !listed.is_empty() {
        return listed;
    }
    let (id, name) = (text(&v["artistId"]), text(&v["artist"]));
    if id.is_empty() { Vec::new() } else { vec![ArtistRef { id, name }] }
}

pub fn song(v: &Value) -> Option<Track> {
    let id = text(&v["id"]);
    if id.is_empty() || v["isDir"] == true {
        return None;
    }
    let artists = artists(v);
    let artist = Some(text(&v["displayArtist"]))
        .filter(|a| !a.is_empty())
        .or_else(|| Some(text(&v["artist"])).filter(|a| !a.is_empty()))
        .unwrap_or_else(|| artists.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "));
    Some(Track {
        id: TrackId::new(id),
        title: text(&v["title"]),
        artist,
        artists,
        album: text(&v["album"]),
        album_id: text(&v["albumId"]),
        duration: number(&v["duration"]) as u32,
        art: cover(v),
        available: true,
        available_from: String::new(),
        gain: gain(&v["replayGain"]),
        guest: None,
        origin: Origin::Server(ServerSong { suffix: text(&v["suffix"]).to_lowercase() }),
    })
}

/// The turn a song's OpenSubsonic `replayGain` asks for (Navidrome reads it from
/// the file's tags; 0 is what some servers say for none). Up only as far as its
/// `trackPeak` (1 is full scale) leaves room; not at all without one.
fn gain(replay_gain: &Value) -> Option<f32> {
    let gain = decimal(&replay_gain["trackGain"]).filter(|g| *g != 0.0)? as f32 + REFERENCE_ABOVE_REPLAYGAIN;
    let room = decimal(&replay_gain["trackPeak"]).filter(|p| *p > 0.0).map_or(0.0, |peak| -20.0 * peak.log10() as f32);
    Some(gain.min(room.max(0.0)))
}

pub fn songs(values: Vec<&Value>) -> Vec<Track> {
    values.into_iter().filter_map(song).collect()
}

/// An album card; `subtitle` says what's under the title (the artist, or the year
/// and kind on an artist's page).
pub fn album_item(v: &Value, subtitle: String) -> Option<Item> {
    let id = text(&v["id"]);
    (!id.is_empty()).then(|| Item {
        kind: ItemKind::Album,
        id,
        title: Some(text(&v["name"])).filter(|n| !n.is_empty()).unwrap_or_else(|| text(&v["title"])),
        subtitle,
        picture: cover(v),
        release: None,
    })
}

/// Album cards with the artist underneath.
pub fn albums(values: Vec<&Value>) -> Vec<Item> {
    values.into_iter().filter_map(|v| album_item(v, album_artist(v))).collect()
}

fn album_artist(v: &Value) -> String {
    Some(text(&v["displayArtist"])).filter(|a| !a.is_empty()).unwrap_or_else(|| text(&v["artist"]))
}

pub fn artist_item(v: &Value) -> Option<Item> {
    let id = text(&v["id"]);
    let albums = number(&v["albumCount"]);
    (!id.is_empty()).then(|| Item {
        kind: ItemKind::Artist,
        id,
        title: text(&v["name"]),
        subtitle: match albums {
            0 => String::new(),
            1 => "1 album".into(),
            n => format!("{n} albums"),
        },
        picture: cover(v),
        release: None,
    })
}

pub fn artists_items(values: Vec<&Value>) -> Vec<Item> {
    values.into_iter().filter_map(artist_item).collect()
}

/// The playlists of `getPlaylists`.
pub fn playlists(v: &Value, user: &str) -> Vec<Playlist> {
    list(&v["playlists"], "playlist").into_iter().filter_map(|p| playlist(p, user)).collect()
}

pub fn playlist(v: &Value, user: &str) -> Option<Playlist> {
    let id = text(&v["id"]);
    if id.is_empty() {
        return None;
    }
    let owner = text(&v["owner"]);
    Some(Playlist {
        id: PlaylistId::new(id),
        title: text(&v["name"]),
        count: number(&v["songCount"]) as u32,
        owned: owner.is_empty() || owner == user,
        private: v["public"] != true,
        picture: cover(v),
    })
}

/// What kind of release an album is: OpenSubsonic's release types, else whether
/// it's a compilation.
pub fn release_kind(v: &Value) -> ReleaseKind {
    let types: Vec<String> = list(v, "releaseTypes").into_iter().map(|t| text(t).to_lowercase()).collect();
    let has = |t: &str| types.iter().any(|x| x == t);
    if has("live") {
        ReleaseKind::Live
    } else if has("compilation") || v["isCompilation"] == true {
        ReleaseKind::Compilation
    } else if has("single") {
        ReleaseKind::Single
    } else if has("ep") {
        ReleaseKind::Ep
    } else {
        ReleaseKind::Album
    }
}

/// An artist's albums grouped like Deezer's discography, newest first.
pub fn discography(artist: &Value) -> Vec<Section> {
    let releases = list(artist, "album").into_iter().filter_map(|v| {
        let year = number(&v["year"]);
        // Zero-padded, so years sort as text the way dates do.
        let date = if year > 0 { format!("{year:04}") } else { String::new() };
        let release = ReleaseInfo::new(release_kind(v), &date);
        let item = album_item(v, release.subtitle())?;
        Some((date, Item { release: Some(release), ..item }))
    });
    crate::model::discography(releases.collect())
}

/// Lyrics from OpenSubsonic's `getLyricsBySongId`: synced ones when there are any.
pub fn structured_lyrics(r: &Value) -> Option<Lyrics> {
    let all = list(&r["lyricsList"], "structuredLyrics");
    let best = all.iter().find(|l| l["synced"] == true).or_else(|| all.first())?;
    // OpenSubsonic: a positive offset shows the lines sooner.
    let offset = best["offset"].as_i64().unwrap_or(0);
    let at = |ms: i64| u32::try_from(ms.saturating_sub(offset).max(0)).unwrap_or(u32::MAX);
    let lines: Vec<(Option<u32>, String)> =
        list(best, "line").into_iter().map(|l| (l["start"].as_i64().map(at), text(&l["value"]))).collect();
    let synced = if best["synced"] == true {
        lines.iter().filter_map(|(at, line)| Some(LyricLine { at_ms: (*at)?, text: line.clone() })).collect()
    } else {
        Vec::new()
    };
    let plain: Vec<String> = lines.into_iter().map(|(_, line)| line).collect();
    lyrics_from(synced, plain)
}

/// Lyrics from the classic `getLyrics` (plain text).
pub fn plain_lyrics(r: &Value) -> Option<Lyrics> {
    let text = text(&r["lyrics"]["value"]);
    lyrics_from(Vec::new(), text.lines().map(|l| l.trim_end().to_string()).collect())
}

fn lyrics_from(synced: Vec<LyricLine>, plain: Vec<String>) -> Option<Lyrics> {
    Lyrics::new(synced, plain, String::new(), String::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Error;
    use serde_json::json;

    /// A recorded reply from a test Navidrome 0.58 (see the fixtures folder).
    fn fixture(name: &str) -> Value {
        let text = match name {
            "album" => include_str!("fixtures/album.json"),
            "album_list" => include_str!("fixtures/album_list.json"),
            "artist" => include_str!("fixtures/artist.json"),
            "artists" => include_str!("fixtures/artists.json"),
            "error_auth" => include_str!("fixtures/error_auth.json"),
            "playlists" => include_str!("fixtures/playlists.json"),
            "playlist" => include_str!("fixtures/playlist.json"),
            "search" => include_str!("fixtures/search.json"),
            "starred" => include_str!("fixtures/starred.json"),
            "top_songs" => include_str!("fixtures/top_songs.json"),
            _ => panic!("no fixture {name}"),
        };
        response(serde_json::from_str(text).unwrap()).unwrap()
    }

    #[test]
    fn errors_carry_the_servers_message() {
        let body: Value = serde_json::from_str(include_str!("fixtures/error_auth.json")).unwrap();
        match response(body) {
            Err(Error::Api { message: m, .. }) => assert_eq!(m, "Wrong username or password"),
            other => panic!("{other:?}"),
        }
        assert!(matches!(response(json!({"hello": 1})), Err(Error::Api { .. })));
    }

    #[test]
    fn album_songs() {
        let r = fixture("album");
        let tracks = songs(list(&r["album"], "song"));
        assert_eq!(tracks.len(), 2);
        let t = &tracks[0];
        assert_eq!((t.title.as_str(), t.artist.as_str(), t.album.as_str(), t.duration), ("Pulse", "Square Wave Trio", "Single Pulse", 20));
        assert_eq!(t.album_id, "5F81DCwcfjVByziJAH9maf");
        assert_eq!(t.artists, vec![ArtistRef { id: "1cX14wrZBmbXZQpEQ79FiO".into(), name: "Square Wave Trio".into() }]);
        assert_eq!(t.art, Art::new("al-5F81DCwcfjVByziJAH9maf_0"));
        assert_eq!(t.origin, Origin::Server(ServerSong { suffix: "wav".into() }));
        assert_eq!(t.id, TrackId::new("qPyR7XLJOiu93qWw1n06xy"), "the server's own id");
        assert!(t.available);
    }

    #[test]
    fn album_list_cards() {
        let r = fixture("album_list");
        let cards = albums(list(&r["albumList2"], "album"));
        assert_eq!(cards.len(), 4);
        assert!(cards.iter().all(|c| c.kind == ItemKind::Album && c.picture.as_ref().is_some_and(|p| p.as_str().starts_with("al-"))));
        let pulse = cards.iter().find(|c| c.title == "Single Pulse").unwrap();
        assert_eq!(pulse.subtitle, "Square Wave Trio");
    }

    #[test]
    fn artist_discography_and_index() {
        let sections = discography(&fixture("artist")["artist"]);
        assert_eq!(sections.len(), 1);
        assert_eq!(sections[0].title, "Albums");
        let years: Vec<&str> = sections[0].items.iter().map(|i| i.subtitle.as_str()).collect();
        assert_eq!(years, ["2025 · Album", "2024 · Album", "2024 · Album"], "newest first");
        let r = fixture("artists");
        let all: Vec<Item> = list(&r["artists"], "index").into_iter().flat_map(|i| artists_items(list(i, "artist"))).collect();
        assert_eq!(all.iter().map(|a| a.title.as_str()).collect::<Vec<_>>(), ["Sine Collective", "Square Wave Trio"]);
        assert_eq!(all[0].subtitle, "3 albums");
        assert_eq!(all[1].picture, Art::new("ar-1cX14wrZBmbXZQpEQ79FiO_0"));
    }

    #[test]
    fn release_kinds_group_like_deezer() {
        let artist = json!({"album": [
            {"id": "1", "name": "LP", "year": 2020, "releaseTypes": ["Album"]},
            {"id": "2", "name": "Hit", "year": 2021, "releaseTypes": ["Single"]},
            {"id": "3", "name": "Alive", "releaseTypes": ["Album", "Live"]},
            {"id": "4", "name": "Best of", "year": 2019, "isCompilation": true}
        ]});
        let sections = discography(&artist);
        let titles: Vec<&str> = sections.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, ["Albums", "Singles & EPs", "Live & compilations"]);
        assert_eq!(sections[1].items[0].subtitle, "2021 · Single");
        assert_eq!(sections[2].items.iter().map(|i| i.subtitle.as_str()).collect::<Vec<_>>(), ["2019 · Compilation", "Live"]);
        // A release that's several things is the most telling of them.
        let kind = |types: &[&str]| release_kind(&json!({"releaseTypes": types}));
        assert_eq!(kind(&["Single", "EP"]), ReleaseKind::Single);
        assert_eq!(kind(&["EP", "Live"]), ReleaseKind::Live);
        assert_eq!(kind(&["single", "Compilation"]), ReleaseKind::Compilation, "any case");
        assert_eq!(kind(&[]), ReleaseKind::Album);
    }

    #[test]
    fn playlists_with_owner() {
        let found = playlists(&fixture("playlists"), "dust");
        assert_eq!(found.len(), 1);
        let p = &found[0];
        assert_eq!((p.id.as_str(), p.title.as_str(), p.count, p.owned, p.private), ("J78Lrnn5aCX1IyCU5feMey", "Testlist", 2, true, true));
        assert!(!playlists(&fixture("playlists"), "someone else")[0].owned);
        let r = fixture("playlist");
        assert_eq!(songs(list(&r["playlist"], "entry")).len(), 2);
    }

    #[test]
    fn search_and_starred() {
        let r = fixture("search");
        let found = &r["searchResult3"];
        assert_eq!(songs(list(found, "song")).len(), 2);
        assert_eq!(albums(list(found, "album"))[0].title, "Live at the Lab");
        let r = fixture("starred");
        let starred = &r["starred2"];
        assert_eq!(songs(list(starred, "song"))[0].title, "Echo");
        assert_eq!(albums(list(starred, "album")).len(), 1);
        assert_eq!(artists_items(list(starred, "artist")).len(), 1);
        assert_eq!(songs(list(found, "song"))[0].gain, None, "no ReplayGain tags");
        let gain = |rg: Value| song(&json!({"id": "s1", "replayGain": rg})).unwrap().gain;
        assert_eq!(gain(json!({"trackGain": -7.5, "albumGain": -6.0})), Some(-3.5), "ReplayGain, 4 dB up to dust's reference");
        assert_eq!(gain(json!({"trackGain": 2.0})), Some(0.0), "not up without knowing the peaks");
        let up = gain(json!({"trackGain": 4.0, "trackPeak": 0.5})).unwrap();
        assert!((up - 6.02).abs() < 0.01, "up as far as the peaks leave room: {up}");
        assert_eq!(gain(json!({"trackGain": 0, "trackPeak": 0.9})), None, "0: none known");
        // An empty result is an empty object.
        assert!(list(&fixture("top_songs")["topSongs"], "song").is_empty());
    }

    #[test]
    fn single_entries_may_be_objects() {
        let v = json!({"song": {"id": "x", "title": "Solo", "suffix": "MP3"}});
        let tracks = songs(list(&v, "song"));
        assert_eq!(tracks.len(), 1);
        assert!(matches!(&tracks[0].origin, Origin::Server(s) if s.suffix == "mp3"));
    }

    #[test]
    fn synced_lyrics_preferred() {
        let r = json!({"lyricsList": {"structuredLyrics": [
            {"lang": "eng", "synced": false, "line": [{"value": "Plain one"}]},
            {"lang": "eng", "synced": true, "offset": -100, "line": [{"start": 1000, "value": "First"}, {"start": 3500, "value": "Second"}]}
        ]}});
        let l = structured_lyrics(&r).unwrap();
        assert_eq!(
            l.synced.iter().map(|x| (x.at_ms, x.text.as_str())).collect::<Vec<_>>(),
            [(1100, "First"), (3600, "Second")],
            "a negative offset shows them later"
        );
        assert_eq!(l.plain, ["First", "Second"]);
        assert_eq!(structured_lyrics(&json!({"lyricsList": {}})), None);
        let plain = plain_lyrics(&json!({"lyrics": {"artist": "A", "title": "T", "value": "La la\nLa"}})).unwrap();
        assert!(plain.synced.is_empty());
        assert_eq!(plain.plain, ["La la", "La"]);
        assert_eq!(plain_lyrics(&json!({"lyrics": {}})), None);
    }
}
