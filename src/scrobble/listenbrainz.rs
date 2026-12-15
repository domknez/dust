//! ListenBrainz: the open listening archive. The listener's token (from
//! listenbrainz.org/settings) signs each call; no API account is needed.

use super::{Failed, Scrobble};
use serde_json::{Value, json};
use std::time::Duration;

const API: &str = "https://api.listenbrainz.org/1";
/// The most listens in one call.
pub const BATCH: usize = 100;

fn agent() -> ureq::Agent {
    crate::http::agent(crate::http::USER_AGENT, Some(Duration::from_secs(20)))
}

fn failed(status: u16, text: String) -> Failed {
    match status {
        401 => Failed::SignedOut(format!("ListenBrainz: the token isn't valid ({status})")),
        429 | 500.. => Failed::Later(format!("ListenBrainz: {text} ({status})")),
        _ => Failed::Refused(format!("ListenBrainz: {text} ({status})")),
    }
}

/// The user a token belongs to; Err if it's not valid.
pub fn user(token: &str) -> Result<String, Failed> {
    let reply = agent()
        .get(format!("{API}/validate-token"))
        .header("Authorization", &format!("Token {}", token.trim()))
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| Failed::Later(e.to_string()))?;
    let status = reply.status().as_u16();
    let v: Value = reply.into_body().read_json().map_err(|e| Failed::Later(e.to_string()))?;
    match (v["valid"].as_bool(), v["user_name"].as_str()) {
        (Some(true), Some(user)) => Ok(user.to_string()),
        _ if status >= 500 => Err(failed(status, "not answering".into())),
        _ => Err(Failed::SignedOut("ListenBrainz: that token isn't valid".into())),
    }
}

fn listen(song: &Scrobble, with_time: bool) -> Value {
    let mut info = json!({"submission_client": "dust", "submission_client_version": env!("CARGO_PKG_VERSION")});
    if let Some(duration) = song.duration {
        info["duration_ms"] = json!(u64::from(duration) * 1000);
    }
    let mut metadata = json!({"artist_name": song.artist, "track_name": song.title, "additional_info": info});
    if !song.album.is_empty() {
        metadata["release_name"] = json!(song.album);
    }
    let mut listen = json!({"track_metadata": metadata});
    if with_time {
        listen["listened_at"] = json!(song.at);
    }
    listen
}

/// The body of a `submit-listens` call.
fn payload(kind: &str, songs: &[Scrobble]) -> Value {
    let with_time = kind != "playing_now";
    json!({"listen_type": kind, "payload": songs.iter().map(|s| listen(s, with_time)).collect::<Vec<_>>()})
}

fn submit(token: &str, body: &Value) -> Result<(), Failed> {
    let reply = agent()
        .post(format!("{API}/submit-listens"))
        .header("Authorization", &format!("Token {}", token.trim()))
        .config()
        .http_status_as_error(false)
        .build()
        .send_json(body)
        .map_err(|e| Failed::Later(e.to_string()))?;
    let status = reply.status().as_u16();
    if status < 300 {
        return Ok(());
    }
    let text = reply.into_body().read_json::<Value>().ok().and_then(|v| v["error"].as_str().map(str::to_string)).unwrap_or_default();
    Err(failed(status, text))
}

pub fn now_playing(token: &str, song: &Scrobble) -> Result<(), Failed> {
    submit(token, &payload("playing_now", std::slice::from_ref(song)))
}

/// Submit up to [`BATCH`] listens.
pub fn scrobble(token: &str, songs: &[Scrobble]) -> Result<(), Failed> {
    let songs = &songs[..songs.len().min(BATCH)];
    let kind = if songs.len() == 1 { "single" } else { "import" };
    submit(token, &payload(kind, songs))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listens_are_sent_as_listenbrainz_reads_them() {
        let song = Scrobble { artist: "A".into(), title: "T".into(), album: "R".into(), duration: Some(200), at: 1700, chosen: true };
        let body = payload("single", std::slice::from_ref(&song));
        assert_eq!(body["listen_type"], "single");
        let listen = &body["payload"][0];
        assert_eq!((listen["listened_at"].as_u64(), listen["track_metadata"]["artist_name"].as_str()), (Some(1700), Some("A")));
        assert_eq!(listen["track_metadata"]["release_name"], "R");
        assert_eq!(listen["track_metadata"]["additional_info"]["duration_ms"], 200_000);
        let now = payload("playing_now", &[Scrobble { album: String::new(), duration: None, ..song }]);
        assert!(now["payload"][0].get("listened_at").is_none() && now["payload"][0]["track_metadata"].get("release_name").is_none());
    }
}
