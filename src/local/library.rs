//! The music in the listener's folders: finding the files, reading their tags,
//! and the albums and artists they make. Tags are read once and kept in
//! [`dust.db`](crate::db); a rescan reads again only the files that changed, and
//! writes only those.

use crate::db::Db;
use crate::model::replay_gain_turn;
use lofty::config::ParseOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::{Accessor, ItemKey, Tag};
use rusqlite::{Connection, Row, params};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// The cache's file before the database, next to the settings.
pub const OLD_CACHE_FILE: &str = "library-local.json";
const CACHE_VERSION: u64 = 1;
/// Songs written to the database per transaction, so others wait little.
const WRITE_BATCH: usize = 2_000;

/// File types dust plays, and the decoder hint for each.
pub fn playable(ext: &str) -> Option<&'static str> {
    Some(match ext {
        "mp3" => "mp3",
        "flac" => "flac",
        "m4a" | "mp4" | "m4b" | "alac" => "m4a",
        "aac" => "aac",
        "ogg" | "oga" => "ogg",
        "wav" | "wave" => "wav",
        _ => return None,
    })
}

/// Music files dust can't play (yet), counted so the listener knows they're there.
fn other_audio(ext: &str) -> bool {
    matches!(ext, "opus" | "wma" | "ape" | "wv" | "aif" | "aiff" | "dsf" | "dff" | "mpc" | "mka" | "tak")
}

/// Pictures next to the music that are its cover, best first.
const COVER_NAMES: [&str; 4] = ["cover", "folder", "front", "album"];
const COVER_TYPES: [&str; 3] = ["jpg", "jpeg", "png"];

/// One music file, as its tags describe it.
#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub path: PathBuf,
    /// Last change (s since 1970) and size: a file with both unchanged isn't read again.
    pub modified: u64,
    pub size: u64,
    pub title: String,
    /// Each artist on its own (multi-valued tags); never empty.
    pub artists: Vec<String>,
    /// The album artist tag; empty when the file has none (the album's songs
    /// then say who it's by: see [`Library`]).
    pub album_artist: String,
    pub album: String,
    /// The file has no album tag: its folder's name stands in.
    pub folder_album: bool,
    pub track: u32,
    pub disc: u32,
    pub year: u32,
    pub genre: String,
    pub duration: u32,
    pub gain: Option<f32>,
    pub compilation: bool,
    /// The cover picture next to the file, if there is one.
    pub cover: Option<PathBuf>,
}

impl Song {
    /// The file type, lowercase ("flac").
    pub fn suffix(&self) -> String {
        extension(&self.path)
    }

    /// The album it's on: by album artist and title where it has an album artist
    /// tag; otherwise songs of one folder with one album title are an album
    /// (a compilation of many artists, or a folder of untagged files), and
    /// another folder's are another.
    pub fn album_key(&self) -> String {
        if self.album_artist.is_empty() || self.folder_album {
            let folder = self.path.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
            format!("{FOLDER_ALBUM}{}\u{1f}{}", fold(&folder), fold(&self.album))
        } else {
            album_id(&self.album_artist, &self.album)
        }
    }

    fn from_json(v: &Value) -> Option<Song> {
        let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
        let n = |k: &str| v[k].as_u64().unwrap_or(0);
        let artists: Vec<String> = v["artists"].as_array()?.iter().filter_map(|a| a.as_str().map(str::to_string)).collect();
        Some(Song {
            path: PathBuf::from(v["path"].as_str()?),
            modified: n("modified"),
            size: n("size"),
            title: s("title"),
            artists: if artists.is_empty() { vec![UNKNOWN_ARTIST.into()] } else { artists },
            album_artist: s("album_artist"),
            album: s("album"),
            folder_album: v["folder_album"].as_bool().unwrap_or(false),
            track: n("track") as u32,
            disc: n("disc") as u32,
            year: n("year") as u32,
            genre: s("genre"),
            duration: n("duration") as u32,
            gain: v["gain"].as_f64().map(|g| g as f32),
            compilation: v["compilation"].as_bool().unwrap_or(false),
            cover: v["cover"].as_str().map(PathBuf::from),
        })
    }
}

pub const UNKNOWN_ARTIST: &str = "Unknown artist";
/// Who an album without an album artist tag is by, when its songs are by several.
pub const VARIOUS_ARTISTS: &str = "Various artists";
/// Album ids grouped by folder start with this.
const FOLDER_ALBUM: &str = "dir:";

/// Text as searches and ids compare it: no case, no accents ("Björk" = "bjork").
pub fn fold(text: &str) -> String {
    text.nfkd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect::<String>().trim().to_string()
}

pub fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase()
}

/// An album: songs with the same album artist and album title.
#[derive(Clone, Debug)]
pub struct Album {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub year: u32,
    pub compilation: bool,
    /// Indexes into [`Library::songs`], in disc and track order.
    pub songs: Vec<usize>,
    /// The newest change among its files (when it was added, roughly).
    pub added: u64,
}

/// An artist: of albums, or only of tracks on other artists' albums.
#[derive(Clone, Debug)]
pub struct Artist {
    pub id: String,
    pub name: String,
    /// Their own albums (as album artist), indexes into [`Library::albums`].
    pub albums: Vec<usize>,
    /// Others' albums they're on.
    pub appears_on: Vec<usize>,
}

/// Everything found in the folders, with the albums and artists it makes.
#[derive(Default)]
pub struct Library {
    pub songs: Vec<Song>,
    /// Playlist files (`.m3u`, `.m3u8`) in the folders.
    pub playlists: Vec<PathBuf>,
    /// Music files dust can't play.
    pub unplayable: usize,
    /// Folders that couldn't be read in the last scan (a drive not plugged in):
    /// what was known of them is kept.
    pub unreadable: Vec<PathBuf>,
    pub albums: Vec<Album>,
    pub artists: Vec<Artist>,
    /// Each song's album, by index.
    song_album: Vec<usize>,
    by_path: HashMap<String, usize>,
    /// The same paths folded to NFC: playlist files written elsewhere spell
    /// accented names either way.
    by_nfc: HashMap<String, usize>,
    album_ids: HashMap<String, usize>,
    artist_ids: HashMap<String, usize>,
}

impl Library {
    pub fn new(mut songs: Vec<Song>, mut playlists: Vec<PathBuf>, unplayable: usize) -> Library {
        songs.sort_by(|a, b| a.path.cmp(&b.path));
        playlists.sort();
        let mut lib = Library { songs, playlists, unplayable, ..Default::default() };
        lib.index();
        lib
    }

    fn index(&mut self) {
        for (i, song) in self.songs.iter().enumerate() {
            let path = song.path.to_string_lossy();
            self.by_nfc.insert(path.nfc().collect(), i);
            self.by_path.insert(path.into_owned(), i);
            let id = song.album_key();
            let a = *self.album_ids.entry(id.clone()).or_insert_with(|| {
                self.albums.push(Album {
                    id,
                    title: song.album.clone(),
                    artist: String::new(),
                    year: 0,
                    compilation: false,
                    songs: Vec::new(),
                    added: 0,
                });
                self.albums.len() - 1
            });
            self.song_album.push(a);
            let album = &mut self.albums[a];
            album.songs.push(i);
            album.year = album.year.max(song.year);
            album.compilation |= song.compilation;
            album.added = album.added.max(song.modified);
        }
        let songs = &self.songs;
        for album in &mut self.albums {
            album.songs.sort_by_key(|&i| (songs[i].disc, songs[i].track, songs[i].path.clone()));
            // Its album artist tag, else the artist all its songs share, else many.
            let first = &songs[album.songs[0]];
            album.artist = if !first.album_artist.is_empty() {
                first.album_artist.clone()
            } else if album.songs.iter().all(|&i| songs[i].artists[0] == first.artists[0]) {
                first.artists[0].clone()
            } else {
                album.compilation = true;
                VARIOUS_ARTISTS.into()
            };
        }
        let artist = |lib_artists: &mut Vec<Artist>, ids: &mut HashMap<String, usize>, name: &str| -> usize {
            *ids.entry(artist_id(name)).or_insert_with(|| {
                lib_artists.push(Artist { id: artist_id(name), name: name.to_string(), albums: Vec::new(), appears_on: Vec::new() });
                lib_artists.len() - 1
            })
        };
        for (a, album) in self.albums.iter().enumerate() {
            let own = artist(&mut self.artists, &mut self.artist_ids, &album.artist);
            self.artists[own].albums.push(a);
            for &s in &album.songs {
                for name in &self.songs[s].artists {
                    let x = artist(&mut self.artists, &mut self.artist_ids, name);
                    if x != own && self.artists[x].appears_on.last() != Some(&a) {
                        self.artists[x].appears_on.push(a);
                    }
                }
            }
        }
        self.artists.sort_by_cached_key(|a| fold(&a.name));
        self.artist_ids = self.artists.iter().enumerate().map(|(i, a)| (a.id.clone(), i)).collect();
    }

    pub fn song(&self, path: &str) -> Option<&Song> {
        let i = self.by_path.get(path).or_else(|| self.by_nfc.get(&path.nfc().collect::<String>()))?;
        Some(&self.songs[*i])
    }

    pub fn album(&self, id: &str) -> Option<&Album> {
        self.album_ids.get(id).map(|&i| &self.albums[i])
    }

    pub fn artist(&self, id: &str) -> Option<&Artist> {
        self.artist_ids.get(id).map(|&i| &self.artists[i])
    }

    pub fn album_songs<'a>(&'a self, album: &'a Album) -> impl Iterator<Item = &'a Song> + 'a {
        album.songs.iter().map(|&i| &self.songs[i])
    }

    /// The picture of a song: the cover next to it, else the one inside its
    /// album's first file (one picture per album, read once).
    pub fn art(&self, song: &Song) -> Option<crate::model::Art> {
        if let Some(cover) = &song.cover {
            return crate::model::Art::new(format!("{}{}", super::FILE_ART, cover.to_string_lossy()));
        }
        let i = *self.by_path.get(song.path.to_string_lossy().as_ref())?;
        let album = &self.albums[self.song_album[i]];
        let first = &self.songs[album.songs[0]];
        match &first.cover {
            Some(cover) => crate::model::Art::new(format!("{}{}", super::FILE_ART, cover.to_string_lossy())),
            None => crate::model::Art::new(format!("{}{}", super::EMBEDDED_ART, first.path.to_string_lossy())),
        }
    }
}

pub fn album_id(artist: &str, album: &str) -> String {
    format!("{}\u{1f}{}", fold(artist), fold(album))
}

pub fn artist_id(name: &str) -> String {
    fold(name)
}

// ------------------------------------------------------------------ scanning

/// How a scan is going, for Settings to show.
#[derive(Default)]
pub struct Progress {
    /// Music files found so far.
    pub found: AtomicUsize,
    /// Of those, the ones whose tags were read or reused.
    pub done: AtomicUsize,
    /// Set to give the scan up (the folders changed, or were removed).
    pub cancel: std::sync::atomic::AtomicBool,
}

impl Progress {
    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

/// What a walk through the folders finds.
#[derive(Default)]
struct Found {
    /// Playable files: path, change time, size, and the cover next to them.
    music: Vec<(PathBuf, u64, u64, Option<PathBuf>)>,
    playlists: Vec<PathBuf>,
    unplayable: usize,
    /// Folders that couldn't be read.
    unreadable: Vec<PathBuf>,
}

/// Find the music in `folders` and read its tags, reusing what `known` read of
/// files that haven't changed. What's known of a folder that can't be read now (a
/// drive not plugged in) is kept as it was. None when cancelled.
pub fn scan(folders: &[PathBuf], known: &[Song], progress: &Progress) -> Option<Library> {
    let mut found = Found::default();
    for folder in folders {
        walk(folder, &mut found, progress);
    }
    if progress.cancelled() {
        return None;
    }
    let known_by_path: HashMap<&Path, &Song> = known.iter().map(|s| (s.path.as_path(), s)).collect();
    let mut songs = Vec::with_capacity(found.music.len());
    let mut to_read = Vec::new();
    for (path, modified, size, cover) in found.music {
        match known_by_path.get(path.as_path()) {
            Some(song) if song.modified == modified && song.size == size => {
                songs.push(Song { cover, ..(*song).clone() });
                progress.done.fetch_add(1, Ordering::Relaxed);
            }
            _ => to_read.push((path, modified, size, cover)),
        }
    }
    songs.extend(known.iter().filter(|s| found.unreadable.iter().any(|d| s.path.starts_with(d))).cloned());
    // Reading tags waits on the disk: several at a time.
    let workers = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    let next = AtomicUsize::new(0);
    let read: Vec<Song> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    let mut mine = Vec::new();
                    while !progress.cancelled()
                        && let Some((path, modified, size, cover)) = to_read.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        mine.push(read_song(path, *modified, *size, cover.clone()));
                        progress.done.fetch_add(1, Ordering::Relaxed);
                    }
                    mine
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    if progress.cancelled() {
        return None;
    }
    songs.extend(read);
    let mut library = Library::new(songs, found.playlists, found.unplayable);
    library.unreadable = found.unreadable;
    Some(library)
}

/// Every file under `dir`: hidden folders and folder links left out (a link can
/// lead back up, round and round).
fn walk(dir: &Path, found: &mut Found, progress: &Progress) {
    if progress.cancelled() {
        return;
    }
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) => {
            log_warn!("can't read {}: {e}", dir.display());
            found.unreadable.push(dir.to_path_buf());
            return;
        }
    };
    let mut files = Vec::new();
    let mut dirs = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') || hidden(&entry) {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            dirs.push(path);
        } else if kind.is_file() || (kind.is_symlink() && path.is_file()) {
            files.push(path);
        }
    }
    let cover = folder_cover(&files);
    for path in files {
        let ext = extension(&path);
        if playable(&ext).is_some() {
            // A track's id is its path as text: one that isn't text can't be one.
            if path.to_str().is_none() {
                log_warn!("skipping a file whose name isn't UTF-8: {}", path.display());
                found.unplayable += 1;
                continue;
            }
            let Ok(meta) = std::fs::metadata(&path) else { continue };
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            found.music.push((path, modified, meta.len(), cover.clone()));
            progress.found.fetch_add(1, Ordering::Relaxed);
        } else if ext == "m3u" || ext == "m3u8" {
            found.playlists.push(path);
        } else if other_audio(&ext) {
            found.unplayable += 1;
        }
    }
    dirs.sort();
    for d in dirs {
        walk(&d, found, progress);
    }
}

/// Hidden or system on Windows (`$RECYCLE.BIN`, `System Volume Information`).
#[cfg(windows)]
fn hidden(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    entry.metadata().is_ok_and(|m| m.file_attributes() & (HIDDEN | SYSTEM) != 0)
}

#[cfg(not(windows))]
fn hidden(_entry: &std::fs::DirEntry) -> bool {
    false
}

/// The cover picture among a folder's files, by the names players agree on.
fn folder_cover(files: &[PathBuf]) -> Option<PathBuf> {
    let named = |name: &str| {
        files.iter().find(|f| {
            let stem = f.file_stem().and_then(|s| s.to_str()).unwrap_or_default();
            stem.eq_ignore_ascii_case(name) && COVER_TYPES.contains(&extension(f).as_str())
        })
    };
    COVER_NAMES.iter().find_map(|n| named(n)).cloned()
}

/// A song's tags; a file without readable ones still plays, named after itself.
fn read_song(path: &Path, modified: u64, size: u64, cover: Option<PathBuf>) -> Song {
    let file_name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut song = Song {
        path: path.to_path_buf(),
        modified,
        size,
        title: file_name,
        artists: vec![UNKNOWN_ARTIST.into()],
        album_artist: String::new(),
        album: String::new(),
        folder_album: false,
        track: 0,
        disc: 0,
        year: 0,
        genre: String::new(),
        duration: 0,
        gain: None,
        compilation: false,
        cover,
    };
    let options = ParseOptions::new().read_cover_art(false);
    // A file that trips the tag reader up plays untagged rather than ending the scan.
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let file = Probe::open(path).and_then(|p| p.options(options).read())?;
        let mut tagged = song.clone();
        tagged.duration = file.properties().duration().as_secs_f64().round() as u32;
        if let Some(tag) = file.primary_tag().or_else(|| file.first_tag()) {
            apply_tags(&mut tagged, tag);
        }
        Ok::<_, lofty::error::FileParseError>(tagged)
    }));
    match read {
        Ok(Ok(tagged)) => song = tagged,
        Ok(Err(e)) => log_debug!("tags of {}: {e}", path.display()),
        Err(_) => log_warn!("tags of {} couldn't be read", path.display()),
    }
    if song.album.is_empty() {
        // Untagged files: their folder is the album, as they were filed.
        song.album = path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        song.folder_album = true;
    }
    song
}

fn apply_tags(song: &mut Song, tag: &Tag) {
    let text = |key: ItemKey| tag.get_string(key).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
    if let Some(title) = tag.title().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()) {
        song.title = title;
    }
    // Several ARTIST values, else one value with `;` between names (as many
    // taggers write them); "&" and "feat." stay, being part of names too often.
    let mut artists: Vec<String> = tag
        .get_strings(ItemKey::TrackArtist)
        .flat_map(|a| a.split(';'))
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string)
        .collect();
    artists.dedup();
    if !artists.is_empty() {
        song.artists = artists;
    }
    song.album_artist = text(ItemKey::AlbumArtist).unwrap_or_default();
    song.album = tag.album().map(|a| a.trim().to_string()).unwrap_or_default();
    song.track = tag.track().unwrap_or(0);
    song.disc = tag.disk().unwrap_or(0);
    song.year = tag.date().map_or(0, |d| u32::from(d.year));
    song.genre = tag.genre().map(|g| g.split(';').next().unwrap_or_default().trim().to_string()).unwrap_or_default();
    song.compilation = text(ItemKey::FlagCompilation).is_some_and(|c| c == "1" || c.eq_ignore_ascii_case("true"));
    let decibels = |key| text(key).and_then(|g| g.trim_end_matches("dB").trim_end_matches("db").trim().parse::<f64>().ok());
    if let Some(gain) = decibels(ItemKey::ReplayGainTrackGain) {
        let peak = text(ItemKey::ReplayGainTrackPeak).and_then(|p| p.parse::<f64>().ok());
        song.gain = replay_gain_turn(gain, peak);
    }
}

/// The lyrics in a file's tags (plain, or LRC text), if any.
pub fn lyrics_tag(path: &Path) -> Option<String> {
    let file = Probe::open(path).ok()?.options(ParseOptions::new().read_cover_art(false)).read().ok()?;
    file.tags().iter().find_map(|tag| {
        [ItemKey::Lyrics, ItemKey::UnsyncLyrics]
            .into_iter()
            .find_map(|key| tag.get_string(key).filter(|t| !t.trim().is_empty()).map(str::to_string))
    })
}

// ------------------------------------------------------------------ the cache

/// The songs in the cache file kept before the database.
pub fn load_old_cache(path: &Path) -> Vec<Song> {
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(&text) else {
        log_warn!("ignoring an unreadable {}", path.display());
        return Vec::new();
    };
    if v["version"].as_u64() != Some(CACHE_VERSION) {
        return Vec::new();
    }
    v["songs"].as_array().map(|s| s.iter().filter_map(Song::from_json).collect()).unwrap_or_default()
}

const SONG_COLUMNS: &str =
    "path, modified, size, title, artists, album_artist, album, folder_album, track, disc, year, genre, duration, gain, compilation, cover";

impl Song {
    fn upsert(&self, conn: &Connection) -> rusqlite::Result<usize> {
        conn.prepare_cached(&format!(
            "INSERT OR REPLACE INTO local_songs ({SONG_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
        ))?
        .execute(params![
            self.path.to_string_lossy(),
            self.modified as i64,
            self.size as i64,
            self.title,
            Value::from(self.artists.clone()).to_string(),
            self.album_artist,
            self.album,
            self.folder_album,
            self.track,
            self.disc,
            self.year,
            self.genre,
            self.duration,
            self.gain,
            self.compilation,
            self.cover.as_ref().map(|c| c.to_string_lossy()),
        ])
    }

    fn from_row(row: &Row) -> rusqlite::Result<Song> {
        let artists: String = row.get(4)?;
        let artists: Vec<String> = serde_json::from_str(&artists).unwrap_or_default();
        Ok(Song {
            path: PathBuf::from(row.get::<_, String>(0)?),
            modified: row.get::<_, i64>(1)?.max(0) as u64,
            size: row.get::<_, i64>(2)?.max(0) as u64,
            title: row.get(3)?,
            artists: if artists.is_empty() { vec![UNKNOWN_ARTIST.into()] } else { artists },
            album_artist: row.get(5)?,
            album: row.get(6)?,
            folder_album: row.get(7)?,
            track: row.get(8)?,
            disc: row.get(9)?,
            year: row.get(10)?,
            genre: row.get(11)?,
            duration: row.get(12)?,
            gain: row.get(13)?,
            compilation: row.get(14)?,
            cover: row.get::<_, Option<String>>(15)?.map(PathBuf::from),
        })
    }
}

/// Every song the database knows, by path.
pub fn load_songs(db: &Db) -> Vec<Song> {
    let read = db.with(|conn| -> rusqlite::Result<Vec<Song>> {
        let mut statement = conn.prepare(&format!("SELECT {SONG_COLUMNS} FROM local_songs ORDER BY path"))?;
        statement.query_map([], Song::from_row)?.collect()
    });
    read.unwrap_or_else(|e| {
        log_warn!("could not read the local library: {e}");
        Vec::new()
    })
}

/// Make the database's songs `songs`, where they were `known`: only the songs
/// new or changed are written, and those gone deleted.
pub fn save_songs(db: &Db, known: &[Song], songs: &[Song]) -> rusqlite::Result<()> {
    let before: HashMap<&Path, &Song> = known.iter().map(|s| (s.path.as_path(), s)).collect();
    let now: HashMap<&Path, &Song> = songs.iter().map(|s| (s.path.as_path(), s)).collect();
    let gone: Vec<&Path> = before.keys().filter(|p| !now.contains_key(*p)).copied().collect();
    let changed: Vec<&Song> = songs.iter().filter(|s| before.get(s.path.as_path()) != Some(s)).collect();
    for batch in gone.chunks(WRITE_BATCH) {
        db.with(|conn| {
            let tx = conn.transaction()?;
            for path in batch {
                tx.prepare_cached("DELETE FROM local_songs WHERE path = ?1")?.execute([path.to_string_lossy()])?;
            }
            tx.commit()
        })?;
    }
    for batch in changed.chunks(WRITE_BATCH) {
        db.with(|conn| {
            let tx = conn.transaction()?;
            for song in batch {
                song.upsert(&tx)?;
            }
            tx.commit()
        })?;
    }
    Ok(())
}

#[cfg(test)]
pub mod testing {
    use super::*;

    /// A song of `artist`'s `album` for tests.
    pub fn song(path: &str, title: &str, artist: &str, album: &str, track: u32) -> Song {
        Song {
            path: PathBuf::from(path),
            modified: 1,
            size: 1,
            title: title.into(),
            artists: vec![artist.into()],
            album_artist: artist.into(),
            album: album.into(),
            folder_album: false,
            track,
            disc: 1,
            year: 2000,
            genre: "Rock".into(),
            duration: 200,
            gain: None,
            compilation: false,
            cover: None,
        }
    }

    /// A short WAV file (silence) at `path`, with these tags (RIFF INFO), if any.
    pub fn wav(path: &Path, tags: &[(ItemKey, &str)]) {
        let (rate, frames) = (44_100u32, 4_410u32);
        let data = frames * 4;
        let mut out = Vec::new();
        out.extend(b"RIFF");
        out.extend((36 + data).to_le_bytes());
        out.extend(b"WAVEfmt ");
        out.extend(16u32.to_le_bytes());
        out.extend(1u16.to_le_bytes());
        out.extend(2u16.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * 4).to_le_bytes());
        out.extend(4u16.to_le_bytes());
        out.extend(16u16.to_le_bytes());
        out.extend(b"data");
        out.extend(data.to_le_bytes());
        out.resize(out.len() + data as usize, 0);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, out).unwrap();
        if tags.is_empty() {
            return;
        }
        let mut tag = Tag::new(lofty::tag::TagType::Id3v2);
        for (key, value) in tags {
            tag.insert_text(*key, (*value).to_string());
        }
        use lofty::tag::TagExt;
        tag.save_to_path(path, lofty::config::WriteOptions::default()).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dust-local-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn scans_tags_covers_and_playlists() {
        let dir = temp("scan");
        let album = dir.join("Björk").join("Homogenic");
        let hunter = album.join("01 Hunter.wav");
        wav(
            &hunter,
            &[
                (ItemKey::TrackTitle, "Hunter"),
                (ItemKey::TrackArtist, "Björk"),
                (ItemKey::AlbumTitle, "Homogenic"),
                (ItemKey::TrackNumber, "1"),
                (ItemKey::RecordingDate, "1997"),
                (ItemKey::Genre, "Electronic"),
                (ItemKey::ReplayGainTrackGain, "-7.50 dB"),
                (ItemKey::ReplayGainTrackPeak, "0.9"),
            ],
        );
        std::fs::write(album.join("Cover.JPG"), b"jpeg").unwrap();
        wav(&dir.join("Loose").join("untitled track.wav"), &[]);
        wav(&dir.join(".hidden").join("secret.wav"), &[]);
        std::fs::write(dir.join("Loose").join("song.opus"), b"").unwrap();
        std::fs::write(dir.join("mix.m3u8"), b"#EXTM3U\n").unwrap();

        let progress = Progress::default();
        let lib = scan(std::slice::from_ref(&dir), &[], &progress).unwrap();
        assert_eq!(lib.songs.len(), 2, "hidden folders are skipped");
        assert_eq!((progress.found.load(Ordering::Relaxed), progress.done.load(Ordering::Relaxed)), (2, 2));
        assert_eq!((lib.unplayable, lib.playlists.clone()), (1, vec![dir.join("mix.m3u8")]));

        let song = lib.song(&hunter.to_string_lossy()).unwrap();
        assert_eq!((song.title.as_str(), song.artists.clone(), song.album.as_str()), ("Hunter", vec!["Björk".to_string()], "Homogenic"));
        assert_eq!((song.album_artist.as_str(), song.track, song.year, song.genre.as_str()), ("", 1, 1997, "Electronic"));
        assert_eq!(lib.album(&song.album_key()).unwrap().artist, "Björk", "the album is by its songs' artist");
        assert_eq!(song.cover, Some(album.join("Cover.JPG")));
        assert_eq!(song.gain, Some(-3.5));
        assert_eq!(song.duration, 0, "a tenth of a second rounds down");

        let loose = lib.songs.iter().find(|s| s.title == "untitled track").expect("named after the file");
        assert_eq!((loose.artists[0].as_str(), loose.album.as_str(), loose.folder_album), (UNKNOWN_ARTIST, "Loose", true));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_rescan_reads_only_what_changed() {
        let dir = temp("rescan");
        let (a, b) = (dir.join("a.wav"), dir.join("b.wav"));
        wav(&a, &[(ItemKey::TrackTitle, "A")]);
        wav(&b, &[(ItemKey::TrackTitle, "B")]);
        let first = scan(std::slice::from_ref(&dir), &[], &Progress::default()).unwrap();
        // What the cache says of a: different, though the file isn't. Unchanged
        // files are taken from it as they are.
        let mut known = first.songs.clone();
        known.iter_mut().find(|s| s.path == a).unwrap().title = "From the cache".into();
        std::fs::remove_file(&b).unwrap();
        let c = dir.join("c.wav");
        wav(&c, &[(ItemKey::TrackTitle, "C")]);
        let second = scan(std::slice::from_ref(&dir), &known, &Progress::default()).unwrap();
        let titles: Vec<&str> = second.songs.iter().map(|s| s.title.as_str()).collect();
        assert_eq!(titles, vec!["From the cache", "C"], "b is gone, c is new");

        let db = Db::memory();
        save_songs(&db, &[], &first.songs).unwrap();
        save_songs(&db, &first.songs, &second.songs).unwrap();
        assert_eq!(load_songs(&db), second.songs, "kept as read");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_folder_that_cannot_be_read_keeps_what_was_known() {
        let dir = temp("unplugged");
        let drive = dir.join("drive");
        wav(&drive.join("a.wav"), &[(ItemKey::TrackTitle, "A")]);
        let other = dir.join("other");
        wav(&other.join("b.wav"), &[]);
        let folders = vec![drive.clone(), other.clone()];
        let known = scan(&folders, &[], &Progress::default()).unwrap().songs;
        std::fs::remove_dir_all(&drive).unwrap();
        let lib = scan(&folders, &known, &Progress::default()).unwrap();
        assert_eq!(lib.songs.len(), 2, "the drive's songs stay");
        assert_eq!(lib.unreadable, vec![drive]);

        let progress = Progress::default();
        progress.cancel.store(true, Ordering::Relaxed);
        assert!(scan(&folders, &[], &progress).is_none(), "a cancelled scan gives nothing");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn untagged_albums_go_by_folder_and_many_artists_make_a_compilation() {
        let various = |path: &str, artist: &str| Song { album_artist: String::new(), ..song(path, "T", artist, "Hits 1999", 1) };
        let cd = |path: &str| Song { folder_album: true, album_artist: String::new(), ..song(path, "T", UNKNOWN_ARTIST, "CD1", 1) };
        let lib = Library::new(
            vec![various("/m/hits/1.mp3", "A"), various("/m/hits/2.mp3", "B"), cd("/m/x/CD1/1.mp3"), cd("/m/y/CD1/1.mp3")],
            Vec::new(),
            0,
        );
        assert_eq!(lib.albums.len(), 3, "one compilation; two folders called CD1 aren't one album");
        let hits = lib.albums.iter().find(|a| a.title == "Hits 1999").unwrap();
        assert_eq!((hits.artist.as_str(), hits.songs.len(), hits.compilation), (VARIOUS_ARTISTS, 2, true));
        let art = |path: &str| lib.art(lib.song(path).unwrap()).unwrap();
        assert_eq!(art("/m/hits/2.mp3"), art("/m/hits/1.mp3"), "one picture per album");
    }

    #[test]
    fn albums_and_artists_come_from_the_tags() {
        let mut feat = song("/m/b/2.mp3", "Two", "B", "Second", 2);
        feat.artists = vec!["B".into(), "Guest".into()];
        let disc2 = Song { disc: 2, ..song("/m/b/1.mp3", "Disc two", "B", "Second", 1) };
        let lib = Library::new(
            vec![disc2, feat, song("/m/b/0.mp3", "One", "B", "Second", 1), song("/m/a/1.mp3", "Solo", "björk", "First", 1)],
            Vec::new(),
            0,
        );
        let album = lib.album(&album_id("b", "SECOND")).expect("ids ignore case");
        let order: Vec<&str> = lib.album_songs(album).map(|s| s.title.as_str()).collect();
        assert_eq!(order, vec!["One", "Two", "Disc two"], "disc, then track");
        let names: Vec<&str> = lib.artists.iter().map(|a| a.name.as_str()).collect();
        assert_eq!(names, vec!["B", "björk", "Guest"], "A–Z");
        let guest = lib.artist("guest").unwrap();
        assert!(guest.albums.is_empty() && guest.appears_on.len() == 1);
        assert_eq!(lib.artist("bjork").unwrap().albums.len(), 1, "no accents in ids");
    }

    #[test]
    fn folding_drops_case_and_accents() {
        assert_eq!(fold(" Björk Guðmundsdóttir "), "bjork guðmundsdottir");
        assert_eq!(fold("ÉLAN"), "elan");
    }
}
