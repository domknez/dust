//! Playing a station: its stream over HTTP (through a `.pls` or `.m3u` that names
//! it, if that's what the directory has), with the title blocks taken out and
//! kept, and connected again when the station drops it.

use super::icy::{IcyReader, Live};
use crate::media::{OpenError, Opened, Opener, Playback, Prefetch, Stream, StreamInfo};
use crate::model::{Format, Station, Track};
use std::io::{self, Read};
use std::sync::Arc;
use std::time::Duration;

/// How long a station may take to answer.
const ANSWER: Duration = Duration::from_secs(10);
/// How long the player waits for more of a stream: past the reconnects' waits.
const STALL: Duration = Duration::from_secs(45);
/// Times a dropped stream is connected again before it counts as broken (the
/// player then opens it once more, or stops with an error).
const RECONNECTS: u32 = 2;
/// A connection that played this long (or this much) counts as having worked,
/// so its tries start over; one that drops sooner is a station that won't play.
const WORKED: Duration = Duration::from_secs(30);
const WORKED_BYTES: u64 = 512 * 1024;
/// The most of a playlist file read for the stream it names.
const PLAYLIST_MAX: u64 = 64 * 1024;

/// Open `track`'s station, playing from now (`at` is only where the player's
/// clock carries on from).
pub fn open(track: &Track, at: f64) -> Result<Box<dyn Playback>, OpenError> {
    let station = track.station().ok_or_else(|| OpenError::Unavailable("not a radio station".into()))?;
    let info = StreamInfo {
        song_id: track.id.clone(),
        format: Format::File,
        extension: hint(&station.codec).into(),
        any_rate: true,
        jumps: false,
    };
    let opener = Arc::new(Radio { station: station.clone(), live: Live::new() });
    Ok(Box::new(Stream::open(opener, info, at)?))
}

/// The container reader to try first, by the directory's codec (the bytes have
/// the last word).
fn hint(codec: &str) -> &'static str {
    let codec = codec.to_ascii_lowercase();
    if codec.contains("aac") {
        "aac"
    } else if codec.contains("ogg") || codec.contains("vorbis") {
        "ogg"
    } else {
        "mp3"
    }
}

struct Radio {
    station: Station,
    live: Arc<Live>,
}

impl Opener for Radio {
    fn open(&self, at: f64) -> Result<Opened, OpenError> {
        let ogg = hint(&self.station.codec) == "ogg";
        let reader = Reconnecting::new(self.station.url.clone(), self.live.clone(), !ogg)?;
        // Live: whatever comes is "now", on from where the clock was.
        Ok(Opened { bytes: Box::new(Prefetch::new(reader, STALL)), base: at, skip_until: at })
    }

    fn live(&self) -> Option<Arc<Live>> {
        Some(self.live.clone())
    }
}

/// A station's stream that connects again (a few times, waiting a little longer
/// each time) when the station drops it, so a hiccup isn't the end. An Ogg
/// stream isn't: one started over midway can't be read on from where it was.
struct Reconnecting {
    url: String,
    live: Arc<Live>,
    reader: IcyReader<Box<dyn Read + Send>>,
    again: bool,
    tries: u32,
    /// When the connection was made, and what it has sent since.
    since: std::time::Instant,
    sent: u64,
}

impl Reconnecting {
    fn new(url: String, live: Arc<Live>, again: bool) -> Result<Self, OpenError> {
        let reader = connect(&url, live.clone())?;
        Ok(Reconnecting { url, live, reader, again, tries: 0, since: std::time::Instant::now(), sent: 0 })
    }
}

impl Read for Reconnecting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let error = match self.reader.read(buf) {
                Ok(n) if n > 0 => {
                    self.sent += n as u64;
                    if self.since.elapsed() >= WORKED || self.sent >= WORKED_BYTES {
                        self.tries = 0;
                    }
                    return Ok(n);
                }
                Ok(_) => io::Error::from(io::ErrorKind::UnexpectedEof),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => e,
            };
            // A live stream has no end: one that stops broke off, and the player
            // opens it again (with a new decoder: an Ogg stream needs one) or says so.
            if !self.again || self.tries >= RECONNECTS {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, format!("the station stopped sending ({error})")));
            }
            self.tries += 1;
            log_info!("radio: stream dropped ({error}), connecting again ({}/{RECONNECTS})", self.tries);
            std::thread::sleep(Duration::from_secs(1 << (self.tries - 1)));
            if let Ok(reader) = connect(&self.url, self.live.clone()) {
                self.reader = reader;
                self.since = std::time::Instant::now();
                self.sent = 0;
            }
        }
    }
}

fn agent() -> ureq::Agent {
    crate::http::agent(crate::http::USER_AGENT, None)
}

/// Connect to a stream (or the one a playlist file names), asking for its titles.
fn connect(url: &str, live: Arc<Live>) -> Result<IcyReader<Box<dyn Read + Send>>, OpenError> {
    let mut url = url.to_string();
    for _ in 0..3 {
        let request = agent().get(&url).config().timeout_recv_response(Some(ANSWER)).build().header("Icy-MetaData", "1");
        let response = request.call().map_err(|e| failed(&url, &e.to_string(), transient(&e)))?;
        let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or_default().to_ascii_lowercase();
        if is_playlist(&url, &kind) {
            let mut text = String::new();
            response
                .into_body()
                .into_reader()
                .take(PLAYLIST_MAX)
                .read_to_string(&mut text)
                .map_err(|e| failed(&url, &e.to_string(), true))?;
            if text.contains("#EXT-X-") {
                return Err(OpenError::Unavailable("This station streams as HLS, which dust can't play".into()));
            }
            url = first_stream(&text).ok_or_else(|| failed(&url, "the playlist names no stream", false))?;
            continue;
        }
        if kind.starts_with("text/html") {
            return Err(failed(&url, "a web page, not a stream", false));
        }
        let every = response.headers().get("icy-metaint").and_then(|v| v.to_str().ok()).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
        let body: Box<dyn Read + Send> = Box::new(response.into_body().into_reader());
        return Ok(IcyReader::new(body, every, live));
    }
    Err(failed(&url, "playlists lead to playlists", false))
}

fn transient(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::StatusCode(status) => *status == 408 || *status == 429 || *status >= 500,
        _ => true,
    }
}

fn failed(url: &str, why: &str, transient: bool) -> OpenError {
    log_warn!("radio: {url}: {why}");
    let message = format!("The station isn't answering ({why})");
    if transient { OpenError::Transient(message) } else { OpenError::Unavailable(message) }
}

/// A `.pls` or `.m3u` naming the stream, rather than the stream.
fn is_playlist(url: &str, content_type: &str) -> bool {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_ascii_lowercase();
    ["audio/x-scpls", "audio/x-mpegurl", "audio/mpegurl", "application/vnd.apple.mpegurl", "application/x-mpegurl", "application/pls"]
        .iter()
        .any(|k| content_type.starts_with(k))
        || path.ends_with(".pls")
        || path.ends_with(".m3u")
        || path.ends_with(".m3u8")
}

/// The first stream a `.pls` (`File1=…`) or `.m3u` (a line of its own) names.
fn first_stream(text: &str) -> Option<String> {
    text.lines()
        .map(str::trim)
        .map(|line| match line.split_once('=') {
            Some((key, value)) if key.to_ascii_lowercase().starts_with("file") => value.trim(),
            _ => line,
        })
        .find(|line| line.starts_with("http://") || line.starts_with("https://"))
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playlists_name_their_stream() {
        let pls = "[playlist]\nNumberOfEntries=2\nFile1=https://a.example/live\nTitle1=A\nFile2=http://b.example/live\n";
        assert_eq!(first_stream(pls).as_deref(), Some("https://a.example/live"));
        assert_eq!(first_stream("#EXTM3U\n#EXTINF:-1,Jazz\nhttp://c.example:8000/;\n").as_deref(), Some("http://c.example:8000/;"));
        assert_eq!(first_stream("[playlist]\nNumberOfEntries=0\n"), None);
        assert!(is_playlist("https://x.example/listen.pls?x=1", "text/plain"));
        assert!(is_playlist("https://x.example/live", "audio/x-mpegurl"));
        assert!(!is_playlist("https://x.example/live.mp3", "audio/mpeg"));
    }

    #[test]
    fn the_codec_picks_the_reader_to_try() {
        assert_eq!((hint("MP3"), hint("AAC+"), hint("aac"), hint("OGG"), hint("")), ("mp3", "aac", "aac", "ogg", "mp3"));
    }

    /// A stream that stops (an Ogg one isn't connected again here) broke off: the
    /// player opens it once more, or stops with an error, rather than taking it
    /// for the end.
    #[test]
    fn a_stream_that_stops_broke_off() {
        let live = Live::new();
        let mut stream = Reconnecting {
            url: "http://127.0.0.1:9/none".into(),
            live: live.clone(),
            reader: IcyReader::new(Box::new(&b"abc"[..]), 0, live),
            again: false,
            tries: 0,
            since: std::time::Instant::now(),
            sent: 0,
        };
        let mut got = [0u8; 8];
        assert_eq!(stream.read(&mut got).unwrap(), 3);
        assert_eq!(stream.read(&mut got).unwrap_err().kind(), io::ErrorKind::ConnectionAborted);
    }
}

/// Live: `cargo test radio::stream::live -- --ignored --nocapture` plays a few
/// seconds of real stations and prints what they say is on.
#[cfg(test)]
mod live {
    use super::*;
    use crate::media::Decoded;

    fn play(url: &str, codec: &str) {
        let station = Station { uuid: "live-test".into(), url: url.into(), codec: codec.into(), ..Default::default() };
        let track = crate::radio::station_track("Test", "", station);
        let mut stream = open(&track, 0.0).expect("opens");
        let mut out = Vec::new();
        let started = std::time::Instant::now();
        let mut heard = 0.0;
        while heard < 8.0 && started.elapsed() < Duration::from_secs(30) {
            match stream.decode_next(&mut out) {
                Decoded::Audio { ends_at } => heard = ends_at,
                Decoded::Nothing => {}
                Decoded::End | Decoded::Broken(_) => panic!("{url}: ended"),
            }
        }
        let title = stream.live().and_then(|l| l.title());
        eprintln!("{url}: {heard:.1} s decoded, on air: {title:?}");
        assert!(heard >= 8.0);
    }

    #[test]
    #[ignore]
    fn live() {
        play("https://stream.radioparadise.com/mp3-128", "MP3");
        play("https://stream.radioparadise.com/aac-128", "AAC");
    }
}
