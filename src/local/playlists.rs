//! Playlists as `.m3u` / `.m3u8` files in the music folders, so other players
//! read the same ones. Entries are paths relative to the playlist file (or full
//! paths, or `file://` URLs); its title is its `#PLAYLIST:` line, else its name.
//!
//! Changing a playlist keeps what dust doesn't read as it was: web streams,
//! other players' directives, entries it can't find, a Latin-1 file's encoding.
//! New playlists are UTF-8 `.m3u8` files with relative paths, under `Playlists/`
//! in the first music folder.

use std::path::{Component, Path, PathBuf};

/// The folder new playlists go in, inside the first music folder.
pub const FOLDER: &str = "Playlists";

/// One entry and the directives written before it (`#EXTINF`, `#EXTGRP`, ...),
/// as they were.
#[derive(Clone, Debug, PartialEq)]
struct Block {
    lines: Vec<String>,
    /// Where the entry is on this computer; None for a web stream.
    path: Option<PathBuf>,
}

/// A playlist file as read: its title and entries, and everything else in it.
#[derive(Debug, PartialEq)]
pub struct M3u {
    path: PathBuf,
    pub title: String,
    /// The title was written in it (or is to be).
    titled: bool,
    /// Directives before the first entry, and after the last.
    head: Vec<String>,
    tail: Vec<String>,
    blocks: Vec<Block>,
    /// Written in Latin-1 (old `.m3u` files), not UTF-8.
    latin1: bool,
}

impl M3u {
    /// A new playlist file at `path`.
    pub fn new(path: &Path, title: &str) -> M3u {
        M3u {
            path: path.to_path_buf(),
            title: one_line(title),
            titled: true,
            head: Vec::new(),
            tail: Vec::new(),
            blocks: Vec::new(),
            latin1: false,
        }
    }

    pub fn read(path: &Path) -> std::io::Result<M3u> {
        let bytes = std::fs::read(path)?;
        // `.m3u` was Latin-1 once; anything that isn't UTF-8 is read as that.
        Ok(match String::from_utf8(bytes) {
            Ok(text) => M3u::parse(&text, path, false),
            Err(e) => M3u::parse(&e.into_bytes().iter().map(|&b| char::from(b)).collect::<String>(), path, true),
        })
    }

    fn parse(text: &str, path: &Path, latin1: bool) -> M3u {
        let dir = path.parent().unwrap_or(Path::new(""));
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut m = M3u { latin1, titled: false, ..M3u::new(path, &name) };
        let mut pending = Vec::new();
        for line in text.lines() {
            let line = line.trim_end_matches('\r').trim_start_matches('\u{feff}');
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed == "#EXTM3U" {
                continue;
            }
            if let Some(title) = trimmed.strip_prefix("#PLAYLIST:") {
                if !title.trim().is_empty() {
                    m.title = title.trim().to_string();
                    m.titled = true;
                }
            } else if trimmed.starts_with('#') {
                pending.push(line.to_string());
            } else {
                pending.push(line.to_string());
                m.blocks.push(Block { lines: std::mem::take(&mut pending), path: entry_path(trimmed, dir) });
            }
        }
        // Directives before the first entry other than its own (`#EXTINF`,
        // `#EXTGRP`, ...) belong to the file.
        if let Some(first) = m.blocks.first_mut() {
            let leading =
                first.lines.iter().take_while(|l| l.starts_with('#') && !l.starts_with("#EXTINF") && !l.starts_with("#EXTGRP")).count();
            m.head = first.lines.drain(..leading).collect();
        }
        m.tail = pending;
        m
    }

    /// Its entries on this computer, in order, as full paths.
    pub fn entries(&self) -> impl Iterator<Item = &Path> {
        self.blocks.iter().filter_map(|b| b.path.as_deref())
    }

    /// Keep the entries `keep` says yes to (web streams always stay).
    pub fn retain(&mut self, mut keep: impl FnMut(&Path) -> bool) {
        self.blocks.retain(|b| b.path.as_deref().is_none_or(&mut keep));
    }

    /// Add an entry with its length and name, as a path from the playlist's folder.
    pub fn push(&mut self, entry: &Path, secs: u32, name: &str) {
        let dir = self.path.parent().unwrap_or(Path::new(""));
        let lines = vec![format!("#EXTINF:{secs},{}", one_line(name)), relative(dir, entry).to_string_lossy().into_owned()];
        self.blocks.push(Block { lines, path: Some(entry.to_path_buf()) });
    }

    pub fn set_title(&mut self, title: &str) {
        self.title = one_line(title);
        self.titled = true;
    }

    fn text(&self) -> String {
        let mut text = String::from("#EXTM3U\n");
        if self.titled {
            text.push_str(&format!("#PLAYLIST:{}\n", self.title));
        }
        for line in self.head.iter().chain(self.blocks.iter().flat_map(|b| &b.lines)).chain(&self.tail) {
            text.push_str(line);
            text.push('\n');
        }
        text
    }

    /// Write it back, in the encoding it was in (UTF-8 once Latin-1 can't hold
    /// what's in it).
    pub fn save(&self) -> std::io::Result<()> {
        let text = self.text();
        let bytes: Vec<u8> = if self.latin1 && text.chars().all(|c| u32::from(c) <= 0xFF) {
            text.chars().map(|c| c as u8).collect()
        } else {
            text.into_bytes()
        };
        crate::atomic_file::write(&self.path, bytes)
    }
}

/// An entry's full path: relative ones from the playlist's folder, written with
/// either kind of slash (playlists move between systems).
fn entry_path(line: &str, dir: &Path) -> Option<PathBuf> {
    if line.contains("://") && !line.starts_with("file://") {
        return None; // A stream on the web.
    }
    let line = match line.strip_prefix("file://") {
        Some(url) => {
            let path = percent_decode(url.strip_prefix("localhost").unwrap_or(url));
            // `file:///C:/Music/a.mp3` is `C:/Music/a.mp3` on Windows.
            let drive = path.as_bytes().get(1..3).is_some_and(|b| b[0].is_ascii_alphabetic() && b[1] == b':');
            if cfg!(windows) && path.starts_with('/') && drive { path[1..].to_string() } else { path }
        }
        None => line.to_string(),
    };
    let unified: String = if cfg!(windows) { line.replace('/', "\\") } else { line.replace('\\', "/") };
    let path = PathBuf::from(&unified);
    // "C:\..." on Windows; "/..." elsewhere.
    let full = if path.is_absolute() { path } else { dir.join(path) };
    Some(normalize(&full))
}

/// `a/./b/../c` as `a/c`, without asking the disk.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// `to` as a path from `from` (both full); `to` itself where they share only
/// the root (or not even the drive).
fn relative(from: &Path, to: &Path) -> PathBuf {
    let (from, to): (Vec<_>, Vec<_>) = (from.components().collect(), to.components().collect());
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    // Nothing shared but the root: the full path reads better than a climb to it.
    if from[..common].iter().all(|c| matches!(c, Component::Prefix(_) | Component::RootDir)) {
        return to.iter().collect();
    }
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for c in &to[common..] {
        out.push(c);
    }
    out
}

/// Where a new playlist called `title` goes: a file name the system takes, not
/// one already there.
pub fn new_path(first_folder: &Path, title: &str) -> PathBuf {
    let safe: String =
        title.chars().map(|c| if c.is_control() || r#"/\:*?"<>|"#.contains(c) { '_' } else { c }).collect::<String>().trim().to_string();
    let base = if safe.is_empty() || safe.starts_with('.') { "Playlist".to_string() } else { safe };
    let dir = first_folder.join(FOLDER);
    let mut path = dir.join(format!("{base}.m3u8"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{base} {n}.m3u8"));
        n += 1;
    }
    path
}

/// Whether dust made the playlist at `path` (in a music folder's `Playlists/`):
/// only those does it delete.
pub fn made_by_dust(folders: &[PathBuf], path: &Path) -> bool {
    path.parent().is_some_and(|dir| folders.iter().any(|f| dir == f.join(FOLDER)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn entries_resolve_from_the_playlist() {
        let text = "\u{feff}#EXTM3U\n#PLAYLIST:Road trip\n#EXTINF:200,A - One\n../Music/a.mp3\n\nsub\\b.flac\n/abs/c.ogg\n\
                    file:///abs/caf%C3%A9.mp3\nhttps://radio.example/stream\n# comment\n";
        let m = M3u::parse(text, Path::new("/home/me/Lists/trip.m3u8"), false);
        assert_eq!(m.title, "Road trip");
        let want: Vec<&Path> =
            ["/home/me/Music/a.mp3", "/home/me/Lists/sub/b.flac", "/abs/c.ogg", "/abs/café.mp3"].iter().map(Path::new).collect();
        assert_eq!(m.entries().collect::<Vec<_>>(), want);
        assert_eq!(M3u::parse("a.mp3", Path::new("/x/Mix.m3u"), false).title, "Mix", "named after the file");
    }

    #[cfg(windows)]
    #[test]
    fn file_urls_with_drives_resolve_on_windows() {
        let m = M3u::parse("file:///C:/Music/a%20b.mp3\n", Path::new("D:\\Lists\\x.m3u8"), false);
        assert_eq!(m.entries().collect::<Vec<_>>(), vec![Path::new("C:\\Music\\a b.mp3")]);
    }

    #[cfg(not(windows))]
    #[test]
    fn changing_a_playlist_keeps_what_dust_does_not_read() {
        let dir = std::env::temp_dir().join(format!("dust-m3u-keep-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.m3u");
        // Latin-1, with a web stream and another player's directives.
        let mut bytes = b"#EXTM3U\n#EXTENC:x\n#EXTINF:10,Caf".to_vec();
        bytes.push(0xE9);
        bytes.extend(b"\n#EXTGRP:Fav\ncafe.mp3\n#EXTINF:-1,Radio\nhttp://radio.example/live\nb.mp3\n#END\n");
        std::fs::write(&path, &bytes).unwrap();
        let mut m = M3u::read(&path).unwrap();
        m.retain(|p| !p.ends_with("b.mp3"));
        m.push(&dir.join("c.mp3"), 3, "C");
        m.save().unwrap();
        let back = std::fs::read(&path).unwrap();
        let text: String = back.iter().map(|&b| char::from(b)).collect();
        assert_eq!(
            text,
            "#EXTM3U\n#EXTENC:x\n#EXTINF:10,Café\n#EXTGRP:Fav\ncafe.mp3\n#EXTINF:-1,Radio\nhttp://radio.example/live\n#EXTINF:3,C\nc.mp3\n#END\n"
        );
        assert!(back.contains(&0xE9), "still Latin-1");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(not(windows))]
    #[test]
    fn new_playlists_read_back() {
        let dir = std::env::temp_dir().join(format!("dust-m3u-{}", std::process::id()));
        let music = dir.join("Music");
        let path = new_path(&music, "Mix: \"best\"");
        assert_eq!(path, music.join("Playlists/Mix_ _best_.m3u8"));
        assert!(made_by_dust(std::slice::from_ref(&music), &path));
        assert!(!made_by_dust(std::slice::from_ref(&music), &music.join("x.m3u")));
        let mut m = M3u::new(&path, "Mix: \"best\"");
        m.push(&music.join("A/1.flac"), 61, "A - One");
        m.push(Path::new("/elsewhere/2.mp3"), 0, "Two\n");
        m.save().unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("#EXTINF:61,A - One\n../A/1.flac\n"), "{text}");
        assert!(text.contains("#EXTINF:0,Two \n/elsewhere/2.mp3\n"), "{text}");
        let mut back = M3u::read(&path).unwrap();
        assert_eq!(back.title, "Mix: \"best\"");
        assert_eq!(back.entries().collect::<Vec<_>>(), vec![music.join("A/1.flac").as_path(), Path::new("/elsewhere/2.mp3")]);
        back.set_title("Road");
        back.save().unwrap();
        assert_eq!(M3u::read(&path).unwrap().title, "Road");
        assert_eq!(new_path(&music, "Mix: \"best\""), music.join("Playlists/Mix_ _best_ 2.m3u8"), "no overwriting");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
