//! Playlists as `.m3u` / `.m3u8` files in the music folders, so other players
//! read the same ones. Entries are paths relative to the playlist file (or full
//! paths, or `file://` URLs); its title is its `#PLAYLIST:` line, else its name.
//! dust writes UTF-8 `.m3u8` with relative paths, under `Playlists/` in the first
//! music folder.

use std::path::{Component, Path, PathBuf};

/// The folder new playlists go in, inside the first music folder.
pub const FOLDER: &str = "Playlists";

/// A playlist file's title and entries (as full paths, whether or not they exist).
#[derive(Debug, PartialEq)]
pub struct M3u {
    pub title: String,
    pub entries: Vec<PathBuf>,
}

pub fn read(path: &Path) -> std::io::Result<M3u> {
    let bytes = std::fs::read(path)?;
    // `.m3u` was Latin-1 once; anything that isn't UTF-8 is read as that.
    let text = match String::from_utf8(bytes) {
        Ok(text) => text,
        Err(e) => e.into_bytes().iter().map(|&b| char::from(b)).collect(),
    };
    Ok(parse(&text, path))
}

pub fn parse(text: &str, path: &Path) -> M3u {
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut title = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let mut entries = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if let Some(name) = line.strip_prefix("#PLAYLIST:") {
            if !name.trim().is_empty() {
                title = name.trim().to_string();
            }
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let Some(entry) = entry_path(line, dir)
        {
            entries.push(entry);
        }
    }
    M3u { title, entries }
}

/// An entry's full path: relative ones from the playlist's folder, written with
/// either kind of slash (playlists move between systems).
fn entry_path(line: &str, dir: &Path) -> Option<PathBuf> {
    if line.contains("://") && !line.starts_with("file://") {
        return None; // A stream on the web.
    }
    let line = match line.strip_prefix("file://") {
        Some(url) => percent_decode(url.strip_prefix("localhost").unwrap_or(url)),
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

/// A playlist file's text: each entry with its length and name, as a path from
/// the playlist's folder.
pub fn write(path: &Path, title: &str, entries: &[(PathBuf, u32, String)]) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or(Path::new(""));
    let mut text = format!("#EXTM3U\n#PLAYLIST:{}\n", one_line(title));
    for (entry, secs, name) in entries {
        text.push_str(&format!("#EXTINF:{secs},{}\n{}\n", one_line(name), relative(dir, entry).to_string_lossy()));
    }
    crate::atomic_file::write(path, text)
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
}

/// `to` as a path from `from` (both full); `to` itself where there's none
/// (another drive).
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_resolve_from_the_playlist() {
        let text = "\u{feff}#EXTM3U\n#PLAYLIST:Road trip\n#EXTINF:200,A - One\n../Music/a.mp3\n\nsub\\b.flac\n/abs/c.ogg\n\
                    file:///abs/caf%C3%A9.mp3\nhttps://radio.example/stream\n# comment\n";
        let m = parse(text, Path::new("/home/me/Lists/trip.m3u8"));
        assert_eq!(m.title, "Road trip");
        let want: Vec<PathBuf> =
            ["/home/me/Music/a.mp3", "/home/me/Lists/sub/b.flac", "/abs/c.ogg", "/abs/café.mp3"].iter().map(PathBuf::from).collect();
        #[cfg(not(windows))]
        assert_eq!(m.entries, want);
        assert_eq!(parse("a.mp3", Path::new("/x/Mix.m3u")).title, "Mix", "named after the file");
    }

    #[cfg(not(windows))]
    #[test]
    fn written_playlists_read_back() {
        let dir = std::env::temp_dir().join(format!("dust-m3u-{}", std::process::id()));
        let music = dir.join("Music");
        let path = new_path(&music, "Mix: \"best\"");
        assert_eq!(path, music.join("Playlists/Mix_ _best_.m3u8"));
        let entries = vec![(music.join("A/1.flac"), 61, "A - One".to_string()), (PathBuf::from("/elsewhere/2.mp3"), 0, "Two\n".into())];
        write(&path, "Mix: \"best\"", &entries).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("#EXTINF:61,A - One\n../A/1.flac\n"), "{text}");
        assert!(text.contains("#EXTINF:0,Two \n/elsewhere/2.mp3\n"), "{text}");
        let back = read(&path).unwrap();
        assert_eq!(back.title, "Mix: \"best\"");
        assert_eq!(back.entries, vec![music.join("A/1.flac"), PathBuf::from("/elsewhere/2.mp3")]);
        assert_eq!(new_path(&music, "Mix: \"best\""), music.join("Playlists/Mix_ _best_ 2.m3u8"), "no overwriting");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
