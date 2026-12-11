//! `dust.db`, next to the settings: what dust keeps that grows, and that later
//! features look things up in. That is the play history, the local files'
//! library and their likes. Settings, queues and the Crate stay in their files.
//!
//! The file never goes in a sync folder: a sync service copying it while it's
//! written would break it. Syncing between computers stays with the per-computer
//! log files of [`crate::ui::sync`]; what they bring in is added here.
//!
//! The schema is changed only by adding to [`MIGRATIONS`], never by editing one
//! already released.

use rusqlite::{Connection, ErrorCode};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

pub const FILE: &str = "dust.db";
/// Where the files the database replaced are put aside, in the settings folder
/// (not among the daily backups, which are each a whole day's to restore).
pub const BEFORE_DIR: &str = "before-database";
/// The database's daily copy, in the settings folder; a broken database is
/// replaced with it.
pub const BACKUP: &str = "backups/dust.db";

/// The schema, one step per version: `PRAGMA user_version` says how many ran.
const MIGRATIONS: &[&str] = &[
    // 1: the play history, the local library, local likes.
    "CREATE TABLE plays(
        id INTEGER PRIMARY KEY,
        at INTEGER NOT NULL,
        source TEXT NOT NULL,
        track_id TEXT NOT NULL,
        album_id TEXT NOT NULL,
        heard INTEGER NOT NULL,
        skipped INTEGER NOT NULL,
        flow TEXT,
        track TEXT NOT NULL,
        UNIQUE(at, source, track_id)
    );
    CREATE INDEX plays_by_source ON plays(source, at);
    CREATE INDEX plays_by_track ON plays(source, track_id);
    CREATE TABLE local_songs(
        path TEXT PRIMARY KEY,
        modified INTEGER NOT NULL,
        size INTEGER NOT NULL,
        title TEXT NOT NULL,
        artists TEXT NOT NULL,
        album_artist TEXT NOT NULL,
        album TEXT NOT NULL,
        folder_album INTEGER NOT NULL,
        track INTEGER NOT NULL,
        disc INTEGER NOT NULL,
        year INTEGER NOT NULL,
        genre TEXT NOT NULL,
        duration INTEGER NOT NULL,
        gain REAL,
        compilation INTEGER NOT NULL,
        cover TEXT
    );
    CREATE TABLE local_likes(
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        PRIMARY KEY(kind, id)
    );",
    // 2: local files' "Don't play this" (title and subtitle as the list shows them).
    "CREATE TABLE local_bans(
        kind TEXT NOT NULL,
        id TEXT NOT NULL,
        title TEXT NOT NULL,
        subtitle TEXT NOT NULL,
        at INTEGER NOT NULL,
        PRIMARY KEY(kind, id)
    );",
];

/// The database. Cheap to clone and share between threads; one statement or
/// transaction at a time.
#[derive(Clone)]
pub struct Db {
    conn: Arc<Mutex<Connection>>,
    /// Kept in a file (not in memory, for this run only).
    kept: bool,
}

impl Db {
    /// `dust.db` in `dir`, made or brought up to date. A file that isn't a
    /// database is put aside and the daily copy (or a new one) used; if there's
    /// still none to use (a newer dust's, the folder read-only), dust runs on one
    /// in memory.
    pub fn open(dir: &Path) -> Db {
        let path = dir.join(FILE);
        let _ = std::fs::create_dir_all(dir);
        let conn = match connect(&path) {
            Ok(conn) => Some(conn),
            Err(Failed::Newer(version)) => {
                log_warn!("{} is from a newer dust (schema {version}); keeping this run's in memory", path.display());
                None
            }
            Err(Failed::Sqlite(e)) if broken(&e) => {
                let aside = put_aside(&path);
                log_warn!("{} could not be read ({e}); put aside as {}", path.display(), aside.display());
                let copy = dir.join(BACKUP);
                if copy.is_file() {
                    match std::fs::copy(&copy, &path) {
                        Ok(_) => log_info!("starting from the daily copy"),
                        Err(e) => log_warn!("could not use the daily copy: {e}"),
                    }
                }
                match connect(&path) {
                    Ok(conn) => Some(conn),
                    // The copy no better: a new one.
                    Err(Failed::Sqlite(e)) if broken(&e) => {
                        put_aside(&path);
                        connect(&path).map_err(|e| log_warn!("could not start {}: {e}", path.display())).ok()
                    }
                    Err(e) => {
                        log_warn!("could not start {}: {e}", path.display());
                        None
                    }
                }
            }
            Err(e) => {
                log_warn!("could not open {}: {e}", path.display());
                None
            }
        };
        let kept = conn.is_some();
        Db { conn: Arc::new(Mutex::new(conn.unwrap_or_else(in_memory))), kept }
    }

    /// A database kept in memory only.
    pub fn memory() -> Db {
        Db { conn: Arc::new(Mutex::new(in_memory())), kept: false }
    }

    /// Whether it's kept in a file; when not, nothing written survives this run.
    pub fn kept(&self) -> bool {
        self.kept
    }

    /// Work with the connection, alone.
    pub fn with<T>(&self, f: impl FnOnce(&mut Connection) -> T) -> T {
        f(&mut self.conn.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Copy the database to `to` (written whole first, then put in place).
    pub fn back_up(&self, to: &Path) -> bool {
        if !self.kept {
            return false;
        }
        let mut part = to.as_os_str().to_owned();
        part.push(".part");
        let part = PathBuf::from(part);
        let _ = std::fs::remove_file(&part);
        let copied = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .map_err(|e| e.to_string())
            .and_then(|()| self.with(|c| c.execute("VACUUM INTO ?1", [part.to_string_lossy()])).map_err(|e| e.to_string()));
        match copied.and_then(|_| std::fs::rename(&part, to).map_err(|e| e.to_string())) {
            Ok(()) => true,
            Err(e) => {
                log_warn!("could not copy the database to {}: {e}", to.display());
                let _ = std::fs::remove_file(&part);
                false
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum Failed {
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("schema {0} is newer than this dust's")]
    Newer(i64),
}

fn connect(path: &Path) -> Result<Connection, Failed> {
    let mut conn = Connection::open(path)?;
    conn.busy_timeout(Duration::from_secs(5))?;
    // Reading what the file is reads it: a file that isn't a database fails here.
    conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    migrate(&mut conn)?;
    Ok(conn)
}

fn in_memory() -> Connection {
    let mut conn = Connection::open_in_memory().expect("SQLite opens a database in memory");
    migrate(&mut conn).expect("the schema applies to an empty database");
    conn
}

/// Run the steps of [`MIGRATIONS`] not yet run, each in a transaction of its own.
fn migrate(conn: &mut Connection) -> Result<(), Failed> {
    let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    let latest = MIGRATIONS.len() as i64;
    if version > latest {
        return Err(Failed::Newer(version));
    }
    for (done, step) in MIGRATIONS.iter().enumerate().skip(version.max(0) as usize) {
        let tx = conn.transaction()?;
        tx.execute_batch(step)?;
        tx.pragma_update(None, "user_version", done as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}

/// The file isn't a database, or is damaged (not merely locked or unreachable).
fn broken(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if matches!(f.code, ErrorCode::NotADatabase | ErrorCode::DatabaseCorrupt))
}

/// Rename a broken database (and its journal files) out of the way.
fn put_aside(path: &Path) -> PathBuf {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let aside = (0..)
        .map(|n| path.with_extension(if n == 0 { format!("db.broken-{stamp}") } else { format!("db.broken-{stamp}-{n}") }))
        .find(|p| !p.exists())
        .expect("a free name");
    if let Err(e) = std::fs::rename(path, &aside) {
        log_warn!("could not move {} aside: {e}", path.display());
    }
    for journal in ["-wal", "-shm"] {
        let mut file = path.as_os_str().to_owned();
        file.push(journal);
        let _ = std::fs::remove_file(PathBuf::from(file));
    }
    aside
}

/// Move `file` in the settings folder `dir` to [`BEFORE_DIR`], once what it held
/// is in the database (next to any copy put there before). If it can't be
/// moved it's removed, so it isn't read in again (and likes removed since come
/// back). False if it's still there.
pub fn move_aside(dir: &Path, file: &str) -> bool {
    let from = dir.join(file);
    let to = dir.join(BEFORE_DIR);
    let free = (0..100).map(|n| if n == 0 { to.join(file) } else { to.join(format!("{file}.{n}")) }).find(|p| !p.exists());
    let moved = std::fs::create_dir_all(&to)
        .and_then(|()| free.ok_or_else(|| std::io::Error::other("no free name")))
        .and_then(|free| std::fs::rename(&from, free));
    if let Err(e) = moved {
        log_warn!("could not move {file} aside ({e}); removing it, as what it held is in the database");
        if let Err(e) = std::fs::remove_file(&from) {
            log_warn!("could not remove {file} either: {e}");
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dust-db-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn version(db: &Db) -> i64 {
        db.with(|c| c.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap())
    }

    #[test]
    fn a_new_database_has_the_whole_schema_and_keeps_what_is_written() {
        let dir = dir("new");
        let db = Db::open(&dir);
        assert_eq!(version(&db), MIGRATIONS.len() as i64);
        db.with(|c| c.execute("INSERT INTO local_likes VALUES ('track', '/a.flac')", [])).unwrap();
        drop(db);
        let again = Db::open(&dir);
        assert_eq!(version(&again), MIGRATIONS.len() as i64, "nothing run twice");
        let likes: i64 = again.with(|c| c.query_row("SELECT count(*) FROM local_likes", [], |r| r.get(0))).unwrap();
        assert_eq!(likes, 1);
        assert_eq!(version(&Db::memory()), MIGRATIONS.len() as i64);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_older_database_is_brought_up_to_date_with_its_rows() {
        let dir = dir("older");
        std::fs::create_dir_all(&dir).unwrap();
        {
            let mut conn = Connection::open(dir.join(FILE)).unwrap();
            let tx = conn.transaction().unwrap();
            tx.execute_batch(MIGRATIONS[0]).unwrap();
            tx.pragma_update(None, "user_version", 1).unwrap();
            tx.execute("INSERT INTO local_likes VALUES ('track', '/a.flac')", []).unwrap();
            tx.commit().unwrap();
        }
        let db = Db::open(&dir);
        assert_eq!(version(&db), MIGRATIONS.len() as i64);
        let (likes, bans): (i64, i64) = db
            .with(|c| {
                c.query_row("SELECT (SELECT count(*) FROM local_likes), (SELECT count(*) FROM local_bans)", [], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
            })
            .unwrap();
        assert_eq!((likes, bans), (1, 0));
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_that_is_not_a_database_is_put_aside() {
        let dir = dir("broken");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(FILE), "not a database, but long enough to have a header of sorts in it").unwrap();
        let db = Db::open(&dir);
        assert_eq!(version(&db), MIGRATIONS.len() as i64, "a new one made");
        let aside =
            std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().contains("broken")).count();
        assert_eq!(aside, 1, "the old one kept to look at");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_broken_database_is_replaced_with_the_daily_copy() {
        let dir = dir("copy");
        let db = Db::open(&dir);
        assert!(db.kept());
        db.with(|c| c.execute("INSERT INTO local_likes VALUES ('track', '/a.flac')", [])).unwrap();
        assert!(db.back_up(&dir.join(BACKUP)));
        assert!(db.back_up(&dir.join(BACKUP)), "and again over yesterday's");
        drop(db);
        std::fs::write(dir.join(FILE), "not a database, but long enough to have a header of sorts in it").unwrap();
        let db = Db::open(&dir);
        let likes: i64 = db.with(|c| c.query_row("SELECT count(*) FROM local_likes", [], |r| r.get(0))).unwrap();
        assert_eq!((db.kept(), likes), (true, 1), "the copy's likes");
        assert!(!Db::memory().kept() && !Db::memory().back_up(&dir.join("x.db")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newer_dusts_database_is_left_alone() {
        let dir = dir("newer");
        Db::open(&dir).with(|c| c.pragma_update(None, "user_version", 99)).unwrap();
        let db = Db::open(&dir);
        assert_eq!(version(&db), MIGRATIONS.len() as i64, "this run's is in memory");
        assert!(!db.kept());
        db.with(|c| c.execute("INSERT INTO local_likes VALUES ('track', '/a.flac')", [])).unwrap();
        let file = Connection::open(dir.join(FILE)).unwrap();
        assert_eq!(file.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0)).unwrap(), 99, "the file untouched");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn files_replaced_are_moved_aside() {
        let dir = dir("aside");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("history.jsonl"), "x").unwrap();
        assert!(move_aside(&dir, "history.jsonl"));
        assert!(!dir.join("history.jsonl").exists() && dir.join(BEFORE_DIR).join("history.jsonl").exists());
        std::fs::write(dir.join("history.jsonl"), "y").unwrap();
        assert!(move_aside(&dir, "history.jsonl"), "again, after a downgrade and upgrade");
        assert_eq!(std::fs::read_to_string(dir.join(BEFORE_DIR).join("history.jsonl.1")).unwrap(), "y", "the first copy kept");
        assert!(!move_aside(&dir, "gone.json"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
