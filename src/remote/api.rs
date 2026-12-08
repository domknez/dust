//! What the remote's page gets and sends, as JSON: the state it shows
//! (`GET /api/state`, asked for every second) and its commands
//! (`POST /api/cmd`, `{"do": "next"}` and the like).

use super::{Request, View};
use crate::model::TrackId;
use crate::player::{Cmd, State, Status};
use serde_json::{Value, json};

/// Tracks after the one playing that the page lists.
const UPCOMING: usize = 50;

/// What the page shows: the player's `status` and what the app knows (`view`).
pub fn state(status: &Status, view: &View) -> Value {
    let state = match status.state {
        State::Stopped => "stopped",
        State::Loading => "loading",
        State::Playing => "playing",
        State::Paused => "paused",
    };
    let track = status.track.as_ref().map(|t| {
        // What the app said of it, once it's caught up with the player.
        let known = view.track.as_ref() == Some(&t.id);
        json!({
            "id": t.id.as_str(),
            "title": t.title,
            "artist": t.artist,
            "album": t.album,
            "duration": t.duration,
            "episode": t.is_episode(),
            "liked": known && view.liked,
            // Changes with the track, so the page loads it anew.
            "cover": (!known || view.cover.is_some()).then(|| format!("/api/cover?t={}", t.id.as_str())),
        })
    });
    let upcoming: Vec<Value> = status
        .queue
        .iter()
        .enumerate()
        .skip(status.index + 1)
        .take(UPCOMING)
        .map(|(index, t)| json!({ "index": index, "title": t.title, "artist": t.artist }))
        .collect();
    let moods: Vec<Value> = view.moods.iter().map(|(title, tuning)| json!({ "title": title, "tuning": tuning })).collect();
    json!({
        "state": state,
        "position": status.position,
        "speed": status.speed,
        "volume": status.volume,
        "track": track,
        "upcoming": upcoming,
        "speaker": status.output,
        "speakers": view.speakers,
        "endless": view.endless,
        "moods": moods,
        "can": { "like": view.can_like, "ban": view.can_ban },
        "error": status.error,
    })
}

/// What a command asks for: the player's to do, or the app's.
pub enum Command {
    Player(Cmd),
    App(Request),
}

/// The command in a request's `body`; None for one that isn't.
pub fn command(body: &[u8]) -> Option<Command> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let number = |key: &str| v[key].as_f64().filter(|n| n.is_finite());
    let id = || v["id"].as_str().filter(|id| !id.is_empty()).map(TrackId::new);
    Some(match v["do"].as_str()? {
        "toggle" => Command::Player(Cmd::Toggle),
        "next" => Command::Player(Cmd::Next),
        "prev" => Command::Player(Cmd::Prev),
        "seek" => Command::Player(Cmd::Seek(number("to")?.max(0.0))),
        "volume" => Command::Player(Cmd::Volume(number("to")?.clamp(0.0, 1.0) as f32)),
        "jump" => Command::Player(Cmd::JumpTo(v["index"].as_u64()? as usize)),
        "like" => Command::App(Request::Like(id()?, v["on"].as_bool()?)),
        "ban" => Command::App(Request::Ban { track: id()?, artist: v["artist"].as_bool().unwrap_or(false) }),
        "speaker" => Command::App(Request::Output(v["name"].as_str()?.to_string())),
        "flow" => Command::App(Request::Flow(v["tuning"].as_str().filter(|t| !t.is_empty()).map(str::to_string))),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;
    use std::sync::Arc;

    fn cmd(text: &str) -> Option<Command> {
        command(text.as_bytes())
    }

    #[test]
    fn commands_become_the_players_or_the_apps() {
        assert!(matches!(cmd(r#"{"do":"toggle"}"#), Some(Command::Player(Cmd::Toggle))));
        assert!(matches!(cmd(r#"{"do":"volume","to":3}"#), Some(Command::Player(Cmd::Volume(v))) if v == 1.0));
        assert!(matches!(cmd(r#"{"do":"seek","to":-4}"#), Some(Command::Player(Cmd::Seek(t))) if t == 0.0));
        assert!(matches!(cmd(r#"{"do":"jump","index":4}"#), Some(Command::Player(Cmd::JumpTo(4)))));
        let app = |text: &str| match cmd(text) {
            Some(Command::App(request)) => Some(request),
            _ => None,
        };
        assert_eq!(app(r#"{"do":"like","id":"7","on":false}"#), Some(Request::Like(TrackId::from(7), false)));
        assert_eq!(app(r#"{"do":"ban","id":"7","artist":true}"#), Some(Request::Ban { track: TrackId::from(7), artist: true }));
        assert_eq!(app(r#"{"do":"speaker","name":"Office"}"#), Some(Request::Output("Office".into())));
        assert_eq!(app(r#"{"do":"flow","tuning":""}"#), Some(Request::Flow(None)));
        for bad in [r#"{"do":"like"}"#, r#"{"do":"volume"}"#, r#"{"do":"format"}"#, "[]", "not json"] {
            assert!(cmd(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_state_shows_the_track_and_whats_next() {
        let queue: Vec<Track> = (1..=60).map(Track::test).collect();
        let status =
            Status { state: State::Playing, track: Some(queue[1].clone()), index: 1, queue: Arc::new(queue), ..Default::default() };
        let view = View {
            track: Some(TrackId::from(2)),
            liked: true,
            can_like: true,
            cover: Some("https://x/c.jpg".into()),
            ..Default::default()
        };
        let s = state(&status, &view);
        assert_eq!(s["state"], "playing");
        assert_eq!((s["track"]["id"].as_str(), s["track"]["liked"].as_bool()), (Some("2"), Some(true)));
        assert_eq!(s["track"]["cover"], "/api/cover?t=2");
        assert_eq!(s["upcoming"].as_array().map(Vec::len), Some(UPCOMING));
        assert_eq!(s["upcoming"][0]["index"], 2);
        assert!(state(&Status::default(), &View::default())["track"].is_null());
        let behind = state(&status, &View { track: Some(TrackId::from(1)), liked: true, ..view });
        assert_eq!(behind["track"]["liked"], false, "the app's word on the last track isn't this one's");
    }
}
