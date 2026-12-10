//! Play history: every track heard, from every source, a row per play in
//! [`dust.db`](crate::db), kept for good. With a sync folder each play also goes to
//! this computer's file of the `history` [`Log`], and the other computers' files
//! are added to the database as they change. The side panel's *history* tab shows
//! the current source's, newest first, by day.

use crate::db::Db;
use crate::model::{Track, TrackId};
use crate::player::saved::{decode_track, encode_track};
use crate::player::{Flow, LastHeard, Played};
use crate::ui::sync::Log;
use rusqlite::{Connection, Row, params};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Plays kept in memory and in this computer's sync file: about a year of
/// listening, for shuffle, the new-to-you marks and release alerts. The database
/// keeps every one.
pub const KEEP: usize = 15_000;
/// This computer's sync file is rewritten with the last [`KEEP`] once it holds
/// this many lines.
const COMPACT_AT: usize = KEEP + 1000;
/// The history's file before the database, in the settings folder.
const OLD_FILE: &str = "history.jsonl";

/// One track heard.
#[derive(Clone, Debug, PartialEq)]
pub struct Play {
    /// The source's [`data_key`](crate::source::Source::data_key): which one (and
    /// which Deezer family member) played it.
    pub source: String,
    /// When it started, Unix seconds.
    pub at: u64,
    pub heard_secs: u64,
    pub skipped: bool,
    /// The endless Flow (or Radio) it came from.
    pub flow: Option<Flow>,
    pub track: Track,
}

impl Play {
    pub fn new(played: Played) -> Self {
        Play {
            source: played.source,
            at: played.started_unix,
            heard_secs: played.heard_secs,
            skipped: played.skipped,
            flow: played.flow,
            track: played.track,
        }
    }

    fn encode(&self) -> Value {
        json!({
            "source": self.source,
            "at": self.at,
            "heard": self.heard_secs,
            "skipped": self.skipped,
            "flow": self.flow.as_ref().map(flow_json),
            "track": slim(encode_track(&self.track)),
        })
    }

    fn decode(v: &Value) -> Option<Self> {
        Some(Play {
            source: v["source"].as_str()?.to_string(),
            at: v["at"].as_u64()?,
            heard_secs: v["heard"].as_u64().unwrap_or(0),
            skipped: v["skipped"].as_bool().unwrap_or(false),
            flow: decode_flow(&v["flow"]),
            track: decode_track(&v["track"])?,
        })
    }

    /// Add it to the database, unless it's there (the same play from another
    /// file, or a backup). How many rows were added: 0 or 1.
    fn insert(&self, conn: &Connection) -> rusqlite::Result<usize> {
        conn.prepare_cached(
            "INSERT OR IGNORE INTO plays (at, source, track_id, album_id, heard, skipped, flow, track)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            self.at as i64,
            self.source,
            self.track.id.as_str(),
            self.track.album_id,
            self.heard_secs as i64,
            self.skipped,
            self.flow.as_ref().map(|f| flow_json(f).to_string()),
            slim(encode_track(&self.track)).to_string(),
        ])
    }

    /// A row of `SELECT source, at, heard, skipped, flow, track`; None if its
    /// track can't be read.
    fn from_row(row: &Row) -> rusqlite::Result<Option<Self>> {
        let flow: Option<String> = row.get(4)?;
        let track: String = row.get(5)?;
        let Some(track) = serde_json::from_str(&track).ok().and_then(|t| decode_track(&t)) else { return Ok(None) };
        Ok(Some(Play {
            source: row.get(0)?,
            at: row.get::<_, i64>(1)?.max(0) as u64,
            heard_secs: row.get::<_, i64>(2)?.max(0) as u64,
            skipped: row.get(3)?,
            flow: flow.and_then(|f| serde_json::from_str(&f).ok()).and_then(|f| decode_flow(&f)),
            track,
        }))
    }
}

fn flow_json(flow: &Flow) -> Value {
    json!({ "mood": flow.mood })
}

fn decode_flow(v: &Value) -> Option<Flow> {
    v.as_object().map(|f| Flow { mood: f.get("mood").and_then(Value::as_str).map(str::to_string) })
}

/// A track as the history keeps it: without the Deezer stream token, which is most
/// of its size and expires anyway (playing it again fetches a fresh one).
fn slim(mut track: Value) -> Value {
    if let Some(token) = track.get_mut("token").filter(|t| t.is_string()) {
        *token = json!("");
    }
    track
}

/// The plays in log lines; unreadable ones are skipped.
fn decode_lines(lines: &[String]) -> Vec<Play> {
    lines.iter().filter_map(|l| serde_json::from_str(l).ok()).filter_map(|v| Play::decode(&v)).collect()
}

/// Add `plays` to the database in one go; how many weren't there.
fn insert_all<'a>(db: &Db, plays: impl IntoIterator<Item = &'a Play>) -> rusqlite::Result<usize> {
    db.with(|conn| {
        let tx = conn.transaction()?;
        let mut added = 0;
        for play in plays {
            added += play.insert(&tx)?;
        }
        tx.commit()?;
        Ok(added)
    })
}

/// The last [`KEEP`] plays, oldest first.
fn latest(db: &Db) -> rusqlite::Result<Vec<Play>> {
    db.with(|conn| {
        let mut statement =
            conn.prepare_cached("SELECT source, at, heard, skipped, flow, track FROM plays ORDER BY at DESC, id DESC LIMIT ?1")?;
        let rows = statement.query_map([KEEP as i64], Play::from_row)?;
        let mut plays: Vec<Play> = rows.filter_map(|r| r.transpose()).collect::<rusqlite::Result<_>>()?;
        plays.reverse();
        Ok(plays)
    })
}

/// A sync file as last added to the database: its size and when it changed.
type Stamp = (u64, Option<SystemTime>);

/// Add to the database the sync files changed since they were last added
/// (`seen`). This computer's own is read once: what it gets later is already in
/// the database.
fn add_synced(db: &Db, log: &Log, seen: &mut HashMap<PathBuf, Stamp>) {
    let own = log.own();
    for (file, len, modified) in log.stamp() {
        let stamp = (len, modified);
        let wanted = if own.as_ref() == Some(&file) { !seen.contains_key(&file) } else { seen.get(&file) != Some(&stamp) };
        if !wanted {
            continue;
        }
        let Some(lines) = crate::ui::sync::read_file(&file) else { continue };
        match insert_all(db, &decode_lines(&lines)) {
            Ok(_) => {
                seen.insert(file, stamp);
            }
            Err(e) => log_warn!("could not add the plays of {}: {e}", file.display()),
        }
    }
}

/// The plays in a backup's `history.jsonl` in `dir`.
pub fn read_backup(dir: &Path) -> Vec<Play> {
    decode_lines(&Log::new("history", Some(dir), None).read())
}

/// The history kept in `history.jsonl` before the database: added to it, and the
/// file put aside. Left as it is if it can't be read, or the database is only in
/// memory.
pub fn import_old(db: &Db, dir: &Path) {
    let file = dir.join(OLD_FILE);
    if !db.kept() || !file.is_file() {
        return;
    }
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) => {
            log_warn!("could not read {} to move it into the database: {e}", file.display());
            return;
        }
    };
    let plays = decode_lines(&text.lines().map(str::to_string).collect::<Vec<_>>());
    match insert_all(db, &plays) {
        Ok(added) => {
            log_info!("history: {added} plays moved into the database");
            crate::db::move_aside(dir, OLD_FILE);
        }
        Err(e) => log_warn!("could not move the history into the database: {e}"),
    }
}

/// The plays kept in memory, oldest first, and the log they're synced through.
pub struct Plays {
    plays: Vec<Play>,
    /// The tracks and albums in `plays`, by source (a Deezer family member's apart).
    heard: HashMap<String, Heard>,
    db: Db,
    log: Log,
    /// The sync files as last added to the database.
    seen: HashMap<PathBuf, Stamp>,
    /// The plays here are the database's: until they are (it couldn't be read),
    /// this computer's sync file isn't written afresh from them.
    read: bool,
    /// Lines in this computer's sync file, to know when to compact it.
    lines: usize,
    /// A play that couldn't be written to the sync file (the folder unreachable):
    /// the file is written afresh before it is read again, so the play isn't lost.
    unsaved: bool,
    /// Goes up with every change, so views can keep what they work out from the
    /// plays until it does.
    revision: u64,
}

impl Plays {
    /// The history in `db`, with what the other computers' sync files add.
    pub fn load(db: Db, log: Log) -> Self {
        let mut plays = Plays {
            plays: Vec::new(),
            heard: HashMap::new(),
            db,
            log,
            seen: HashMap::new(),
            read: false,
            lines: 0,
            unsaved: false,
            revision: 0,
        };
        plays.reread();
        plays.revision = 0;
        plays
    }

    /// Read the history again (another computer added to it). Plays not yet
    /// written to the sync file are written first; while they can't be, what's
    /// here is kept as it is.
    pub fn reload(&mut self) {
        if self.unsaved && self.read {
            self.rewrite();
            if self.unsaved {
                return;
            }
        }
        self.reread();
    }

    /// Add what the sync files bring, and take the latest plays from the
    /// database; if it can't be read, what's here stays.
    fn reread(&mut self) {
        if self.log.syncing() {
            add_synced(&self.db, &self.log, &mut self.seen);
        }
        let plays = match latest(&self.db) {
            Ok(plays) => plays,
            Err(e) => {
                log_warn!("could not read the play history: {e}");
                return;
            }
        };
        let mut heard = HashMap::<String, Heard>::new();
        plays.iter().for_each(|p| heard.entry(p.source.clone()).or_default().add(p));
        self.plays = plays;
        self.heard = heard;
        self.read = true;
        self.lines = if self.log.syncing() { self.log.own_lines() } else { 0 };
        self.revision += 1;
    }

    /// Sync the history through `log` from now on (or stop syncing it), starting
    /// its file with what's kept here.
    pub fn move_to(&mut self, log: Log) {
        self.log = log;
        self.rewrite();
        self.reload();
    }

    /// Keep `play`.
    pub fn record(&mut self, play: Play) {
        self.revision += 1;
        if let Err(e) = self.db.with(|conn| play.insert(conn)) {
            log_warn!("could not keep a play: {e}");
        }
        let line = play.encode().to_string();
        self.heard.entry(play.source.clone()).or_default().add(&play);
        let at = self.plays.partition_point(|p| p.at <= play.at);
        self.plays.insert(at, play);
        self.keep_latest();
        if !self.log.syncing() {
            return;
        }
        if self.read && (self.unsaved || self.lines + 1 >= COMPACT_AT) {
            self.rewrite();
        } else if self.log.append(&line) {
            self.lines += 1;
        } else {
            self.unsaved = true;
        }
    }

    /// Keep the last [`KEEP`] plays; the tracks and albums of those dropped are no
    /// longer heard, as they wouldn't be after a restart.
    fn keep_latest(&mut self) {
        let Some(over) = self.plays.len().checked_sub(KEEP).filter(|&n| n > 0) else { return };
        for dropped in self.plays.drain(..over) {
            if let Some(heard) = self.heard.get_mut(&dropped.source) {
                heard.remove(&dropped);
            }
        }
    }

    /// The plays kept, as log lines, oldest first.
    pub fn lines(&self) -> Vec<String> {
        self.plays.iter().map(|p| p.encode().to_string()).collect()
    }

    /// Write this computer's sync file afresh with what's kept.
    fn rewrite(&mut self) {
        if !self.log.syncing() {
            self.unsaved = false;
            return;
        }
        if !self.read {
            return;
        }
        self.unsaved = !self.log.rewrite(&self.lines());
        if !self.unsaved {
            self.lines = self.plays.len();
        }
    }

    /// The plays of `source`, oldest first.
    pub fn oldest_first(&self, source: &str) -> Vec<&Play> {
        self.plays.iter().filter(|p| p.source == source).collect()
    }

    /// The plays of `source`, newest first.
    pub fn of(&self, source: &str) -> impl Iterator<Item = &Play> {
        self.plays.iter().rev().filter(move |p| p.source == source)
    }

    /// Whether `id` was played before from `source` (on any computer; the plays kept).
    pub fn has_heard(&self, source: &str, id: &TrackId) -> bool {
        self.heard.get(source).is_some_and(|h| h.tracks.contains_key(id))
    }

    /// Whether a track of album `id` was played before from `source`.
    pub fn has_heard_album(&self, source: &str, id: &str) -> bool {
        self.heard.get(source).is_some_and(|h| h.albums.contains_key(id))
    }

    /// When each track played from `source` was last heard.
    pub fn last_heard(&self, source: &str) -> LastHeard {
        self.heard.get(source).map(|h| h.last.clone()).unwrap_or_default()
    }

    pub fn len(&self) -> usize {
        self.plays.len()
    }

    /// See [`Plays::revision`](Plays): changes whenever the plays do.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn log(&self) -> &Log {
        &self.log
    }

    /// Add the plays of a backup that aren't here.
    pub fn restore(&mut self, backup: &[Play]) {
        match insert_all(&self.db, backup) {
            Ok(0) => {}
            Ok(_) => {
                self.reread();
                // Into the sync file too, for the other computers.
                self.rewrite();
            }
            Err(e) => log_warn!("could not restore the plays: {e}"),
        }
    }
}

/// The tracks and albums of the plays kept, with how many plays each has, so
/// dropping a play forgets its track only with its last play.
#[derive(Default)]
struct Heard {
    tracks: HashMap<TrackId, usize>,
    albums: HashMap<String, usize>,
    /// When each track in `tracks` was last heard. Plays are dropped oldest first,
    /// so dropping one never makes a track's last play an earlier one.
    last: LastHeard,
}

impl Heard {
    fn add(&mut self, play: &Play) {
        *self.tracks.entry(play.track.id.clone()).or_default() += 1;
        let last = self.last.entry(play.track.id.clone()).or_default();
        *last = (*last).max(play.at);
        if !play.track.album_id.is_empty() {
            *self.albums.entry(play.track.album_id.clone()).or_default() += 1;
        }
    }

    fn remove(&mut self, play: &Play) {
        fn forget<K: std::hash::Hash + Eq>(counts: &mut HashMap<K, usize>, key: &K) {
            if let Some(n) = counts.get_mut(key) {
                *n -= 1;
                if *n == 0 {
                    counts.remove(key);
                }
            }
        }
        forget(&mut self.tracks, &play.track.id);
        forget(&mut self.albums, &play.track.album_id);
        if !self.tracks.contains_key(&play.track.id) {
            self.last.remove(&play.track.id);
        }
    }
}

/// "Flow", "Flow · chill", "Flow · classicrock" (a server's Radio with `radio`).
pub fn flow_label(flow: &Flow, radio: bool) -> String {
    let name = if radio { "Radio" } else { "Flow" };
    match &flow.mood {
        Some(mood) => format!("{name} · {}", mood.strip_prefix(crate::model::GENRE_FLOW).unwrap_or(mood).replace(['-', '_'], " ")),
        None => name.to_string(),
    }
}

/// When plays happened, as the history shows it: by local day, and the time of day.
pub mod when {
    use jiff::civil::Date;
    use jiff::tz::TimeZone;
    use jiff::{Timestamp, Zoned};

    pub use jiff::tz::TimeZone as Zone;

    /// This computer's time zone.
    pub fn zone() -> TimeZone {
        TimeZone::system()
    }

    fn local(unix: u64, zone: &TimeZone) -> Option<Zoned> {
        Some(Timestamp::from_second(unix as i64).ok()?.to_zoned(zone.clone()))
    }

    /// The local day `unix` falls on.
    pub fn day(unix: u64, zone: &TimeZone) -> Option<Date> {
        local(unix, zone).map(|z| z.date())
    }

    /// "21:47".
    pub fn clock(unix: u64, zone: &TimeZone) -> String {
        local(unix, zone).map(|z| z.strftime("%H:%M").to_string()).unwrap_or_default()
    }

    /// "Today", "Yesterday", "Monday" within the week, then "Sat 8 Nov" ("8 Nov
    /// 2025" in another year).
    pub fn day_name(day: Date, today: Date) -> String {
        match (today - day).get_days() {
            0 => "Today".into(),
            1 => "Yesterday".into(),
            2..=6 => day.strftime("%A").to_string(),
            _ if day.year() == today.year() => day.strftime("%a %-d %b").to_string(),
            _ => day.strftime("%-d %b %Y").to_string(),
        }
    }

    pub fn today(zone: &TimeZone) -> Date {
        Zoned::now().with_time_zone(zone.clone()).date()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DeezerSong, Origin, TrackId};
    use std::path::{Path, PathBuf};

    fn track(id: u64) -> Track {
        Track::test(id)
    }

    fn play(source: &str, id: u64) -> Play {
        Play { source: source.into(), at: 1_700_000_000 + id, heard_secs: 30, skipped: id.is_multiple_of(2), flow: None, track: track(id) }
    }

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("dust-plays-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn log(dir: &Path) -> Log {
        Log::new("history", Some(dir), None)
    }

    /// A computer syncing through `root`, with its own database.
    fn computer(root: &Path, device: &str) -> Plays {
        use crate::ui::sync::SyncDir;
        Plays::load(Db::open(&root.join(device)), Log::new("history", Some(&root.join(device)), Some(&SyncDir::new(root, device))))
    }

    fn rows(db: &Db) -> i64 {
        db.with(|c| c.query_row("SELECT count(*) FROM plays", [], |r| r.get(0))).unwrap()
    }

    #[test]
    fn plays_survive_a_restart() {
        let dir = dir("restart");
        let mut plays = Plays::load(Db::open(&dir), log(&dir));
        plays.record(play("deezer", 1));
        let mut flow = play("deezer", 2);
        flow.flow = Some(Flow { mood: Some("chill".into()) });
        plays.record(flow.clone());
        plays.record(play("navidrome", 3));
        drop(plays);
        let again = Plays::load(Db::open(&dir), log(&dir));
        assert_eq!(again.of("deezer").cloned().collect::<Vec<_>>(), [flow, play("deezer", 1)], "newest first, this source's");
        assert_eq!(again.of("navidrome").count(), 1);
        assert!(!dir.join(OLD_FILE).exists(), "no file besides the database when not syncing");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stream_tokens_are_not_kept() {
        let mut heard = play("deezer", 1);
        heard.track.origin = Origin::Deezer(DeezerSong { token: "a-long-token".into(), fallback: None });
        let line = heard.encode().to_string();
        assert!(!line.contains("a-long-token"));
        let back = Play::decode(&serde_json::from_str(&line).unwrap()).unwrap();
        assert_eq!(back.track.origin, Origin::Deezer(DeezerSong { token: String::new(), fallback: None }));
        let db = Db::memory();
        Plays::load(db.clone(), Log::default()).record(heard);
        let kept: String = db.with(|c| c.query_row("SELECT track FROM plays", [], |r| r.get(0))).unwrap();
        assert!(!kept.contains("a-long-token"));
    }

    #[test]
    fn the_database_keeps_every_play_and_memory_the_last() {
        let db = Db::memory();
        let mut plays = Plays::load(db.clone(), Log::default());
        for id in 0..(KEEP as u64 + 5) {
            plays.record(play("deezer", id));
        }
        assert_eq!(plays.of("deezer").count(), KEEP);
        assert_eq!(plays.of("deezer").next().map(|p| p.track.id.clone()), Some(TrackId::from(KEEP as u64 + 4)));
        assert!(!plays.has_heard("deezer", &TrackId::from(0)), "the oldest, dropped, isn't heard any more");
        assert!(plays.has_heard("deezer", &TrackId::from(KEEP as u64 + 4)));
        assert_eq!(rows(&db), KEEP as i64 + 5, "every play is in the database");
        assert_eq!(Plays::load(db, Log::default()).len(), KEEP);
    }

    #[test]
    fn the_sync_file_is_compacted() {
        let root = dir("compact");
        std::fs::create_dir_all(&root).unwrap();
        let mut plays = computer(&root, "Air-0001");
        for id in 0..(COMPACT_AT as u64 + 5) {
            plays.record(play("deezer", id));
        }
        let lines = std::fs::read_to_string(root.join("dust/history-Air-0001.jsonl")).unwrap().lines().count();
        assert!(lines < COMPACT_AT, "the file was compacted, {lines} lines");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn every_computers_plays_are_merged_once() {
        let root = dir("two");
        std::fs::create_dir_all(&root).unwrap();
        let mut air = computer(&root, "Air-0001");
        let mut imac = computer(&root, "iMac-0002");
        air.record(play("deezer", 3));
        imac.record(play("deezer", 1));
        imac.record(play("deezer", 5));
        air.reload();
        let order: Vec<_> = air.of("deezer").map(|p| p.track.id.to_string()).collect();
        assert_eq!(order, ["5", "3", "1"], "newest first, across computers");
        air.rewrite();
        imac.reload();
        assert_eq!(imac.len(), 3, "a play in two files is one play");
        assert_eq!(rows(&imac.db), 3);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_sync_files_that_changed_are_read_again() {
        let root = dir("seen");
        std::fs::create_dir_all(&root).unwrap();
        let mut air = computer(&root, "Air-0001");
        let mut imac = computer(&root, "iMac-0002");
        imac.record(play("deezer", 1));
        air.reload();
        assert_eq!(air.len(), 1);
        // A play only in the database's eyes gone: unchanged files aren't read again.
        air.db.with(|c| c.execute("DELETE FROM plays", [])).unwrap();
        air.reload();
        assert_eq!(air.len(), 0, "nothing read again");
        imac.record(play("deezer", 2));
        air.reload();
        assert_eq!(air.len(), 2, "the changed file read whole");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn plays_made_while_the_sync_folder_is_away_are_kept() {
        use crate::ui::sync::SyncDir;
        let root = dir("away");
        let log = Log::new("history", None, Some(&SyncDir::new(&root, "Air-0001")));
        let mut plays = Plays::load(Db::memory(), log.clone());
        plays.record(play("deezer", 1));
        plays.reload();
        assert_eq!(plays.len(), 1, "a reload while it can't be written keeps it");
        std::fs::create_dir_all(&root).unwrap();
        plays.reload();
        assert_eq!(plays.len(), 1, "and writes it once the folder is back");
        assert_eq!(Plays::load(Db::memory(), log).len(), 1, "another computer gets it");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_backup_brings_back_the_plays_missing() {
        let dir = dir("restore");
        let backup: Vec<Play> = [1, 2, 3].into_iter().map(|id| play("deezer", id)).collect();
        crate::ui::sync::write_lines(
            &dir.join("backup").join("history.jsonl"),
            &backup.iter().map(|p| p.encode().to_string()).collect::<Vec<_>>(),
        );
        let db = Db::memory();
        let mut plays = Plays::load(db.clone(), log(&dir));
        plays.record(play("deezer", 2));
        let before = plays.revision();
        plays.restore(&read_backup(&dir.join("backup")));
        let ids: Vec<_> = plays.oldest_first("deezer").iter().map(|p| p.track.id.to_string()).collect();
        assert_eq!(ids, ["1", "2", "3"], "each once, in time order");
        assert!(plays.revision() > before && plays.has_heard("deezer", &TrackId::from(3)));
        assert_eq!(rows(&db), 3, "and kept");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_old_history_file_moves_into_the_database() {
        let dir = dir("old");
        std::fs::create_dir_all(&dir).unwrap();
        let good = play("deezer", 1).encode().to_string();
        std::fs::write(dir.join(OLD_FILE), format!("not json\n{good}\n{{\"source\":\"deezer\"}}\n")).unwrap();
        import_old(&Db::memory(), &dir);
        assert!(dir.join(OLD_FILE).exists(), "left for a database that will be kept");
        let db = Db::open(&dir);
        import_old(&db, &dir);
        assert_eq!(rows(&db), 1, "unreadable lines skipped");
        assert!(!dir.join(OLD_FILE).exists() && dir.join(crate::db::BEFORE_DIR).join(OLD_FILE).exists(), "the file put aside");
        import_old(&db, &dir);
        assert_eq!(Plays::load(db, log(&dir)).of("deezer").count(), 1, "once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn days_have_names() {
        use jiff::civil::date;
        let today = date(2026, 11, 16);
        assert_eq!(when::day_name(today, today), "Today");
        assert_eq!(when::day_name(date(2026, 11, 15), today), "Yesterday");
        assert_eq!(when::day_name(date(2026, 11, 12), today), "Thursday");
        assert_eq!(when::day_name(date(2026, 11, 8), today), "Sun 8 Nov");
        assert_eq!(when::day_name(date(2025, 12, 31), today), "31 Dec 2025");
    }
}
