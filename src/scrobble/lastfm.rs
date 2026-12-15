//! Last.fm: dust's API account (the key in the code, the secret put in when it's
//! built), the listener's session from the browser sign-in, and the calls a
//! scrobbler makes. Calls are signed: an MD5 of the parameters in order, then the
//! secret.

use super::{Failed, Scrobble};
use md5::{Digest, Md5};
use serde_json::Value;
use std::time::Duration;

const API: &str = "https://ws.audioscrobbler.com/2.0/";
const KEY: &str = "73520f2985ffbe650fa5dd25b36a41d5";
/// The most scrobbles in one call.
pub const BATCH: usize = 50;

/// dust's secret for Last.fm, put in when it's built (`LASTFM_SECRET`): None in a
/// build without it, which can't sign in to Last.fm.
pub fn secret() -> Option<&'static str> {
    option_env!("LASTFM_SECRET").map(str::trim).filter(|s| !s.is_empty())
}

pub fn available() -> bool {
    secret().is_some()
}

fn agent() -> ureq::Agent {
    crate::http::agent(crate::http::USER_AGENT, Some(Duration::from_secs(20)))
}

/// `api_sig`: the parameters by name, each name then value, then the secret, as MD5.
fn signature(params: &[(String, String)], secret: &str) -> String {
    let mut sorted: Vec<&(String, String)> = params.iter().filter(|(k, _)| k != "format" && k != "callback").collect();
    sorted.sort_by(|a, b| a.0.cmp(&b.0));
    let mut text = String::new();
    for (k, v) in sorted {
        text.push_str(k);
        text.push_str(v);
    }
    text.push_str(secret);
    Md5::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// Call `method` with `params` (signed), by POST.
fn call(method: &str, mut params: Vec<(String, String)>) -> Result<Value, Failed> {
    let secret = secret().ok_or_else(|| Failed::Refused("this build of dust can't sign in to Last.fm".into()))?;
    params.push(("method".into(), method.into()));
    params.push(("api_key".into(), KEY.into()));
    let sig = signature(&params, secret);
    params.push(("api_sig".into(), sig));
    params.push(("format".into(), "json".into()));
    let form: Vec<(&str, &str)> = params.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let reply = agent().post(API).config().http_status_as_error(false).build().send_form(form).map_err(|e| Failed::Later(e.to_string()))?;
    let status = reply.status().as_u16();
    let v: Value = reply.into_body().read_json().map_err(|e| Failed::Later(format!("Last.fm answered {status}: {e}")))?;
    match v["error"].as_u64() {
        None if status < 400 => Ok(v),
        None => Err(Failed::Later(format!("Last.fm answered {status}"))),
        Some(code) => Err(failure(code, v["message"].as_str().unwrap_or_default())),
    }
}

/// What a Last.fm error code means for a scrobble: try later, or not at all.
fn failure(code: u64, message: &str) -> Failed {
    let text = format!("Last.fm: {message} ({code})");
    match code {
        // Session expired or revoked, key suspended: until signed in again.
        4 | 9 | 10 | 14 | 26 => Failed::SignedOut(text),
        // Service offline, temporary error, rate limit.
        8 | 11 | 16 | 29 => Failed::Later(text),
        _ => Failed::Refused(text),
    }
}

/// A sign-in under way: the token the listener allows in the browser.
pub struct SignIn {
    token: String,
}

impl SignIn {
    pub fn start() -> Result<SignIn, Failed> {
        let v = call("auth.getToken", Vec::new())?;
        let token = v["token"].as_str().filter(|t| !t.is_empty()).ok_or_else(|| Failed::Later("Last.fm sent no token".into()))?;
        Ok(SignIn { token: token.to_string() })
    }

    /// Where the listener allows dust.
    pub fn page(&self) -> String {
        format!("https://www.last.fm/api/auth/?api_key={KEY}&token={}", self.token)
    }

    /// The session (its key, the user's name) once allowed; None while it isn't yet.
    pub fn session(&self) -> Result<Option<(String, String)>, Failed> {
        match call("auth.getSession", vec![("token".into(), self.token.clone())]) {
            Ok(v) => {
                let s = &v["session"];
                match (s["key"].as_str(), s["name"].as_str()) {
                    (Some(key), Some(name)) => Ok(Some((key.to_string(), name.to_string()))),
                    _ => Err(Failed::Later("Last.fm sent no session".into())),
                }
            }
            // Not allowed yet.
            Err(Failed::SignedOut(e)) if e.ends_with("(14)") => Ok(None),
            Err(e) => Err(e),
        }
    }
}

fn song_params(song: &Scrobble, i: Option<usize>) -> Vec<(String, String)> {
    let name = |k: &str| i.map_or_else(|| k.to_string(), |i| format!("{k}[{i}]"));
    let mut params = vec![(name("artist"), song.artist.clone()), (name("track"), song.title.clone())];
    if !song.album.is_empty() {
        params.push((name("album"), song.album.clone()));
    }
    if let Some(duration) = song.duration {
        params.push((name("duration"), duration.to_string()));
    }
    if i.is_some() {
        params.push((name("timestamp"), song.at.to_string()));
        if !song.chosen {
            params.push((name("chosenByUser"), "0".into()));
        }
    }
    params
}

fn with_session(session: &str, mut params: Vec<(String, String)>) -> Vec<(String, String)> {
    params.push(("sk".into(), session.to_string()));
    params
}

pub fn now_playing(session: &str, song: &Scrobble) -> Result<(), Failed> {
    call("track.updateNowPlaying", with_session(session, song_params(song, None))).map(drop)
}

/// Scrobble up to [`BATCH`] songs.
pub fn scrobble(session: &str, songs: &[Scrobble]) -> Result<(), Failed> {
    let params: Vec<(String, String)> = songs.iter().take(BATCH).enumerate().flat_map(|(i, s)| song_params(s, Some(i))).collect();
    call("track.scrobble", with_session(session, params)).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_are_signed_by_their_parameters_in_order() {
        let params: Vec<(String, String)> = [("method", "auth.getSession"), ("api_key", "xxx"), ("token", "yyy"), ("format", "json")]
            .map(|(k, v)| (k.into(), v.into()))
            .to_vec();
        // md5("api_keyxxxmethodauth.getSessiontokenyyysecret")
        assert_eq!(signature(&params, "secret"), "16f6531c029f18b4bef6b36971bbdf4c");
    }

    #[test]
    fn songs_become_indexed_parameters() {
        let song = Scrobble { artist: "A".into(), title: "T".into(), album: String::new(), duration: Some(200), at: 1700, chosen: true };
        let params = song_params(&song, Some(3));
        assert_eq!(
            params,
            vec![
                ("artist[3]".into(), "A".into()),
                ("track[3]".into(), "T".into()),
                ("duration[3]".into(), "200".into()),
                ("timestamp[3]".into(), "1700".into())
            ]
        );
        let radio = song_params(&Scrobble { chosen: false, duration: None, ..song }, Some(0));
        assert!(radio.contains(&("chosenByUser[0]".into(), "0".into())), "a station picked it");
    }

    #[test]
    fn errors_say_whether_to_try_again() {
        assert!(matches!(failure(9, "Invalid session key"), Failed::SignedOut(_)));
        assert!(matches!(failure(29, "Rate limit"), Failed::Later(_)));
        assert!(matches!(failure(6, "Invalid parameters"), Failed::Refused(_)));
    }
}
