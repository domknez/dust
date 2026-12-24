//! Resolving stream URLs and opening decrypted streams.

use super::crypto::{CHUNK, StripeReader};
use super::parse::text;
use super::session::CALL_TIMEOUT;
use super::{Deezer, Error, Result, api, http};
use crate::media::Prefetch;
use crate::model::{Format, Origin, Quality, Track, TrackId};
use serde_json::{Value, json};
use std::io::Read;

const MEDIA_API: &str = "https://media.deezer.com/v1/get_url";

/// The media service; in tests, the fake Deezer's.
fn media_api() -> std::borrow::Cow<'static, str> {
    #[cfg(test)]
    if let Some(gateway) = super::session::TEST_GATEWAY.with(|g| g.borrow().clone()) {
        return gateway.replace("/ajax/gw-light.php", "/v1/get_url").into();
    }
    MEDIA_API.into()
}

/// A resolved stream: short-lived CDN URL, delivered format, and the song id whose
/// key decrypts it (differs from the track's id on regional fallbacks).
#[derive(Clone)]
pub struct StreamSource {
    pub url: String,
    pub format: Format,
    pub song_id: TrackId,
    /// The track's length (s), to find positions in podcast files.
    pub duration: u32,
}

impl Deezer {
    /// Best available stream for `track`: its own token, a refreshed token, then
    /// Deezer's regional fallback version.
    pub fn stream_source(&self, track: &Track, quality: Quality) -> Result<StreamSource> {
        let song = match &track.origin {
            Origin::Deezer(song) => song,
            Origin::Episode(episode) => {
                let (url, song_id) = (episode.url.clone(), track.id.clone());
                return Ok(StreamSource { url, format: Format::Podcast, song_id, duration: track.duration });
            }
            Origin::Server(_) | Origin::File(_) | Origin::Radio(_) => return Err(Error::Other("not a Deezer track".into())),
        };
        let with_id = |(url, format): (String, Format), song_id| {
            let format = if format == Format::File { self.upload_format(&url, track.duration) } else { format };
            StreamSource { url, format, song_id, duration: track.duration }
        };
        let formats = if super::parse::is_upload(&track.id) { UPLOAD_FORMATS } else { api_formats(quality) };
        // The play history keeps tracks without their token: straight to a fresh one.
        let mut first_error = None;
        if !song.token.is_empty() {
            match self.media_url(&song.token, formats) {
                Ok(found) => return Ok(with_id(found, track.id.clone())),
                Err(e) if stops_every_track(&e) => return Err(e),
                Err(e) => first_error = Some(e),
            }
        }
        let first_error = match self.refresh_token(&track.id).and_then(|t| self.media_url(&t, formats)) {
            Ok(found) => return Ok(with_id(found, track.id.clone())),
            Err(e) if stops_every_track(&e) => return Err(e),
            Err(e) => first_error.unwrap_or(e),
        };
        let Some((id, token)) = &song.fallback else { return Err(first_error) };
        match self.media_url(token, formats) {
            Ok(found) => Ok(with_id(found, TrackId::from(*id))),
            Err(e) if stops_every_track(&e) => Err(e),
            // Why the track itself can't play says more than why its stand-in can't.
            Err(_) => Err(first_error),
        }
    }

    /// Open a podcast episode's own audio file at about `at` seconds into its
    /// `duration`. The byte offset is estimated from the file size (exact for
    /// constant bitrates, close enough for speech otherwise). Returns the reader and
    /// the time (s) it starts at; 0 when the host can't jump, so the caller skips.
    pub fn open_direct(&self, url: &str, at: f64, duration: u32) -> Result<(Box<dyn Read + Send + Sync>, f64)> {
        let get = || self.0.agent.get(url).config().timeout_global(None).timeout_recv_response(Some(CALL_TIMEOUT)).build();
        let size = if at > 0.0 && duration > 0 { self.file_size(url) } else { None };
        let (req, start) = match size {
            Some(size) => {
                let offset = (size as f64 * (at / duration as f64).min(1.0)) as u64;
                (get().header("Range", &format!("bytes={offset}-")), offset as f64 / size as f64 * duration as f64)
            }
            None => (get(), 0.0),
        };
        let resp = req.call().map_err(http)?;
        // A host that ignores the range sends the whole file from the start.
        let start = if resp.status() == 206 { start } else { 0.0 };
        Ok((Box::new(Prefetch::new(resp.into_body().into_reader(), CALL_TIMEOUT)), start))
    }

    /// Size of a file on the web, if the host says.
    fn file_size(&self, url: &str) -> Option<u64> {
        let resp = self.0.agent.head(url).config().timeout_global(Some(CALL_TIMEOUT)).build().call().ok()?;
        resp.headers().get("content-length")?.to_str().ok()?.parse().ok().filter(|&n| n > 0)
    }

    /// Open a decrypted byte stream, starting at `offset` rounded down to a stripe
    /// chunk. Returns the reader and the offset actually used.
    pub fn open_stream(&self, source: &StreamSource, offset: u64) -> Result<(Box<dyn Read + Send + Sync>, u64)> {
        // The song's number is its decryption key.
        let song: i64 = source.song_id.as_str().parse().map_err(|_| Error::Other(format!("not a Deezer song id: {}", source.song_id)))?;
        let offset = offset - offset % CHUNK as u64;
        // No overall deadline: a track streams for minutes and may sit paused.
        // Prefetch bounds each wait for data instead.
        let mut req = self.0.agent.get(&source.url).config().timeout_global(None).timeout_recv_response(Some(CALL_TIMEOUT)).build();
        if offset > 0 {
            req = req.header("Range", &format!("bytes={offset}-"));
        }
        let resp = req.call().map_err(http)?;
        // A CDN that ignores the range sends the file from its start; decrypting it
        // as if from `offset` would play noise.
        let offset = if resp.status() == 206 { offset } else { 0 };
        let body = Prefetch::new(resp.into_body().into_reader(), CALL_TIMEOUT);
        let reader = StripeReader::new(body, song, offset / CHUNK as u64);
        Ok((Box::new(reader), offset))
    }

    /// Fresh track token, used when a cached one was rejected.
    fn refresh_token(&self, id: &TrackId) -> Result<String> {
        let r = self.call("song.getListData", json!({"sng_ids": [super::parse::id_value(id.as_str())]}))?;
        r["data"][0]["TRACK_TOKEN"].as_str().map(str::to_string).ok_or(Error::NotAvailable)
    }

    /// An upload's MP3 is the listener's own, at whatever bitrate: worked out from
    /// its size to jump within it, or played from the start when the CDN won't say.
    fn upload_format(&self, url: &str, duration: u32) -> Format {
        let kbps = self.file_size(url).zip(Some(duration).filter(|d| *d > 0)).map(|(size, secs)| bitrate(size, secs));
        kbps.filter(|k| *k > 0).map_or(Format::File, Format::Mp3)
    }

    fn media_url(&self, token: &str, formats: &[&str]) -> Result<(String, Format)> {
        let formats: Vec<Value> = formats.iter().map(|f| json!({"cipher": "BF_CBC_STRIPE", "format": f})).collect();
        let body = json!({
            "license_token": self.0.license_token,
            "media": [{"type": "FULL", "formats": formats}],
            "track_tokens": [token],
        });
        let r: Value = self.0.agent.post(&*media_api()).send_json(body).map_err(http)?.into_body().read_json().map_err(http)?;
        media_from(&r)
    }
}

/// The stream address and format in a media service reply.
fn media_from(r: &Value) -> Result<(String, Format)> {
    /// "Track token has no sufficient rights on requested media".
    const NO_RIGHTS: u64 = 2002;
    let item = &r["data"][0];
    if let Some(err) = item["errors"].get(0) {
        return Err(match err["code"].as_u64() {
            Some(NO_RIGHTS) => Error::NotAvailable,
            _ => api(text(&err["message"])),
        });
    }
    let media = &item["media"][0];
    let url = media["sources"][0]["url"].as_str().ok_or(Error::NotAvailable)?;
    Ok((url.to_string(), format_from_api(media["format"].as_str())))
}

/// Whether `e` would stop any track the same way (the session, the network, the
/// account), so trying another token or version of this one is no use.
fn stops_every_track(e: &Error) -> bool {
    matches!(e, Error::SessionExpired | Error::NoStreamingLicense | Error::Network { .. })
}

/// The media service's names for `quality` and every lower one, best first.
fn api_formats(quality: Quality) -> &'static [&'static str] {
    match quality {
        Quality::Flac => &["FLAC", "MP3_320", "MP3_128"],
        Quality::Mp3_320 => &["MP3_320", "MP3_128"],
        Quality::Mp3_128 => &["MP3_128"],
    }
}

/// The media service's name for the listener's uploads: their MP3 as it was.
const UPLOAD_FORMATS: &[&str] = &["MP3_MISC"];

/// Kbps of a `size`-byte file lasting `secs`.
fn bitrate(size: u64, secs: u32) -> u32 {
    u32::try_from(size * 8 / 1000 / u64::from(secs)).unwrap_or(0)
}

/// The format the media service named; [`Format::File`] for an upload's MP3, its
/// bitrate unknown.
fn format_from_api(name: Option<&str>) -> Format {
    match name {
        Some("FLAC") => Format::Flac,
        Some("MP3_MISC") => Format::File,
        Some("MP3_128") => Format::Mp3(128),
        _ => Format::Mp3(320),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_replies_give_the_stream_or_why_not() {
        let found = serde_json::json!({"data": [{"media": [{"format": "FLAC", "sources": [{"url": "https://cdn/x"}]}]}]});
        assert_eq!(media_from(&found).unwrap(), ("https://cdn/x".to_string(), Format::Flac));
        let refused = serde_json::json!({"data": [{"errors": [{"code": 2002, "message": "no rights"}]}]});
        assert!(matches!(media_from(&refused), Err(Error::NotAvailable)));
        let other = serde_json::json!({"data": [{"errors": [{"code": 1000, "message": "boom"}]}]});
        assert!(matches!(media_from(&other), Err(Error::Api { message, .. }) if message == "boom"));
        assert!(matches!(media_from(&serde_json::json!({"data": [{"media": []}]})), Err(Error::NotAvailable)), "no source");
    }

    #[test]
    fn formats_have_media_service_names() {
        assert_eq!(api_formats(Quality::Mp3_320), ["MP3_320", "MP3_128"]);
        assert_eq!(format_from_api(Some("FLAC")), Format::Flac);
        assert_eq!(format_from_api(Some("MP3_128")), Format::Mp3(128));
        assert_eq!(format_from_api(None), Format::Mp3(320));
        assert_eq!(format_from_api(Some("MP3_MISC")), Format::File, "an upload");
        assert_eq!(bitrate(4_800_000, 120), 320);
    }

    /// The listener's own upload, end to end against a fake Deezer: listed without a
    /// token, given one to play, streamed as `MP3_MISC`, decrypted with the key of its
    /// negative id, decoded, and jumped into by its bitrate.
    #[test]
    fn an_upload_is_listed_played_and_jumped_into() {
        use super::super::fake::{self, Fake, UPLOAD, UPLOAD_MP3, UPLOAD_SECS};
        use crate::media::{Decoded, Playback};
        let _deezer = Fake::start();
        let client = Deezer::login_as(fake::ARL, None).unwrap();

        let loved = client.loved().unwrap();
        let upload = loved.iter().find(|t| t.id.as_str() == UPLOAD.to_string()).expect("the upload is listed");
        assert_eq!((upload.title.as_str(), upload.artist.as_str(), upload.duration), ("Dust Upload Test", "dust tester", UPLOAD_SECS));
        assert!(upload.web_link().is_none(), "no public page");
        assert_eq!(loved.len(), 2, "next to the catalogue's songs");

        let source = client.stream_source(upload, Quality::Flac).unwrap();
        let kbps = bitrate(UPLOAD_MP3.len() as u64, UPLOAD_SECS);
        assert_eq!(source.format, Format::Mp3(kbps), "its bitrate from its size");
        assert!((60..=70).contains(&kbps), "{kbps}");
        let (mut bytes, _) = client.open_stream(&source, 0).unwrap();
        let mut plain = Vec::new();
        bytes.read_to_end(&mut plain).unwrap();
        assert!(plain == UPLOAD_MP3, "decrypted with the key of its negative id");

        // Decoded from the start: the tone, not noise or silence.
        let decode = |at: f64| {
            let mut stream = client.open_track(upload, Quality::Flac, at).unwrap();
            let (mut out, mut ends_at) = (Vec::new(), 0.0);
            while out.len() < 44_100 {
                match stream.decode_next(&mut out) {
                    Decoded::Audio { ends_at: t } => ends_at = t,
                    Decoded::Nothing => {}
                    Decoded::End | Decoded::Broken(_) => break,
                }
            }
            (out, ends_at)
        };
        let (start, _) = decode(0.0);
        let loudest = start.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(start.len() >= 44_100 && loudest > 1000, "{} samples, peak {loudest}", start.len());
        // Jumped into halfway: the audio after it, by the time it estimated.
        let (later, ends_at) = decode(6.0);
        assert!(!later.is_empty() && (6.0..8.0).contains(&ends_at), "ends at {ends_at}");
    }
}
