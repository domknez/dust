//! A playable track, whichever source it comes from.

use super::{Art, TrackId};

/// An artist named on a track or album, so the name can link to their page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ArtistRef {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    /// The source's id for the track.
    pub id: TrackId,
    pub title: String,
    /// All artists joined for display ("A, B").
    pub artist: String,
    /// The same artists, each linkable; empty when the source didn't say.
    pub artists: Vec<ArtistRef>,
    pub album: String,
    /// The album's id, so the album name and cover can open it; empty if unknown.
    pub album_id: String,
    pub duration: u32,
    /// The album's cover (a podcast's artwork for an episode).
    pub art: Option<Art>,
    /// Streamable now. False e.g. for tracks of an album that isn't out yet.
    pub available: bool,
    /// When it becomes streamable (`YYYY-MM-DD`), if the source says; empty otherwise.
    pub available_from: String,
    /// How much to turn the track up or down (dB) to play at dust's reference
    /// loudness, when its source says how loud it is: up only as far as its peaks
    /// leave room, so nothing is squashed.
    pub gain: Option<f32>,
    /// The guest who added it from the phone remote's party page; None for
    /// everything else. Not saved with the queue.
    pub guest: Option<std::sync::Arc<Guest>>,
    /// What the track's source needs to play it.
    pub origin: Origin,
}

/// A guest of party mode: the id their phone was given, and the name they gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Guest {
    pub id: String,
    pub name: String,
}

/// dust's reference loudness sits this far (dB) above ReplayGain's (−14 LUFS,
/// like Spotify's "Normal", rather than −18): most tracks are turned down a
/// little, few up.
pub const REFERENCE_ABOVE_REPLAYGAIN: f32 = 4.0;

/// The turn (dB) a track's ReplayGain track gain asks for at dust's reference (0
/// is what some taggers write for none). Up only as far as its track peak (1 is
/// full scale) leaves room; not at all without one.
pub fn replay_gain_turn(track_gain: f64, track_peak: Option<f64>) -> Option<f32> {
    if track_gain == 0.0 || !track_gain.is_finite() {
        return None;
    }
    let gain = track_gain as f32 + REFERENCE_ABOVE_REPLAYGAIN;
    let room = track_peak.filter(|p| *p > 0.0).map_or(0.0, |peak| -20.0 * peak.log10() as f32);
    Some(gain.min(room.max(0.0)))
}

impl Track {
    pub fn is_episode(&self) -> bool {
        matches!(self.origin, Origin::Episode(_))
    }

    /// An internet radio station (playing live, with no end and no length).
    pub fn is_radio(&self) -> bool {
        matches!(self.origin, Origin::Radio(_))
    }

    /// A song of the source's (not a podcast episode, not a radio station): what
    /// can be liked, banned, mixed and reported.
    pub fn is_song(&self) -> bool {
        !self.is_episode() && !self.is_radio()
    }

    /// The station, for a radio station.
    pub fn station(&self) -> Option<&Station> {
        match &self.origin {
            Origin::Radio(s) => Some(s.as_ref()),
            _ => None,
        }
    }

    /// The podcast episode details, for an episode.
    pub fn episode(&self) -> Option<&Episode> {
        match &self.origin {
            Origin::Episode(e) => Some(e),
            _ => None,
        }
    }

    /// The track's public web page, where it has one (Deezer songs; a server's
    /// songs only exist inside it, an episode belongs to its show; a listener's own
    /// upload, its negative id, has none).
    pub fn web_link(&self) -> Option<String> {
        let public = matches!(self.origin, Origin::Deezer(_)) && !self.id.as_str().starts_with('-');
        public.then(|| format!("https://www.deezer.com/track/{}", self.id))
    }
}

#[cfg(test)]
impl Track {
    /// A Deezer song for tests: "Song `id`" by "A" on "Album" (id "1"), 200 s,
    /// available. Tests change what they look at: `Track { title, ..Track::test(1) }`.
    pub fn test(id: u64) -> Track {
        Track {
            id: TrackId::from(id),
            title: format!("Song {id}"),
            artist: "A".into(),
            artists: Vec::new(),
            album: "Album".into(),
            album_id: "1".into(),
            duration: 200,
            art: None,
            available: true,
            available_from: String::new(),
            gain: None,
            guest: None,
            origin: Origin::Deezer(DeezerSong::default()),
        }
    }
}

/// Where a track plays from: what only its source reads, kept apart from what
/// every track has.
#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// A song on Deezer.
    Deezer(DeezerSong),
    /// A podcast episode (from Deezer): the show's own audio file.
    Episode(Episode),
    /// A song on a music server (Navidrome / Subsonic).
    Server(ServerSong),
    /// A file in the listener's music folders (the track's id is its path).
    File(FileSong),
    /// An internet radio station, whatever the source (the track's id is
    /// `radio:` and the station's id in the radio directory).
    Radio(Box<Station>),
}

/// What Deezer needs to stream a song.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeezerSong {
    /// Grants the media service's stream URL.
    pub token: String,
    /// Alternative version (id, token) Deezer offers when this one isn't licensed
    /// in the listener's region, e.g. a different remaster.
    pub fallback: Option<(u64, String)>,
}

/// What a podcast episode has beyond a track's fields. Its `artist` is the show
/// and its `art` the show's artwork.
#[derive(Clone, Debug, PartialEq)]
pub struct Episode {
    /// The show's own audio file (plain, no Deezer encryption).
    pub url: String,
    pub show_id: String,
    /// Publication date, `YYYY-MM-DD`.
    pub published: String,
}

/// A song on a Subsonic-compatible server (the track's id is the server's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerSong {
    /// File type (`mp3`, `flac`, `m4a`, ...), to pick a decoder or ask for a
    /// conversion.
    pub suffix: String,
}

/// A file in the listener's music folders (the track's id is its full path).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSong {
    /// File type (`mp3`, `flac`, `m4a`, ...), to pick a decoder.
    pub suffix: String,
}

/// An internet radio station, as the radio directory (Radio Browser) lists it. Its
/// track's `title` is the station's name and its `art` the station's logo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Station {
    /// The directory's id for it (stable).
    pub uuid: String,
    /// The stream (or a `.pls` / `.m3u` naming it).
    pub url: String,
    /// The station's own web site; may be empty.
    pub homepage: String,
    /// Two-letter country code (`HR`); may be empty.
    pub country: String,
    /// Genres and such, as the directory has them ("jazz", "news").
    pub tags: Vec<String>,
    /// `MP3`, `AAC`, `OGG`, ...
    pub codec: String,
    /// kbps; 0 if not known.
    pub bitrate: u32,
}
