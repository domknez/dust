//! Music folders on this computer as a source: no account and no server. The
//! files' tags make the albums and artists; `.m3u` files in the folders are the
//! playlists; likes are kept in [`dust.db`](crate::db) (the music files are never
//! written to, except playlists made in dust).
//!
//! - [`library`]: finding the files, their tags, keeping them in the database
//! - [`catalog`]: home, albums, artists, search and mixes from the library
//! - [`flow`]: Flow, picked by what's liked, played and skipped
//! - [`playlists`]: reading and writing `.m3u` / `.m3u8` files
//! - [`source`]: the folders as a [`crate::source::Source`]
//! - [`watch`]: noticing changes in the folders, to look through them again
//!
//! Ids: a track's is its file's full path, so it means the same after a restart
//! and in other sources' play history; albums and artists are their names folded.

mod catalog;
mod flow;
mod library;
mod playlists;
mod source;
mod watch;

pub use library::UNKNOWN_ARTIST;
pub use source::ID;

use crate::db::Db;
use crate::model::{Art, Ban, BanEntry, Banned, Likeable, Likes, TrackId};
use library::{Library, Progress};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, RwLock};

/// Local likes' file before the database, next to the settings.
const OLD_LIKES_FILE: &str = "likes-local.json";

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
    /// Where the library and likes are kept; None in tests that keep nothing.
    db: Option<Db>,
    library: RwLock<Arc<Library>>,
    /// The playlist files: the last scan's, and those made or deleted since.
    playlists: Mutex<Vec<PathBuf>>,
    likes: Mutex<Likes>,
    /// "Don't play this", for these folders only.
    bans: Mutex<Banned>,
    scanning: AtomicBool,
    /// A change came while a scan was going: look again once it ends.
    again: AtomicBool,
    /// Watching the folders for changes; stops with the folders.
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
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
    /// scan for changes, and another each time they change.
    pub fn open(folders: Vec<PathBuf>, db: Db) -> Local {
        let local = Local::with_db(folders, Some(db));
        local.rescan();
        watch::start(&local);
        local
    }

    fn with_db(folders: Vec<PathBuf>, db: Option<Db>) -> Local {
        let likes = db.as_ref().map(load_likes).unwrap_or_default();
        let bans = db.as_ref().map(load_bans).unwrap_or_default();
        Local(Arc::new(Inner {
            folders,
            db,
            library: RwLock::new(Arc::new(Library::default())),
            playlists: Mutex::new(Vec::new()),
            likes: Mutex::new(likes),
            bans: Mutex::new(bans),
            scanning: AtomicBool::new(false),
            again: AtomicBool::new(false),
            watcher: Mutex::new(None),
            cache_read: AtomicBool::new(false),
            progress: Progress::default(),
            generation: AtomicU64::new(0),
        }))
    }

    /// For tests: a library already read, nothing kept on disk.
    #[cfg(test)]
    pub fn of(library: Library, folders: Vec<PathBuf>) -> Local {
        let local = Local::with_db(folders, None);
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
    /// changed or gone; if a scan is already going, once more after it. The first
    /// one reads the cache first, so the music is there before the scan ends.
    pub fn rescan(&self) {
        if self.0.scanning.swap(true, Ordering::AcqRel) {
            self.0.again.store(true, Ordering::Release);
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
            let first = !me.0.cache_read.swap(true, Ordering::AcqRel);
            if first {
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
            // Against what the database has (not what was shown): songs of
            // folders no longer used go, and a save that failed before is made good.
            if (songs_changed || first)
                && let Some(db) = &me.0.db
                && let Err(e) = library::save_songs(db, &library::load_songs(db), &library.songs)
            {
                log_warn!("local files: could not keep the library: {e}");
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
            if me.0.again.swap(false, Ordering::AcqRel) {
                me.rescan();
            }
        });
    }

    /// What the cache knows of these folders, in place of the empty library.
    fn read_cache(&self) {
        let Some(db) = &self.0.db else { return };
        let cached: Vec<_> = library::load_songs(db)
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

    /// Give up a scan going on and stop watching (the folders are changing or
    /// being removed).
    pub fn stop(&self) {
        self.0.watcher.lock().unwrap_or_else(PoisonError::into_inner).take();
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

    fn set_liked(&self, what: &Likeable, liked: bool) -> rusqlite::Result<()> {
        if let Some(db) = &self.0.db {
            let (kind, id) = like_key(what);
            db.with(|conn| {
                let sql = if liked {
                    "INSERT OR IGNORE INTO local_likes (kind, id) VALUES (?1, ?2)"
                } else {
                    "DELETE FROM local_likes WHERE kind = ?1 AND id = ?2"
                };
                conn.execute(sql, [kind, id])
            })?;
        }
        self.likes().set(what, liked);
        Ok(())
    }

    fn banned(&self) -> std::sync::MutexGuard<'_, Banned> {
        self.0.bans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Ban (or lift the ban on) a track or artist, shown in the list as the
    /// library names it.
    fn set_banned(&self, what: &Ban, banned: bool) -> rusqlite::Result<()> {
        let entry = self.ban_entry(what);
        if let Some(db) = &self.0.db {
            let (kind, id) = ban_key(what);
            db.with(|conn| {
                if banned {
                    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
                    conn.execute(
                        "INSERT OR REPLACE INTO local_bans (kind, id, title, subtitle, at) VALUES (?1, ?2, ?3, ?4, ?5)",
                        rusqlite::params![kind, id, entry.title, entry.subtitle, at as i64],
                    )
                } else {
                    conn.execute("DELETE FROM local_bans WHERE kind = ?1 AND id = ?2", [kind, id])
                }
            })?;
        }
        self.banned().set(entry, banned);
        Ok(())
    }

    /// A ban as the list shows it: the track's title and artist, the artist's name.
    fn ban_entry(&self, what: &Ban) -> BanEntry {
        let lib = self.library();
        let (title, subtitle) = match what {
            Ban::Track(id) => lib.song(id.as_str()).map(|s| (s.title.clone(), s.artists.join(", "))).unwrap_or_else(|| {
                (Path::new(id.as_str()).file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), String::new())
            }),
            Ban::Artist(id) => (lib.artist(id).map_or_else(|| id.clone(), |a| a.name.clone()), String::new()),
        };
        BanEntry { what: what.clone(), title, subtitle }
    }

    /// The plays of these folders' songs (none without a database).
    fn heard(&self, now: u64) -> std::collections::HashMap<String, flow::Heard> {
        let Some(db) = &self.0.db else { return Default::default() };
        db.with(|conn| flow::heard(conn, now)).unwrap_or_else(|e| {
            log_warn!("could not read the local plays: {e}");
            Default::default()
        })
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

/// How a like is kept: its kind and id.
fn like_key(what: &Likeable) -> (&'static str, &str) {
    match what {
        Likeable::Track(id) => ("track", id.as_str()),
        Likeable::Album(id) => ("album", id),
        Likeable::Artist(id) => ("artist", id),
    }
}

fn load_likes(db: &Db) -> Likes {
    let read = db.with(|conn| -> rusqlite::Result<Vec<(String, String)>> {
        let mut statement = conn.prepare("SELECT kind, id FROM local_likes")?;
        statement.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect()
    });
    let mut likes = Likes::default();
    for (kind, id) in read.unwrap_or_else(|e| {
        log_warn!("could not read the local likes: {e}");
        Vec::new()
    }) {
        match kind.as_str() {
            "track" => {
                likes.tracks.insert(TrackId::new(id));
            }
            "album" => {
                likes.albums.insert(id);
            }
            "artist" => {
                likes.artists.insert(id);
            }
            _ => {}
        }
    }
    likes
}

fn ban_key(what: &Ban) -> (&'static str, &str) {
    match what {
        Ban::Track(id) => ("track", id.as_str()),
        Ban::Artist(id) => ("artist", id),
    }
}

/// "Don't play this", the latest first.
fn load_bans(db: &Db) -> Banned {
    let read = db.with(|conn| -> rusqlite::Result<Vec<BanEntry>> {
        let mut statement = conn.prepare("SELECT kind, id, title, subtitle FROM local_bans ORDER BY at DESC, rowid DESC")?;
        let rows = statement.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get(2)?, r.get(3)?)))?;
        Ok(rows
            .filter_map(Result::ok)
            .filter_map(|(kind, id, title, subtitle)| {
                let what = match kind.as_str() {
                    "track" => Ban::Track(TrackId::new(id)),
                    "artist" => Ban::Artist(id),
                    _ => return None,
                };
                Some(BanEntry { what, title, subtitle })
            })
            .collect())
    });
    Banned::new(read.unwrap_or_else(|e| {
        log_warn!("could not read the local bans: {e}");
        Vec::new()
    }))
}

/// The library cache and likes kept in files before the database: moved into
/// it. The likes' file is put aside; the cache, which a scan makes again, deleted.
pub fn import_old(db: &Db, dir: &Path) {
    if !db.kept() {
        return;
    }
    let cache = dir.join(library::OLD_CACHE_FILE);
    if cache.is_file() {
        let songs = library::load_old_cache(&cache);
        match library::save_songs(db, &[], &songs) {
            Ok(()) => {
                log_info!("local files: {} songs moved into the database", songs.len());
                if let Err(e) = std::fs::remove_file(&cache) {
                    log_warn!("could not remove {}: {e}", cache.display());
                }
            }
            Err(e) => log_warn!("could not move the local library into the database: {e}"),
        }
    }
    let likes = dir.join(OLD_LIKES_FILE);
    if likes.is_file() {
        let old = match std::fs::read_to_string(&likes).map(|t| serde_json::from_str::<Value>(&t)) {
            Ok(Ok(old)) => old,
            Ok(Err(e)) => {
                log_warn!("{} isn't readable ({e}); left as it is", likes.display());
                return;
            }
            Err(e) => {
                log_warn!("could not read {}: {e}", likes.display());
                return;
            }
        };
        let ids = |k: &str| -> Vec<String> {
            old[k].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default()
        };
        let all: Vec<(&str, String)> = [("track", "tracks"), ("album", "albums"), ("artist", "artists")]
            .into_iter()
            .flat_map(|(kind, k)| ids(k).into_iter().map(move |id| (kind, id)))
            .collect();
        let saved = db.with(|conn| {
            let tx = conn.transaction()?;
            for (kind, id) in &all {
                tx.execute("INSERT OR IGNORE INTO local_likes (kind, id) VALUES (?1, ?2)", [kind, &id.as_str()])?;
            }
            tx.commit()
        });
        match saved {
            Ok(()) => {
                crate::db::move_aside(dir, OLD_LIKES_FILE);
            }
            Err(e) => log_warn!("could not move the local likes into the database: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folders_and_likes_are_kept() {
        let folders = vec![PathBuf::from("/Music"), PathBuf::from("D:\\Glazba")];
        assert_eq!(folders_from_json(&folders_to_json(&folders)), Some(folders));
        assert_eq!(folders_from_json("not json"), None);

        let db = Db::memory();
        let local = Local::with_db(vec![PathBuf::from("/Music")], Some(db.clone()));
        local.set_liked(&Likeable::Track(TrackId::new("/Music/a.flac")), true).unwrap();
        local.set_liked(&Likeable::Album("b\u{1f}x".into()), true).unwrap();
        local.set_liked(&Likeable::Artist("c".into()), true).unwrap();
        local.set_liked(&Likeable::Artist("c".into()), false).unwrap();
        let again = Local::with_db(vec![PathBuf::from("/Music")], Some(db));
        assert!(again.likes().contains(&Likeable::Track(TrackId::new("/Music/a.flac"))));
        assert!(again.likes().contains(&Likeable::Album("b\u{1f}x".into())));
        assert!(!again.likes().contains(&Likeable::Artist("c".into())), "unliked");
    }

    #[test]
    fn bans_are_kept_with_their_names_newest_first() {
        let db = Db::memory();
        let local = Local::with_db(vec![PathBuf::from("/Music")], Some(db.clone()));
        let song = Ban::Track(TrackId::new("/Music/x/Song Title.flac"));
        local.set_banned(&song, true).unwrap();
        local.set_banned(&Ban::Artist("abba".into()), true).unwrap();
        local.set_banned(&Ban::Artist("cher".into()), true).unwrap();
        local.set_banned(&Ban::Artist("cher".into()), false).unwrap();
        assert!(local.banned().contains(&song));
        let again = Local::with_db(vec![PathBuf::from("/Music")], Some(db));
        let entries: Vec<(Ban, String)> = again.banned().entries().iter().map(|e| (e.what.clone(), e.title.clone())).collect();
        assert_eq!(
            entries,
            vec![(Ban::Artist("abba".into()), "abba".into()), (song, "Song Title".into())],
            "the lifted one gone; a song not in the library named by its file"
        );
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
        let db = Db::memory();
        let local = Local::with_db(vec![music.clone()], Some(db.clone()));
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
        let next = Local::with_db(vec![music.clone()], Some(db.clone()));
        next.read_cache();
        assert_eq!((next.library().songs.len(), next.scan_status().generation), (1, 1));
        // Another folder in its place: the first scan drops the old folder's songs.
        let other = dir.join("other");
        library::testing::wav(&other.join("b.wav"), &[]);
        let moved = Local::with_db(vec![other], Some(db.clone()));
        moved.rescan();
        while moved.scan_status().generation == 0 || moved.scan_status().scanning {
            assert!(std::time::Instant::now() < deadline, "scan finishes");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let kept: Vec<PathBuf> = library::load_songs(&db).into_iter().map(|s| s.path).collect();
        assert_eq!(kept, vec![dir.join("other").join("b.wav")]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_old_cache_and_likes_move_into_the_database() {
        let dir = std::env::temp_dir().join(format!("dust-local-old-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let song = library::testing::song("/Music/a.flac", "A", "Artist", "Album", 1);
        let cache = serde_json::json!({ "version": 1, "songs": [{
            "path": "/Music/a.flac", "modified": 1, "size": 1, "title": "A", "artists": ["Artist"],
            "album_artist": "Artist", "album": "Album", "folder_album": false, "track": 1, "disc": 1,
            "year": 2000, "genre": "Rock", "duration": 200, "gain": null, "compilation": false, "cover": null }] });
        std::fs::write(dir.join(library::OLD_CACHE_FILE), cache.to_string()).unwrap();
        std::fs::write(dir.join(OLD_LIKES_FILE), r#"{"tracks":["/Music/a.flac"],"albums":["x"],"artists":[]}"#).unwrap();
        import_old(&Db::memory(), &dir);
        assert!(dir.join(OLD_LIKES_FILE).exists(), "nothing moved into a database that won't be kept");
        let db = Db::open(&dir);
        import_old(&db, &dir);
        assert_eq!(library::load_songs(&db), vec![song]);
        let likes = load_likes(&db);
        assert!(likes.contains(&Likeable::Track(TrackId::new("/Music/a.flac"))) && likes.contains(&Likeable::Album("x".into())));
        assert!(!dir.join(library::OLD_CACHE_FILE).exists(), "the cache is gone");
        assert!(dir.join(crate::db::BEFORE_DIR).join(OLD_LIKES_FILE).exists(), "the likes put aside");
        // Closed first: Windows doesn't remove an open file.
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
