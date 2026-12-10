//! Music folders on this computer as a source: no account and no server. The
//! files' tags make the albums and artists; `.m3u` files in the folders are the
//! playlists; likes are kept next to dust's settings (the music files are never
//! written to, except playlists made in dust).
//!
//! - [`library`]: finding the files, their tags, the cache of them
//! - [`catalog`]: home, albums, artists, search and radio from the library
//! - [`playlists`]: reading and writing `.m3u` / `.m3u8` files
//! - [`source`]: the folders as a [`crate::source::Source`]
//!
//! Ids: a track's is its file's full path, so it means the same after a restart
//! and in other sources' play history; albums and artists are their names folded.

mod catalog;
mod library;
mod playlists;
mod source;

pub use source::ID;

use crate::model::{Art, Likeable, Likes, TrackId};
use library::{Library, Progress};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

/// What dust keeps of local likes, next to the settings.
const LIKES_FILE: &str = "likes-local.json";

/// The music folders, as kept with the other logins: a JSON list of paths.
pub fn folders_to_json(folders: &[PathBuf]) -> String {
    Value::from(folders.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>()).to_string()
}

pub fn folders_from_json(text: &str) -> Option<Vec<PathBuf>> {
    let v: Value = serde_json::from_str(text).ok()?;
    Some(v.as_array()?.iter().filter_map(|f| f.as_str().map(PathBuf::from)).collect())
}

/// How the library's scan stands, for Settings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScanStatus {
    pub scanning: bool,
    /// Files found and read so far (while scanning).
    pub found: usize,
    pub done: usize,
    /// The library's size once scanned.
    pub songs: usize,
    pub unplayable: usize,
    /// Goes up each time a scan finishes, so pages can load again.
    pub generation: u64,
}

struct Inner {
    folders: Vec<PathBuf>,
    /// Where the cache and likes are kept; None in tests that keep nothing.
    data: Option<PathBuf>,
    library: RwLock<Arc<Library>>,
    /// The playlist files: the last scan's, and those made or deleted since.
    playlists: Mutex<Vec<PathBuf>>,
    likes: Mutex<Likes>,
    scanning: AtomicBool,
    progress: Progress,
    generation: AtomicU64,
}

/// The listener's music folders. Cheap to clone and share between threads.
#[derive(Clone)]
pub struct Local(Arc<Inner>);

impl Local {
    /// The folders, with what the cache knows of them right away; a scan for
    /// changes starts in the background.
    pub fn open(folders: Vec<PathBuf>) -> Local {
        // Tests keep nothing in the listener's own settings folder.
        let data = if cfg!(test) { None } else { crate::settings::dir() };
        let local = Local::with_data(folders, data);
        local.rescan();
        local
    }

    fn with_data(folders: Vec<PathBuf>, data: Option<PathBuf>) -> Local {
        let cached = data.as_ref().map(|d| library::load_cache(&d.join(library::CACHE_FILE))).unwrap_or_default();
        // Only what's in these folders (they may have changed since).
        let cached = cached.into_iter().filter(|s| folders.iter().any(|f| s.path.starts_with(f))).collect();
        let likes = data.as_ref().map(|d| load_likes(&d.join(LIKES_FILE))).unwrap_or_default();
        Local(Arc::new(Inner {
            folders,
            data,
            library: RwLock::new(Arc::new(Library::new(cached, Vec::new(), 0))),
            playlists: Mutex::new(Vec::new()),
            likes: Mutex::new(likes),
            scanning: AtomicBool::new(false),
            progress: Progress::default(),
            generation: AtomicU64::new(0),
        }))
    }

    /// For tests: a library already read, nothing kept on disk.
    #[cfg(test)]
    pub fn of(library: Library, folders: Vec<PathBuf>) -> Local {
        let local = Local::with_data(folders, None);
        *local.playlists() = library.playlists.clone();
        *local.0.library.write().unwrap() = Arc::new(library);
        local
    }

    pub fn folders(&self) -> &[PathBuf] {
        &self.0.folders
    }

    pub fn library(&self) -> Arc<Library> {
        self.0.library.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Look through the folders again (in the background) for files added,
    /// changed or gone; nothing if a scan is already going.
    pub fn rescan(&self) {
        if self.0.scanning.swap(true, Ordering::AcqRel) {
            return;
        }
        self.0.progress.found.store(0, Ordering::Relaxed);
        self.0.progress.done.store(0, Ordering::Relaxed);
        let me = self.clone();
        std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let known = me.library();
            let library = library::scan(&me.0.folders, &known.songs, &me.0.progress);
            log_info!(
                "local files: {} songs, {} playlists, {} unplayable, in {:.1} s",
                library.songs.len(),
                library.playlists.len(),
                library.unplayable,
                started.elapsed().as_secs_f64()
            );
            if let Some(data) = &me.0.data {
                library::save_cache(&data.join(library::CACHE_FILE), &library.songs);
            }
            *me.playlists() = library.playlists.clone();
            *me.0.library.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(library);
            me.0.generation.fetch_add(1, Ordering::AcqRel);
            me.0.scanning.store(false, Ordering::Release);
        });
    }

    pub fn scan_status(&self) -> ScanStatus {
        let library = self.library();
        ScanStatus {
            scanning: self.0.scanning.load(Ordering::Acquire),
            found: self.0.progress.found.load(Ordering::Relaxed),
            done: self.0.progress.done.load(Ordering::Relaxed),
            songs: library.songs.len(),
            unplayable: library.unplayable,
            generation: self.0.generation.load(Ordering::Acquire),
        }
    }

    /// The playlist files, as found and as changed in dust since.
    fn playlists(&self) -> std::sync::MutexGuard<'_, Vec<PathBuf>> {
        self.0.playlists.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn likes(&self) -> std::sync::MutexGuard<'_, Likes> {
        self.0.likes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_liked(&self, what: &Likeable, liked: bool) -> std::io::Result<()> {
        let mut likes = self.likes();
        likes.set(what, liked);
        match &self.0.data {
            Some(data) => save_likes(&data.join(LIKES_FILE), &likes),
            None => Ok(()),
        }
    }
}

/// The picture of a file: the cover next to it, else the one inside it (the
/// cover loader reads both; see `ui::covers`).
pub fn art_of(song: &library::Song) -> Option<Art> {
    match &song.cover {
        Some(cover) => Art::new(format!("{FILE_ART}{}", cover.to_string_lossy())),
        None => Art::new(format!("{EMBEDDED_ART}{}", song.path.to_string_lossy())),
    }
}

/// Picture names: a picture file, or the first picture inside a music file.
pub const FILE_ART: &str = "file:";
pub const EMBEDDED_ART: &str = "embedded:";

/// The picture inside a music file, as its bytes.
pub fn embedded_picture(path: &Path) -> Option<Vec<u8>> {
    use lofty::file::TaggedFileExt;
    let file = lofty::probe::Probe::open(path).ok()?.read().ok()?;
    let tags = file.primary_tag().into_iter().chain(file.tags());
    let pictures: Vec<_> = tags.flat_map(|t| t.pictures()).collect();
    let front = pictures.iter().find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront).or(pictures.first())?;
    Some(front.data().to_vec())
}

fn load_likes(path: &Path) -> Likes {
    let Some(v) = std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
        return Likes::default();
    };
    let strings = |k: &str| -> Vec<String> {
        v[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    Likes {
        tracks: strings("tracks").into_iter().map(TrackId::new).collect(),
        albums: strings("albums").into_iter().collect(),
        artists: strings("artists").into_iter().collect(),
    }
}

fn save_likes(path: &Path, likes: &Likes) -> std::io::Result<()> {
    fn sorted<'a>(set: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
        let mut set: Vec<&str> = set.collect();
        set.sort_unstable();
        set
    }
    let v = json!({
        "tracks": sorted(likes.tracks.iter().map(TrackId::as_str)),
        "albums": sorted(likes.albums.iter().map(String::as_str)),
        "artists": sorted(likes.artists.iter().map(String::as_str)),
    });
    crate::atomic_file::write(path, v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_likes_are_kept() {
        let folders = vec![PathBuf::from("/Music"), PathBuf::from("D:\\Glazba")];
        assert_eq!(folders_from_json(&folders_to_json(&folders)), Some(folders));
        assert_eq!(folders_from_json("not json"), None);

        let dir = std::env::temp_dir().join(format!("dust-local-likes-{}", std::process::id()));
        let local = Local::with_data(vec![PathBuf::from("/Music")], Some(dir.clone()));
        local.set_liked(&Likeable::Track(TrackId::new("/Music/a.flac")), true).unwrap();
        local.set_liked(&Likeable::Album("b\u{1f}x".into()), true).unwrap();
        let again = Local::with_data(vec![PathBuf::from("/Music")], Some(dir.clone()));
        assert!(again.likes().contains(&Likeable::Track(TrackId::new("/Music/a.flac"))));
        assert!(again.likes().contains(&Likeable::Album("b\u{1f}x".into())));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_scan_fills_the_library_and_says_so() {
        let dir = std::env::temp_dir().join(format!("dust-local-open-{}", std::process::id()));
        let music = dir.join("music");
        library::testing::wav(&music.join("a.wav"), &[]);
        let local = Local::with_data(vec![music.clone()], Some(dir.clone()));
        assert_eq!(local.scan_status().songs, 0);
        local.rescan();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while local.scan_status().generation == 0 {
            assert!(std::time::Instant::now() < deadline, "scan finishes");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let status = local.scan_status();
        assert_eq!((status.scanning, status.songs, status.found, status.done), (false, 1, 1, 1));
        // The next start has it straight away, from the cache.
        assert_eq!(Local::with_data(vec![music], Some(dir.clone())).library().songs.len(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
