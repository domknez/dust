//! What a station is playing, from its stream: asked for with `Icy-MetaData: 1`,
//! a station sends a block of text every `icy-metaint` bytes of audio
//! (`StreamTitle='Artist - Title';`). [`IcyReader`] takes the blocks out, so the
//! decoder sees only audio, and keeps the title in a [`Live`].

use std::io::{self, Read};
use std::sync::{Arc, Mutex, PoisonError};

/// The song a station says is playing; shared between its stream and the player.
#[derive(Debug, Default)]
pub struct Live {
    title: Mutex<Option<String>>,
}

impl Live {
    pub fn new() -> Arc<Live> {
        Arc::default()
    }

    /// "Artist - Title", as the station sends it; None until it names a song. An
    /// empty title (a jingle, an ad) leaves the last song's.
    pub fn title(&self) -> Option<String> {
        self.title.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// For tests: the station names a song.
    #[cfg(test)]
    pub fn say(&self, title: &str) {
        self.set(title.to_string());
    }

    fn set(&self, title: String) {
        *self.title.lock().unwrap_or_else(PoisonError::into_inner) = Some(title);
    }
}

/// A station's stream with its title blocks taken out.
pub struct IcyReader<R> {
    inner: R,
    /// Audio bytes between two blocks; 0 when the station sends none.
    every: usize,
    /// Audio bytes before the next block.
    left: usize,
    live: Arc<Live>,
}

impl<R: Read> IcyReader<R> {
    pub fn new(inner: R, every: usize, live: Arc<Live>) -> Self {
        IcyReader { inner, every, left: every, live }
    }

    /// Read the block due now and keep its title (a block of length 0 means it
    /// hasn't changed).
    fn read_block(&mut self) -> io::Result<()> {
        let mut length = [0u8];
        self.inner.read_exact(&mut length)?;
        let mut block = vec![0u8; usize::from(length[0]) * 16];
        self.inner.read_exact(&mut block)?;
        if let Some(title) = stream_title(&block) {
            self.live.set(title);
        }
        Ok(())
    }
}

impl<R: Read> Read for IcyReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.every == 0 {
            return self.inner.read(buf);
        }
        if self.left == 0 {
            match self.read_block() {
                Ok(()) => self.left = self.every,
                // The stream ended where a block was due: that's the end.
                Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(0),
                Err(e) => return Err(e),
            }
        }
        let wanted = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..wanted])?;
        self.left -= n;
        Ok(n)
    }
}

/// The `StreamTitle` of a block (`StreamTitle='Artist - Title';StreamUrl='';`,
/// padded with NULs), as UTF-8 or else Latin-1; None if there's none, or it's
/// empty.
pub fn stream_title(block: &[u8]) -> Option<String> {
    let end = block.iter().rposition(|&b| b != 0).map_or(0, |i| i + 1);
    let block = &block[..end];
    let text = match std::str::from_utf8(block) {
        Ok(text) => text.to_string(),
        Err(_) => block.iter().map(|&b| char::from(b)).collect(),
    };
    const KEY: &str = "StreamTitle='";
    let start = text.find(KEY)? + KEY.len();
    let rest = &text[start..];
    // The value ends at the quote before the next field (or the block's end): a
    // title may hold quotes and semicolons of its own.
    let value = match rest.find("';Stream") {
        Some(end) => &rest[..end],
        None => rest.strip_suffix("';").or_else(|| rest.strip_suffix('\'')).unwrap_or(rest),
    };
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream sending a block every `every` bytes of `audio`.
    fn stream(audio: &[u8], every: usize, titles: &[&str]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut titles = titles.iter();
        for chunk in audio.chunks(every) {
            out.extend_from_slice(chunk);
            if chunk.len() < every {
                break;
            }
            match titles.next() {
                Some(t) => {
                    let mut block = format!("StreamTitle='{t}';").into_bytes();
                    block.resize(block.len().div_ceil(16) * 16, 0);
                    out.push((block.len() / 16) as u8);
                    out.extend(block);
                }
                None => out.push(0),
            }
        }
        out
    }

    #[test]
    fn blocks_are_taken_out_and_the_audio_left_as_it_was() {
        let audio: Vec<u8> = (0..10_000u32).map(|i| (i % 251) as u8).collect();
        let live = Live::new();
        let bytes = stream(&audio, 1000, &["A - One", "B - Two"]);
        let mut reader = IcyReader::new(&bytes[..], 1000, live.clone());
        // Odd read sizes, across the blocks.
        let mut got = Vec::new();
        let mut buf = [0u8; 333];
        loop {
            let n = reader.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            got.extend_from_slice(&buf[..n]);
        }
        assert_eq!(got, audio);
        assert_eq!(live.title().as_deref(), Some("B - Two"), "the last block with a title");
    }

    #[test]
    fn titles_are_read_as_stations_write_them() {
        assert_eq!(
            stream_title(b"StreamTitle='Daft Punk - One More Time';StreamUrl='';\0\0").as_deref(),
            Some("Daft Punk - One More Time")
        );
        assert_eq!(stream_title(b"StreamTitle='Guns N' Roses - Don't Cry; live';\0").as_deref(), Some("Guns N' Roses - Don't Cry; live"));
        assert_eq!(stream_title(b"StreamTitle='';\0\0\0").as_deref(), None, "a jingle");
        assert_eq!(stream_title(b"StreamUrl='x';").as_deref(), None);
        assert_eq!(stream_title(b"StreamTitle='Bj\xf6rk - J\xf3ga';").as_deref(), Some("Björk - Jóga"), "Latin-1");
    }

    #[test]
    fn a_station_without_blocks_is_read_as_it_comes() {
        let live = Live::new();
        let mut got = Vec::new();
        IcyReader::new(&b"abc"[..], 0, live.clone()).read_to_end(&mut got).unwrap();
        assert_eq!((got.as_slice(), live.title()), (&b"abc"[..], None));
    }
}
