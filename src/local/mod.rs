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
    /// Folders that couldn't be read (a drive not plugged in).
    pub unreadable: usize,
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
    /// The cache has been read (by the first scan, off the UI thread).
    cache_read: AtomicBool,
    progress: Progress,
    generation: AtomicU64,
}

/// The listener's music folders. Cheap to clone and share between threads.
#[derive(Clone)]
pub struct Local(Arc<Inner>);

impl Local {
    /// The folders; in the background, what the cache knows of them, then a
    /// scan for changes.
    pub fn open(folders: Vec<PathBuf>) -> Local {
        // Tests keep nothing in the listener's own settings folder.
        let data = if cfg!(test) { None } else { crate::settings::dir() };
        let local = Local::with_data(folders, data);
        local.rescan();
        local
    }

    fn with_data(folders: Vec<PathBuf>, data: Option<PathBuf>) -> Local {
        let likes = data.as_ref().map(|d| load_likes(&d.join(LIKES_FILE))).unwrap_or_default();
        Local(Arc::new(Inner {
            folders,
            data,
            library: RwLock::new(Arc::new(Library::default())),
            playlists: Mutex::new(Vec::new()),
            likes: Mutex::new(likes),
            scanning: AtomicBool::new(false),
            cache_read: AtomicBool::new(false),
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
    /// changed or gone; nothing if a scan is already going. The first one reads
    /// the cache first, so the music is there before the scan ends.
    pub fn rescan(&self) {
        if self.0.scanning.swap(true, Ordering::AcqRel) {
            return;
        }
        self.0.progress.found.store(0, Ordering::Relaxed);
        self.0.progress.done.store(0, Ordering::Relaxed);
        let me = self.clone();
        std::thread::spawn(move || {
            // Scanning ends however the thread does.
            struct Ended<'a>(&'a AtomicBool);
            impl Drop for Ended<'_> {
                fn drop(&mut self) {
                    self.0.store(false, Ordering::Release);
                }
            }
            let ended = Ended(&me.0.scanning);
            if !me.0.cache_read.swap(true, Ordering::AcqRel) {
                me.read_cache();
            }
            let started = std::time::Instant::now();
            let known = me.library();
            let Some(library) = library::scan(&me.0.folders, &known.songs, &me.0.progress) else {
                log_info!("local files: scan given up");
                return;
            };
            log_info!(
                "local files: {} songs, {} playlists, {} unplayable, {} folders unreadable, in {:.1} s",
                library.songs.len(),
                library.playlists.len(),
                library.unplayable,
                library.unreadable.len(),
                started.elapsed().as_secs_f64()
            );
            let songs_changed = library.songs != known.songs;
            if songs_changed && let Some(data) = &me.0.data {
                library::save_cache(&data.join(library::CACHE_FILE), &library.songs);
            }
            // Playlists made in dust while the scan ran stay; deleted ones stay gone.
            let playlists_changed = {
                let mut current = me.playlists();
                let mut merged: Vec<PathBuf> = library.playlists.iter().chain(current.iter()).filter(|p| p.exists()).cloned().collect();
                merged.sort();
                merged.dedup();
                let changed = merged != *current;
                *current = merged;
                changed
            };
            let changed =
                songs_changed || playlists_changed || library.unplayable != known.unplayable || library.unreadable != known.unreadable;
            *me.0.library.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(library);
            // Done before it's told, so whoever sees the new library sees no scan.
            drop(ended);
            if changed {
                me.0.generation.fetch_add(1, Ordering::AcqRel);
            }
        });
    }

    /// What the cache knows of these folders, in place of the empty library.
    fn read_cache(&self) {
        let Some(data) = &self.0.data else { return };
        let cached: Vec<_> = library::load_cache(&data.join(library::CACHE_FILE))
            .into_iter()
            // Only what's in these folders (they may have changed since).
            .filter(|s| self.0.folders.iter().any(|f| s.path.starts_with(f)))
            .collect();
        if cached.is_empty() {
            return;
        }
        *self.0.library.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(Library::new(cached, Vec::new(), 0));
        self.0.generation.fetch_add(1, Ordering::AcqRel);
    }

    /// Give up a scan going on (the folders are changing or being removed).
    pub fn stop(&self) {
        self.0.progress.cancel.store(true, Ordering::Relaxed);
    }

    pub fn scan_status(&self) -> ScanStatus {
        let library = self.library();
        ScanStatus {
            scanning: self.0.scanning.load(Ordering::Acquire),
            found: self.0.progress.found.load(Ordering::Relaxed),
            done: self.0.progress.done.load(Ordering::Relaxed),
            songs: library.songs.len(),
            unplayable: library.unplayable,
            unreadable: library.unreadable.len(),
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

/// Picture names: a picture file, or the first picture inside a music file.
pub const FILE_ART: &str = "file:";
pub const EMBEDDED_ART: &str = "embedded:";
/// Pictures of local files, as the cover loader is asked for them:
/// `local:<size>:<picture name>`.
const LOCAL_ART: &str = "local:";

/// The address the cover loader is given for a picture, `size` px across.
pub fn art_url(art: &Art, size: u32) -> String {
    format!("{LOCAL_ART}{size}:{}", art.as_str())
}

/// For an address from [`art_url`]: the size asked for, and the picture's bytes
/// (Ok(None) when there's none; Err when the file can't be read now). None for
/// any other address.
pub fn picture(url: &str) -> Option<(u32, std::io::Result<Option<Vec<u8>>>)> {
    let (size, name) = url.strip_prefix(LOCAL_ART)?.split_once(':')?;
    let size = size.parse().ok()?;
    let bytes = if let Some(path) = name.strip_prefix(FILE_ART) {
        std::fs::read(path).map(Some)
    } else {
        embedded_picture(Path::new(name.strip_prefix(EMBEDDED_ART)?))
    };
    Some((size, bytes))
}

/// The picture inside a music file, as its bytes. A file that trips the tag
/// reader up has none.
fn embedded_picture(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    use lofty::file::TaggedFileExt;
    let probe = lofty::probe::Probe::open(path).map_err(|e| std::io::Error::other(e.to_string()))?;
    let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let file = probe.read().ok()?;
        let pictures: Vec<_> = file.tags().iter().flat_map(|t| t.pictures()).collect();
        let front = pictures.iter().find(|p| p.pic_type() == lofty::picture::PictureType::CoverFront).or(pictures.first())?;
        Some(front.data().to_vec())
    }));
    Ok(found.unwrap_or_default())
}

/// The address the system's media controls get for a picture: local ones as a
/// `file://` URL (a picture inside a music file copied out once, to a temporary
/// file); others as they are.
pub fn for_system(url: String) -> Option<String> {
    let Some(rest) = url.strip_prefix(LOCAL_ART) else { return Some(url) };
    let (_, name) = rest.split_once(':')?;
    let path = match name.strip_prefix(FILE_ART) {
        Some(path) => PathBuf::from(path),
        None => {
            let source = Path::new(name.strip_prefix(EMBEDDED_ART)?);
            let mut hash = std::hash::DefaultHasher::new();
            std::hash::Hash::hash(source, &mut hash);
            let copy = std::env::temp_dir().join("dust-covers").join(format!("{:016x}", std::hash::Hasher::finish(&hash)));
            if !copy.exists() {
                let bytes = embedded_picture(source).ok()??;
                std::fs::create_dir_all(copy.parent()?).ok()?;
                std::fs::write(&copy, bytes).ok()?;
            }
            copy
        }
    };
    Some(file_url(&path))
}

/// `path` as a `file://` URL: escaped as URLs are, except on Windows, where the
/// media controls read the path after `file://` as it is.
fn file_url(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        return format!("file://{text}");
    }
    let mut url = String::from("file://");
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            url.push(char::from(b));
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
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
    fn pictures_are_read_from_their_files() {
        let dir = std::env::temp_dir().join(format!("dust-local-pictures-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cover = dir.join("my cover.jpg");
        std::fs::write(&cover, b"jpeg bytes").unwrap();
        let url = art_url(&Art::new(format!("{FILE_ART}{}", cover.display())).unwrap(), 336);
        let (size, bytes) = picture(&url).unwrap();
        assert_eq!((size, bytes.unwrap()), (336, Some(b"jpeg bytes".to_vec())));
        assert!(picture("https://cdn.example/x.jpg").is_none());
        let song = dir.join("a.wav");
        library::testing::wav(&song, &[]);
        let embedded = art_url(&Art::new(format!("{EMBEDDED_ART}{}", song.display())).unwrap(), 80);
        assert_eq!(picture(&embedded).unwrap().1.unwrap(), None, "a file without a picture");
        assert!(picture(&art_url(&Art::new(format!("{FILE_ART}/gone.jpg")).unwrap(), 80)).unwrap().1.is_err());
        #[cfg(not(windows))]
        assert_eq!(for_system(url).unwrap(), format!("file://{}", cover.display()).replace(' ', "%20"));
        assert_eq!(for_system("https://x/y.jpg".into()).as_deref(), Some("https://x/y.jpg"));
        assert_eq!(for_system(embedded), None, "no picture to copy out");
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
        // The next start has it from the cache before its scan.
        let next = Local::with_data(vec![music], Some(dir.clone()));
        next.read_cache();
        assert_eq!((next.library().songs.len(), next.scan_status().generation), (1, 1));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
