//! Noticing changes in the music folders: files added, changed, renamed or
//! deleted start a scan once the folders have been quiet for a moment (a copy of
//! a whole album is one scan, not hundreds).
//!
//! The watcher belongs to the [`Local`] it watches for and stops with it; its
//! thread only holds on to it weakly.

use super::{Inner, Local};
use notify::event::{MetadataKind, ModifyKind};
use notify::{Config, Event, EventKind, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, PoisonError, Weak};
use std::time::{Duration, Instant};

/// Quiet this long after a change before looking.
const QUIET: Duration = Duration::from_secs(3);
/// Changes that keep coming (a long copy) are looked at this often anyway.
const AT_MOST: Duration = Duration::from_secs(60);

/// Start watching `local`'s folders, off the UI thread (on Linux every folder
/// inside gets a watch of its own, which takes a while on a big library). If the
/// system can't, a scan still happens at start and with *Look for changes*.
pub fn start(local: &Local) {
    let folders = local.folders().to_vec();
    let local: Weak<Inner> = Arc::downgrade(&local.0);
    let spawned = std::thread::Builder::new().name("local-watch".into()).spawn(move || {
        let (tx, rx) = channel::<()>();
        let Some(watcher) = watch(&folders, move || {
            let _ = tx.send(());
        }) else {
            return;
        };
        // Kept with the folders, unless they were let go meanwhile.
        {
            let Some(inner) = local.upgrade() else { return };
            if inner.progress.cancel.load(Ordering::Relaxed) {
                return;
            }
            *inner.watcher.lock().unwrap_or_else(PoisonError::into_inner) = Some(watcher);
        }
        follow(&rx, &local);
    });
    if let Err(e) = spawned {
        log_warn!("local files: can't watch the folders: {e}");
    }
}

/// A watcher over `folders` calling `changed` on each change that matters; None
/// if none of them can be watched.
fn watch(folders: &[PathBuf], changed: impl Fn() + Send + 'static) -> Option<RecommendedWatcher> {
    let handler = move |event: notify::Result<Event>| match event {
        Ok(event) if matters(&event) => changed(),
        Ok(_) => {}
        Err(e) => log_warn!("local files: watching the folders: {e}"),
    };
    // Changes only: reads (the scan's, playing) aren't asked for, so they can't
    // crowd out the changes.
    let config = Config::default().with_event_kinds(EventKindMask::CORE);
    let mut watcher = RecommendedWatcher::new(handler, config).map_err(|e| log_warn!("local files: can't watch the folders: {e}")).ok()?;
    let mut watched = 0;
    for folder in folders {
        if removable(folder) {
            // Watching would keep the drive from being ejected (Windows).
            log_info!("local files: not watching {} (a removable drive)", folder.display());
            continue;
        }
        match watcher.watch(folder, RecursiveMode::Recursive) {
            Ok(()) => watched += 1,
            // Over the system's limit of watches (Linux): give them all back rather
            // than hold every one other apps could have, half working.
            Err(e) if matches!(e.kind, notify::ErrorKind::MaxFilesWatch) => {
                log_warn!("local files: too many folders to watch ({e}); use Look for changes");
                return None;
            }
            // Not there (a drive not plugged in): its music stays as it was.
            Err(e) => log_warn!("local files: can't watch {}: {e}", folder.display()),
        }
    }
    (watched > 0).then_some(watcher)
}

/// Look again after each burst of changes, until the watcher (and with it the
/// sender) is dropped or the folders are let go.
fn follow(rx: &Receiver<()>, local: &Weak<Inner>) {
    while rx.recv().is_ok() {
        if !settle(|wait| rx.recv_timeout(wait)) {
            return;
        }
        let Some(inner) = local.upgrade() else { return };
        Local(inner).rescan();
    }
}

/// On a drive that can be ejected (a USB stick, a card): Windows keeps a watched
/// folder open, which would keep it from being ejected safely.
#[cfg(windows)]
fn removable(folder: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Component;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let Some(Component::Prefix(prefix)) = folder.components().next() else { return false };
    // The drive's root (`E:\` for `E:\Music`) as a C string.
    let root: Vec<u16> = prefix.as_os_str().encode_wide().chain("\\".encode_utf16()).chain(std::iter::once(0)).collect();
    // SAFETY: `root` is a NUL-terminated UTF-16 string that outlives the call.
    // 2 is DRIVE_REMOVABLE.
    unsafe { GetDriveTypeW(windows::core::PCWSTR(root.as_ptr())) == 2 }
}

#[cfg(not(windows))]
fn removable(_folder: &Path) -> bool {
    false
}

/// Wait out a burst of changes: until [`QUIET`] passes without one, or
/// [`AT_MOST`] since it began. False if the watcher is gone.
fn settle(mut next: impl FnMut(Duration) -> Result<(), RecvTimeoutError>) -> bool {
    let began = Instant::now();
    loop {
        let left = AT_MOST.saturating_sub(began.elapsed());
        if left.is_zero() {
            return true;
        }
        match next(QUIET.min(left)) {
            Ok(()) => {}
            Err(RecvTimeoutError::Timeout) => return true,
            Err(RecvTimeoutError::Disconnected) => return false,
        }
    }
}

/// A change to the folders' files, or word that changes were missed (the system's
/// queue overflowed). Not a read, a Finder tag or last-opened date, nor the
/// system's own files (`.DS_Store`, `Thumbs.db`).
fn matters(event: &Event) -> bool {
    if event.need_rescan() {
        return true;
    }
    let attributes_only = matches!(
        event.kind,
        EventKind::Access(_) | EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended | MetadataKind::AccessTime))
    );
    !attributes_only && event.paths.iter().any(|p| !system_file(p))
}

fn system_file(path: &Path) -> bool {
    path.file_name().is_some_and(|n| {
        let name = n.to_string_lossy();
        name.starts_with('.') || name.eq_ignore_ascii_case("Thumbs.db") || name.eq_ignore_ascii_case("desktop.ini")
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, RemoveKind};
    use std::path::PathBuf;

    /// An event as the watcher would see it.
    fn event(kind: EventKind, paths: &[&str]) -> Event {
        Event { kind, paths: paths.iter().map(PathBuf::from).collect(), attrs: Default::default() }
    }

    #[test]
    fn changes_matter_reads_and_hidden_files_do_not() {
        assert!(matters(&event(EventKind::Create(CreateKind::File), &["/m/a.flac"])));
        assert!(matters(&event(EventKind::Modify(ModifyKind::Any), &["/m/a.flac"])));
        assert!(matters(&event(EventKind::Remove(RemoveKind::Folder), &["/m/album"])));
        assert!(!matters(&event(EventKind::Access(AccessKind::Any), &["/m/a.flac"])));
        assert!(!matters(&event(EventKind::Create(CreateKind::File), &["/m/.DS_Store"])));
        assert!(!matters(&event(EventKind::Create(CreateKind::File), &["/m/Thumbs.db"])));
        assert!(!matters(&event(EventKind::Modify(ModifyKind::Metadata(MetadataKind::Extended)), &["/m/a.flac"])));
        assert!(matters(&event(EventKind::Modify(ModifyKind::Metadata(MetadataKind::WriteTime)), &["/m/a.flac"])));
        let missed = Event::new(EventKind::Other).set_flag(notify::event::Flag::Rescan);
        assert!(matters(&missed), "changes were missed: look anyway");
    }

    #[test]
    fn a_burst_is_waited_out_until_quiet_or_long_enough() {
        // Three changes, then quiet.
        let mut left = 3;
        assert!(settle(|_| if left > 0 {
            left -= 1;
            Ok(())
        } else {
            Err(RecvTimeoutError::Timeout)
        }));
        assert_eq!(left, 0);
        // The watcher went away meanwhile.
        assert!(!settle(|_| Err(RecvTimeoutError::Disconnected)));
        // Waits ask for no more than what's left of AT_MOST.
        let mut asked = Vec::new();
        settle(|wait| {
            asked.push(wait);
            Err(RecvTimeoutError::Timeout)
        });
        assert_eq!(asked, [QUIET]);
    }

    #[test]
    fn a_file_added_to_a_folder_is_noticed() {
        let dir = std::env::temp_dir().join(format!("dust-watch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (tx, rx) = channel();
        let watcher = watch(std::slice::from_ref(&dir), move || {
            let _ = tx.send(());
        })
        .expect("watching");
        assert!(watch(&[dir.join("not there")], || {}).is_none(), "nothing to watch");
        std::fs::write(dir.join("new.mp3"), b"x").unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(10)).is_ok(), "noticed");
        drop(watcher);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
