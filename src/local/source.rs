//! The music folders as a music source: the library, likes, `.m3u` playlists,
//! lyrics (`.lrc` files and lyrics tags) and a Radio of genres; files play as
//! they are, read straight from the disk.

use super::catalog::track;
use super::library::{self, extension};
use super::{Local, playlists};
use crate::media::{OpenError, Opened, Opener, Playback, Stream, StreamInfo};
use crate::model::{
    AlbumInfo, Art, ArtistPage, Error, Format, Item, Likeable, Likes, Listen, Lyrics, Playlist, PlaylistId, Quality, Result, SearchResults,
    Section, Track, TrackId,
};
use crate::source::{Features, Source, SourceId};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The music folders' names. "local" and its files never change once released.
pub const ID: SourceId = SourceId { key: "local", name: "Local files", queue_file: "queue-local.json", login_key: "local" };

fn not_found(what: &str) -> Error {
    Error::Other(format!("{what} isn't in your music folders any more"))
}

fn io(e: std::io::Error) -> Error {
    Error::Other(e.to_string())
}

/// A file on disk, opened as it plays.
struct FileBytes(PathBuf);

impl FileBytes {
    fn file(&self) -> std::result::Result<std::fs::File, OpenError> {
        std::fs::File::open(&self.0).map_err(|e| match e.kind() {
            // A drive that's not mounted is "not found" as well: skipping on would
            // fail the same way, but the listener sees why in the toast.
            std::io::ErrorKind::NotFound => OpenError::Unavailable(format!("{} isn't there any more", self.0.display())),
            _ => OpenError::Unavailable(format!("{}: {e}", self.0.display())),
        })
    }
}

impl Opener for FileBytes {
    fn open(&self, at: f64) -> std::result::Result<Opened, OpenError> {
        Ok(Opened { bytes: Box::new(std::io::BufReader::new(self.file()?)), base: 0.0, skip_until: at })
    }

    fn seekable(&self) -> Option<std::result::Result<Box<dyn symphonia::core::io::MediaSource>, OpenError>> {
        Some(self.file().map(|f| Box::new(f) as Box<dyn symphonia::core::io::MediaSource>))
    }
}

impl Local {
    fn playlist_tracks(&self, path: &Path) -> Result<(String, Vec<Track>)> {
        let m3u = playlists::read(path).map_err(io)?;
        let lib = self.library();
        let tracks = m3u.entries.iter().filter_map(|e| lib.song(&e.to_string_lossy())).map(track).collect();
        Ok((m3u.title, tracks))
    }

    /// Write a playlist file with these tracks (those still in the library).
    fn write_playlist(&self, path: &Path, title: &str, tracks: &[TrackId]) -> Result<()> {
        let lib = self.library();
        let entries: Vec<(PathBuf, u32, String)> = tracks
            .iter()
            .map(|id| match lib.song(id.as_str()) {
                Some(s) => (s.path.clone(), s.duration, format!("{} - {}", s.artists.join(", "), s.title)),
                // Not in the library (any more): kept as it was.
                None => (PathBuf::from(id.as_str()), 0, String::new()),
            })
            .collect();
        playlists::write(path, title, &entries).map_err(io)
    }

    /// A playlist's entries as they're written, whether or not they're in the library.
    fn entries(&self, playlist: &PlaylistId) -> Result<(String, Vec<TrackId>)> {
        let m3u = playlists::read(Path::new(playlist.as_str())).map_err(io)?;
        Ok((m3u.title, m3u.entries.iter().map(|e| TrackId::new(e.to_string_lossy())).collect()))
    }
}

impl Source for Local {
    fn id(&self) -> SourceId {
        ID
    }

    fn features(&self) -> Features {
        Features { listen_reports: false, ..Features::NONE }
    }

    /// Whoever is logged in to this computer (no account of its own).
    fn account(&self) -> String {
        ["USER", "USERNAME"].iter().find_map(|k| std::env::var(k).ok().filter(|n| !n.trim().is_empty())).unwrap_or_else(|| "You".into())
    }

    fn label(&self) -> String {
        ID.name.into()
    }

    /// The folders, by name ("Music, Vinyl rips").
    fn detail(&self) -> String {
        let names: Vec<String> = self
            .folders()
            .iter()
            .map(|f| f.file_name().map_or_else(|| f.to_string_lossy(), |n| n.to_string_lossy()).into_owned())
            .collect();
        names.join(", ")
    }

    fn tagline(&self) -> String {
        "from your music folders".into()
    }

    fn listen_reports(&self) -> (&'static str, &'static str) {
        ("Report plays", "Local files have nowhere to report plays to")
    }

    fn log_out_label(&self) -> String {
        "Remove local files".into()
    }

    fn home(&self) -> Result<Vec<Section>> {
        Ok(Local::home(self))
    }

    fn search(&self, query: &str) -> Result<SearchResults> {
        Ok(Local::search(self, query))
    }

    fn album_page(&self, id: &str) -> Result<(Vec<Track>, AlbumInfo)> {
        Local::album_page(self, id).ok_or_else(|| not_found("This album"))
    }

    fn artist(&self, id: &str) -> Result<ArtistPage> {
        Local::artist(self, id).ok_or_else(|| not_found("This artist"))
    }

    fn artist_top(&self, id: &str) -> Result<Vec<Track>> {
        Ok(Local::artist_top(self, id))
    }

    fn mix(&self, id: &str) -> Result<Vec<Track>> {
        Ok(self.artist_mix(id))
    }

    fn artist_mix(&self, id: &str) -> Result<Vec<Track>> {
        Ok(Local::artist_mix(self, id))
    }

    /// Liked tracks still in the folders, in the library's order.
    fn loved(&self) -> Result<Vec<Track>> {
        let lib = self.library();
        let likes = self.likes();
        Ok(lib.songs.iter().filter(|s| likes.tracks.contains(&TrackId::new(s.path.to_string_lossy()))).map(track).collect())
    }

    fn playlists(&self) -> Result<Vec<Playlist>> {
        let files = self.playlists().clone();
        Ok(files
            .iter()
            .filter_map(|path| {
                let (title, tracks) = self.playlist_tracks(path).ok()?;
                Some(Playlist {
                    id: PlaylistId::new(path.to_string_lossy()),
                    title,
                    count: tracks.len() as u32,
                    owned: true,
                    private: false,
                    picture: tracks.first().and_then(|t| t.art.clone()),
                })
            })
            .collect())
    }

    fn playlist(&self, id: &PlaylistId) -> Result<Vec<Track>> {
        Ok(self.playlist_tracks(Path::new(id.as_str()))?.1)
    }

    fn favorite_artists(&self) -> Result<Vec<Item>> {
        Ok(self.artists())
    }

    fn favorite_albums(&self) -> Result<Vec<Item>> {
        Ok(self.albums())
    }

    fn likes(&self) -> Result<Likes> {
        Ok(Local::likes(self).clone())
    }

    fn set_liked(&self, what: &Likeable, liked: bool) -> Result<()> {
        Local::set_liked(self, what, liked).map_err(io)
    }

    fn open(&self, track: &Track, _quality: Quality, at: f64) -> std::result::Result<Box<dyn Playback>, OpenError> {
        let path = PathBuf::from(track.id.as_str());
        let ext = extension(&path);
        let hint = library::playable(&ext).ok_or_else(|| OpenError::Unavailable(format!("dust can't play .{ext} files")))?;
        let info = StreamInfo { song_id: track.id.clone(), format: Format::File, extension: hint.into(), any_rate: true, jumps: false };
        Ok(Box::new(Stream::open(Arc::new(FileBytes(path)), info, at)?))
    }

    fn endless(&self, genre: Option<&str>) -> Result<Vec<Track>> {
        Ok(self.radio(genre))
    }

    fn report_listen_start(&self, _song: TrackId) {}

    fn report_listen(&self, _listen: Listen) {}

    /// Pictures are named by where they are; the cover loader reads them there.
    fn art_url(&self, art: &Art, _size: u32) -> String {
        art.as_str().to_string()
    }

    /// The `.lrc` file next to the song, else the lyrics in its tags.
    fn lyrics(&self, track: &TrackId) -> Result<Option<Lyrics>> {
        let path = Path::new(track.as_str());
        for ext in ["lrc", "LRC"] {
            if let Ok(text) = std::fs::read_to_string(path.with_extension(ext)) {
                return Ok(Lyrics::from_lrc(&text));
            }
        }
        Ok(library::lyrics_tag(path).and_then(|text| Lyrics::from_lrc(&text)))
    }

    fn track_id(&self, link: &str) -> Option<TrackId> {
        let lib = self.library();
        lib.song(link.trim()).map(|s| TrackId::new(s.path.to_string_lossy()))
    }

    fn tracks(&self, ids: &[TrackId]) -> Result<Vec<Track>> {
        Ok(Local::tracks(self, ids))
    }

    fn create_playlist(&self, title: &str, _private: bool, tracks: &[TrackId]) -> Result<Option<PlaylistId>> {
        let first = self.folders().first().ok_or_else(|| Error::Other("Add a music folder first".into()))?;
        let path = playlists::new_path(first, title);
        self.write_playlist(&path, title, tracks)?;
        self.playlists().push(path.clone());
        Ok(Some(PlaylistId::new(path.to_string_lossy())))
    }

    fn add_to_playlist(&self, playlist: &PlaylistId, tracks: &[TrackId]) -> Result<usize> {
        let (title, mut entries) = self.entries(playlist)?;
        let new = crate::source::not_yet_on(entries.iter().cloned(), tracks);
        entries.extend(new.iter().cloned());
        self.write_playlist(Path::new(playlist.as_str()), &title, &entries)?;
        Ok(new.len())
    }

    fn remove_from_playlist(&self, playlist: &PlaylistId, tracks: &[TrackId]) -> Result<()> {
        let (title, mut entries) = self.entries(playlist)?;
        entries.retain(|e| !tracks.contains(e));
        self.write_playlist(Path::new(playlist.as_str()), &title, &entries)
    }

    /// The title is written in the file; the file keeps its name (and the
    /// playlist its id).
    fn rename_playlist(&self, playlist: &Playlist, title: &str) -> Result<()> {
        let (_, entries) = self.entries(&playlist.id)?;
        self.write_playlist(Path::new(playlist.id.as_str()), title, &entries)
    }

    fn delete_playlist(&self, playlist: &PlaylistId) -> Result<()> {
        let path = PathBuf::from(playlist.as_str());
        std::fs::remove_file(&path).map_err(io)?;
        self.playlists().retain(|p| *p != path);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::library::testing::wav;
    use super::super::library::{Progress, scan};
    use super::*;
    use lofty::tag::ItemKey;

    #[test]
    fn plays_lyrics_and_playlists_from_the_folders() {
        let dir = std::env::temp_dir().join(format!("dust-local-source-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (a, b) = (dir.join("A").join("a.wav"), dir.join("A").join("b.wav"));
        wav(&a, &[(ItemKey::TrackTitle, "Ay")]);
        wav(&b, &[(ItemKey::TrackTitle, "Bee")]);
        std::fs::write(dir.join("A").join("a.lrc"), "[00:01.00]Hello").unwrap();
        let local = Local::of(scan(std::slice::from_ref(&dir), &[], &Progress::default()), vec![dir.clone()]);
        let (ta, tb) = (TrackId::new(a.to_string_lossy()), TrackId::new(b.to_string_lossy()));

        let mut playing = Source::open(&local, &local.tracks(std::slice::from_ref(&ta))[0], Quality::Mp3_128, 0.0).expect("plays");
        assert!(matches!(playing.decode_next(&mut Vec::new()), crate::media::Decoded::Audio { .. }));
        assert_eq!(Source::lyrics(&local, &ta).unwrap().unwrap().synced[0].at_ms, 1000);
        assert_eq!(Source::lyrics(&local, &tb).unwrap(), None);

        let id = local.create_playlist("Mix", false, std::slice::from_ref(&ta)).unwrap().unwrap();
        assert_eq!(local.add_to_playlist(&id, &[ta.clone(), tb.clone()]).unwrap(), 1, "a is on it already");
        let titles = |l: &Local| l.playlist(&id).unwrap().iter().map(|t| t.title.clone()).collect::<Vec<_>>();
        assert_eq!(titles(&local), vec!["Ay", "Bee"]);
        local.remove_from_playlist(&id, std::slice::from_ref(&ta)).unwrap();
        let listed = Source::playlists(&local).unwrap();
        assert_eq!((listed.len(), listed[0].count, listed[0].title.as_str()), (1, 1, "Mix"));
        local.rename_playlist(&listed[0], "Road").unwrap();
        assert_eq!(Source::playlists(&local).unwrap()[0].title, "Road");
        local.delete_playlist(&id).unwrap();
        assert!(Source::playlists(&local).unwrap().is_empty());
        assert!(!Path::new(id.as_str()).exists());

        std::fs::remove_file(&b).unwrap();
        let gone = Source::open(&local, &local.tracks(std::slice::from_ref(&tb))[0], Quality::Mp3_128, 0.0);
        assert!(matches!(gone, Err(OpenError::Unavailable(_))));
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// Real files: `DUST_LOCAL_DIR=~/Music cargo test local_files_live -- --ignored --nocapture`
    /// scans the folder, then opens each track, jumps into it and back, and reads
    /// its picture.
    #[test]
    #[ignore = "reads a folder of real music files"]
    fn local_files_live() {
        let dir = PathBuf::from(std::env::var("DUST_LOCAL_DIR").expect("DUST_LOCAL_DIR"));
        let started = std::time::Instant::now();
        let local = Local::of(scan(std::slice::from_ref(&dir), &[], &Progress::default()), vec![dir.clone()]);
        let lib = local.library();
        println!("{} songs, {} albums, {} unplayable, in {:?}", lib.songs.len(), lib.albums.len(), lib.unplayable, started.elapsed());
        for song in lib.songs.iter().take(20) {
            let t = track(song);
            println!("{} | {} | {} | {} s | gain {:?} | art {:?}", t.title, t.artist, t.album, t.duration, t.gain, t.art);
            let mut s = Source::open(&local, &t, Quality::Mp3_128, 0.0).expect("opens");
            let mut out = Vec::new();
            while !matches!(s.decode_next(&mut out), crate::media::Decoded::Audio { .. }) {}
            for at in [f64::from(t.duration) * 0.8, 1.0] {
                let started = std::time::Instant::now();
                assert!(!s.needs_reopen_for(at), "files seek in place");
                s.skip_to(at);
                let ends = loop {
                    if let crate::media::Decoded::Audio { ends_at } = s.decode_next(&mut out) {
                        break ends_at;
                    }
                };
                println!("  seek {at:.0} s → audio ending {ends:.2} s in {:?}", started.elapsed());
                assert!(ends > at - 0.1 && ends < at + 1.0);
            }
            let picture = super::super::embedded_picture(&song.path).map(|p| p.len());
            println!("  embedded picture: {picture:?} bytes; cover file: {:?}", song.cover);
        }
    }
}
