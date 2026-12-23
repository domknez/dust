//! The song a radio station plays, found in the source in use: once a station
//! names a new song ("Artist - Title"), it's looked up by artist and title, so it
//! can be liked, added to a playlist or saved to the Crate like any other. Only
//! the source's own track is kept; nothing of the stream is.

use super::app::App;
use super::crate_store::Thing;
use super::load::Load;
use crate::model::{Likeable, Track};
use crate::player::Status;
use eframe::egui;

/// Where the look-up of the song a station plays is.
pub enum Lookup<'a> {
    Looking,
    Found(&'a Track),
    /// The source hasn't got it (or the station doesn't say "Artist - Title").
    Missing,
}

#[derive(Default)]
pub struct RadioSong {
    /// What the station named when it was looked up.
    searched: Option<String>,
    /// The source's track for it; None when the source hasn't got it.
    found: Load<Option<Track>>,
}

impl RadioSong {
    /// The look-up of the song `st` says a station plays; None when no station
    /// names a song.
    pub fn lookup(&self, st: &Status) -> Option<Lookup<'_>> {
        let live = st.track.as_ref().filter(|t| t.is_radio()).and(st.live.as_deref())?;
        if self.searched.as_deref() != Some(live) || self.found.is_loading() {
            return Some(Lookup::Looking);
        }
        Some(match self.found.ready() {
            Some(Some(track)) => Lookup::Found(track),
            _ => Lookup::Missing,
        })
    }

    /// The source's track for the song `st` says a station plays, once found.
    pub fn found(&self, st: &Status) -> Option<&Track> {
        match self.lookup(st)? {
            Lookup::Found(track) => Some(track),
            _ => None,
        }
    }
}

/// The name of the station playing (as `st` has it).
pub fn station(st: &Status) -> String {
    st.queue.get(st.index).filter(|t| t.is_radio()).map(|t| t.title.clone()).unwrap_or_default()
}

impl App {
    /// Look up each new song the station playing names (one search a song).
    pub(super) fn find_radio_song(&mut self, st: &Status) {
        if !self.prefs.radio_songs {
            return;
        }
        let song = &mut self.radio_song;
        if let Some(e) = song.found.poll() {
            log_debug!("radio song: {e}");
        }
        let Some(live) = st.track.as_ref().filter(|t| t.is_radio()).and(st.live.as_deref()) else { return };
        if song.searched.as_deref() == Some(live) {
            return;
        }
        song.searched = Some(live.to_string());
        song.found = Load::default();
        let (Some(artist), title) = crate::radio::split_title(live) else { return };
        let Some(client) = self.client.clone() else { return };
        let (artist, title) = (artist.to_string(), title.to_string());
        song.found.start(&self.jobs, move || {
            let results = client.search(&format!("{artist} {title}"))?;
            Ok(best_match(results.tracks, &artist, &title))
        });
    }
}

impl App {
    /// The heart on the song a station plays: love it in the source and save it to
    /// the Crate (from `station`), in one go; or take the love back (the Crate
    /// keeps it).
    pub(super) fn love_radio_song(&mut self, ctx: &egui::Context, song: Track, station: String) {
        let what = Likeable::Track(song.id.clone());
        let loving = !self.library.likes.likes.contains(&what);
        self.toggle_like(what);
        if !loving {
            return;
        }
        let saved = self.prefs.crate_on
            && self.client.as_ref().is_some_and(|client| {
                let source = client.data_key();
                let thing = Thing::Track(song.clone());
                self.crates.store.find(source, &thing).is_none() && {
                    let from = if station.is_empty() { String::new() } else { format!("Heard on {station}") };
                    self.crates.store.add(source, thing, &from, "");
                    true
                }
            });
        let name = format!("{} – {}", song.artist, song.title);
        let message = if saved { format!("Loved {name} and saved it to your Crate") } else { format!("Loved {name}") };
        self.toasts.info(ctx, message);
    }
}

/// The track among `tracks` that is the song: the same title and the same artist
/// (as words, ignoring case, "feat." and what's in brackets).
fn best_match(tracks: Vec<Track>, artist: &str, title: &str) -> Option<Track> {
    let (artist, title) = (words(artist), words(title));
    if artist.is_empty() || title.is_empty() {
        return None;
    }
    tracks.into_iter().filter(|t| t.is_song() && t.available).find(|t| {
        let names = t.artists.iter().map(|a| a.name.as_str()).chain([t.artist.as_str()]);
        words(&t.title) == title
            && names.map(words).any(|name| !name.is_empty() && (artist.starts_with(&name) || name.starts_with(&artist)))
    })
}

/// `text` as lower-case words: without what's in brackets, from "feat." on, and
/// without punctuation ("&" is "and").
fn words(text: &str) -> String {
    let mut plain = String::new();
    let mut depth = 0u32;
    for c in text.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            '&' => plain.push_str(" and "),
            c if c.is_alphanumeric() => plain.extend(c.to_lowercase()),
            _ => plain.push(' '),
        }
    }
    let words: Vec<&str> = plain.split_whitespace().take_while(|w| !matches!(*w, "feat" | "ft" | "featuring")).collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ArtistRef;

    fn track(n: u64, title: &str, artist: &str) -> Track {
        Track {
            title: title.into(),
            artist: artist.into(),
            artists: vec![ArtistRef { id: "a".into(), name: artist.into() }],
            ..Track::test(n)
        }
    }

    #[test]
    fn words_leave_out_what_doesnt_name_the_song() {
        assert_eq!(words("One More Time (Radio Edit)"), "one more time");
        assert_eq!(words("Get Lucky feat. Pharrell Williams"), "get lucky");
        assert_eq!(words("Simon & Garfunkel"), "simon and garfunkel");
        assert_eq!(words("  AC/DC  "), "ac dc");
    }

    #[test]
    fn the_song_is_the_one_with_its_title_and_artist() {
        let tracks = vec![
            track(1, "One More Time (Live)", "Tribute Band"),
            track(2, "One More Time", "Daft Punk"),
            track(3, "One More Time", "Daft Punk"),
        ];
        assert_eq!(best_match(tracks.clone(), "Daft Punk", "One More Time (Radio Edit)").map(|t| t.title), Some("One More Time".into()));
        assert_eq!(best_match(tracks.clone(), "Daft Punk feat. Romanthony", "One More Time").map(|t| t.id), Some(Track::test(2).id));
        assert!(best_match(tracks.clone(), "Britney Spears", "One More Time").is_none(), "another artist's song of that name");
        assert!(best_match(tracks, "Daft Punk", "Around the World").is_none());
    }
}

#[cfg(test)]
mod app_tests {
    use super::*;
    use crate::ui::action::Action;
    use crate::ui::app::testing::{TestApp, deezer, track};

    #[test]
    fn the_heart_loves_the_song_and_keeps_it_in_the_crate() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        let song = track(7, true);
        let what = Likeable::Track(song.id.clone());
        t.update(Action::LoveRadioSong(song.clone(), "Jazz FM".into()));
        assert!(t.app.library.likes.likes.contains(&what));
        let entry = t.app.crates.store.find("deezer", &Thing::Track(song.clone())).expect("in the Crate");
        assert_eq!(entry.from, "Heard on Jazz FM");
        t.update(Action::LoveRadioSong(song.clone(), "Jazz FM".into()));
        assert!(!t.app.library.likes.likes.contains(&what), "a second click takes the love back");
        assert!(t.app.crates.store.find("deezer", &Thing::Track(song)).is_some(), "the Crate keeps it");
    }
}
