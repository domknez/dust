//! Internet radio, whatever the source: stations from the Radio Browser directory
//! ([`browser`]), played live ([`stream`]) with what they say is on
//! ([`icy`]), and the listener's favourites ([`Favourites`], in `radio.json` next
//! to the settings).

pub mod browser;
mod icy;
mod stream;

pub use icy::Live;
pub use stream::open;

use crate::model::{Art, Station, Track, TrackId};
use std::path::PathBuf;

/// A station's picture is named `radio:` and its address (the source's own names
/// never start so).
const ART: &str = "radio:";
/// A station's track id: `radio:` and its id in the directory.
const ID: &str = "radio:";
const FAVOURITES_FILE: &str = "radio.json";

/// A station as a track: its name as the title, its logo as the picture.
pub fn station_track(name: &str, logo: &str, station: Station) -> Track {
    let mut about: Vec<String> = station.tags.iter().take(2).cloned().collect();
    if !station.country.is_empty() {
        about.push(station.country.clone());
    }
    Track {
        id: TrackId::new(format!("{ID}{}", station.uuid)),
        title: if name.is_empty() { "Radio".into() } else { name.into() },
        artist: about.join(" · "),
        artists: Vec::new(),
        album: String::new(),
        album_id: String::new(),
        duration: 0,
        art: Some(logo).filter(|l| l.starts_with("http")).and_then(|l| Art::new(format!("{ART}{l}"))),
        available: true,
        available_from: String::new(),
        gain: None,
        guest: None,
        origin: crate::model::Origin::Radio(Box::new(station)),
    }
}

/// The address of a station's picture; None for other pictures.
pub fn art_url(art: &Art) -> Option<&str> {
    art.as_str().strip_prefix(ART)
}

/// "Artist – Title" as a station sends it, split; the title alone when it isn't.
pub fn split_title(live: &str) -> (Option<&str>, &str) {
    match live.split_once(" - ") {
        Some((artist, title)) if !artist.trim().is_empty() && !title.trim().is_empty() => (Some(artist.trim()), title.trim()),
        _ => (None, live.trim()),
    }
}

/// The stations the listener keeps, the latest first.
#[derive(Default)]
pub struct Favourites {
    /// The file; None keeps them in memory (tests).
    file: Option<PathBuf>,
    stations: Vec<Track>,
}

impl Favourites {
    /// The ones kept in `dir` (none when it has none, or it's unreadable).
    pub fn load(dir: Option<PathBuf>) -> Favourites {
        let file = dir.map(|d| d.join(FAVOURITES_FILE));
        let text = file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        let stations = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.as_array().map(|a| a.iter().filter_map(crate::player::saved::decode_track).filter(Track::is_radio).collect()))
            .unwrap_or_default();
        Favourites { file, stations }
    }

    pub fn stations(&self) -> &[Track] {
        &self.stations
    }

    pub fn contains(&self, station: &Track) -> bool {
        self.stations.iter().any(|s| s.id == station.id)
    }

    /// Keep (at the top) or let go of `station`. Returns an error to show if the
    /// file couldn't be written.
    pub fn set(&mut self, station: &Track, kept: bool) -> Result<(), String> {
        self.stations.retain(|s| s.id != station.id);
        if kept {
            self.stations.insert(0, Track { guest: None, ..station.clone() });
        }
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        let Some(file) = &self.file else { return Ok(()) };
        let list: Vec<serde_json::Value> = self.stations.iter().map(crate::player::saved::encode_track).collect();
        crate::atomic_file::write(file, serde_json::Value::from(list).to_string())
            .map_err(|e| format!("Couldn't keep the radio favourites: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(uuid: &str) -> Track {
        station_track(
            "Jazz FM",
            "https://jazz.example/logo.png",
            Station {
                uuid: uuid.into(),
                url: format!("https://s.example/{uuid}"),
                country: "HR".into(),
                tags: vec!["jazz".into()],
                ..Default::default()
            },
        )
    }

    #[test]
    fn a_station_is_a_track_named_after_it() {
        let t = station("u1");
        assert_eq!((t.id.as_str(), t.title.as_str(), t.artist.as_str(), t.duration), ("radio:u1", "Jazz FM", "jazz · HR", 0));
        assert_eq!(art_url(t.art.as_ref().unwrap()), Some("https://jazz.example/logo.png"));
        assert!(t.is_radio() && !t.is_song());
        assert_eq!(station_track("", "data:image/png;base64,xx", Station::default()).art, None, "only pictures on the web");
    }

    #[test]
    fn titles_split_into_artist_and_title() {
        assert_eq!(split_title("Daft Punk - One More Time"), (Some("Daft Punk"), "One More Time"));
        assert_eq!(split_title("A - B - C"), (Some("A"), "B - C"));
        assert_eq!(split_title("Jazz FM: the best jazz"), (None, "Jazz FM: the best jazz"));
        assert_eq!(split_title(" - x"), (None, "- x"));
    }

    #[test]
    fn favourites_are_kept_newest_first() {
        let dir = std::env::temp_dir().join(format!("dust-radio-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut favourites = Favourites::load(Some(dir.clone()));
        favourites.set(&station("u1"), true).unwrap();
        favourites.set(&station("u2"), true).unwrap();
        favourites.set(&station("u1"), true).unwrap();
        favourites.set(&station("u3"), true).unwrap();
        favourites.set(&station("u3"), false).unwrap();
        let again = Favourites::load(Some(dir.clone()));
        assert_eq!(again.stations().iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["radio:u1", "radio:u2"]);
        assert!(again.contains(&station("u2")) && !again.contains(&station("u3")));
        assert_eq!(again.stations()[0], station("u1"), "the whole station, to play without the directory");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
