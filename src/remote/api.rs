//! What the remote's page gets and sends, as JSON: the state it shows
//! (`GET /api/state`, asked for every second) and its commands
//! (`POST /api/cmd`, `{"do": "next"}` and the like).

use super::{Request, View};
use crate::model::{Track, TrackId};
use crate::player::{Cmd, State, Status};
use serde_json::{Value, json};

/// Tracks after the one playing that the page lists.
const UPCOMING: usize = 50;
/// Songs a guest may have waiting in the queue at once.
pub const GUEST_WAITING: usize = 3;
/// The longest guest name kept, in characters.
const GUEST_NAME: usize = 24;
/// Songs a search shows a guest.
const FOUND: usize = 25;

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
            "radio": t.is_radio(),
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
        .map(|(index, t)| json!({ "index": index, "title": t.title, "artist": t.artist, "guest": t.guest.as_ref().map(|g| &g.name) }))
        .collect();
    let moods: Vec<Value> = view.moods.iter().map(|(title, tuning)| json!({ "title": title, "tuning": tuning })).collect();
    let stations: Vec<Value> = view.stations.iter().map(|(id, name, about)| json!({ "id": id, "name": name, "about": about })).collect();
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
        "stations": stations,
        "can": { "like": view.can_like, "ban": view.can_ban },
        "error": status.error,
    })
}

/// What a guest's page shows: the track playing and what's next, no more.
pub fn guest_state(status: &Status, view: &View) -> Value {
    let track = status.track.as_ref().map(|t| {
        let known = view.track.as_ref() == Some(&t.id);
        json!({
            "title": t.title,
            "artist": t.artist,
            "cover": (!known || view.cover.is_some()).then(|| format!("/api/cover?t={}", t.id.as_str())),
        })
    });
    let upcoming: Vec<Value> = status
        .queue
        .iter()
        .skip(status.index + 1)
        .take(UPCOMING)
        .map(|t| json!({ "title": t.title, "artist": t.artist, "guest": t.guest.as_ref().map(|g| &g.name) }))
        .collect();
    json!({ "track": track, "upcoming": upcoming })
}

/// What a search found that a guest may add: songs that play now.
pub fn found(tracks: &[Track]) -> Vec<&Track> {
    tracks.iter().filter(|t| t.available && t.is_song()).take(FOUND).collect()
}

/// The songs a search found, for the page.
pub fn found_json(tracks: &[&Track]) -> Value {
    let tracks: Vec<Value> = tracks
        .iter()
        .map(|t| json!({ "id": t.id.as_str(), "title": t.title, "artist": t.artist, "album": t.album, "duration": t.duration }))
        .collect();
    json!({ "tracks": tracks })
}

/// A guest's pick in a request's `body` (`{"id": …, "name": …}`): the song's id
/// and the guest's name, tidied; None without either.
pub fn guest_pick(body: &[u8]) -> Option<(TrackId, String)> {
    let v: Value = serde_json::from_slice(body).ok()?;
    let id = v["id"].as_str().filter(|id| !id.is_empty()).map(TrackId::new)?;
    let name: String = v["name"].as_str()?.chars().filter(|&c| !c.is_control() && !invisible(c)).collect();
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(GUEST_NAME).collect();
    name.chars().any(char::is_alphanumeric).then_some((id, name))
}

/// Characters that show nothing or turn text around (zero-width, direction marks).
fn invisible(c: char) -> bool {
    matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206f}' | '\u{feff}')
}

/// Why a guest's pick isn't added, if it isn't: it's waiting already, or they
/// have as many waiting as they may. `sent`: picks on their way to the player,
/// not yet in `status` (the song, and whose).
pub fn refuse_pick(status: &Status, sent: &[(TrackId, String)], id: &TrackId, guest: &str) -> Option<String> {
    let upcoming = || status.queue.iter().skip(status.index + 1);
    if upcoming().any(|t| t.id == *id) || sent.iter().any(|(sent, _)| sent == id) {
        return Some("It's in the queue already".into());
    }
    let waiting =
        upcoming().filter(|t| t.guest.as_ref().is_some_and(|g| g.id == guest)).count() + sent.iter().filter(|(_, g)| g == guest).count();
    (waiting >= GUEST_WAITING).then(|| format!("You have {GUEST_WAITING} songs waiting; add more once one has played"))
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
        "station" => Command::App(Request::Station(v["id"].as_str().filter(|id| !id.is_empty())?.to_string())),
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
        assert_eq!(app(r#"{"do":"station","id":"radio:u1"}"#), Some(Request::Station("radio:u1".into())));
        assert!(cmd(r#"{"do":"station","id":""}"#).is_none());
        for bad in [r#"{"do":"like"}"#, r#"{"do":"volume"}"#, r#"{"do":"format"}"#, "[]", "not json"] {
            assert!(cmd(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_guests_pick_needs_a_song_and_a_tidy_name() {
        let pick = |text: &str| guest_pick(text.as_bytes());
        assert_eq!(pick(r#"{"id":"7","name":"  Ana \n Marija\u200b  "}"#), Some((TrackId::from(7), "Ana Marija".into())));
        assert!(pick(r#"{"id":"7","name":"\u200b\u202e"}"#).is_none(), "nothing to see");
        assert_eq!(pick(&format!(r#"{{"id":"7","name":"{}"}}"#, "x".repeat(40))).map(|(_, n)| n.len()), Some(GUEST_NAME));
        for bad in [r#"{"id":"7","name":" "}"#, r#"{"id":"","name":"Ana"}"#, r#"{"name":"Ana"}"#, "nope"] {
            assert!(pick(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn guests_wait_their_turn_a_few_songs_each() {
        let by = |id, guest: Option<&str>| Track {
            guest: guest.map(|g| Arc::new(crate::model::Guest { id: g.into(), name: format!("{g}'s name") })),
            ..Track::test(id)
        };
        let queue = vec![by(1, Some("Ana")), by(2, None), by(3, Some("Ana")), by(4, Some("Ana")), by(5, Some("Ivo"))];
        let status = Status { track: Some(queue[1].clone()), index: 1, queue: Arc::new(queue), ..Default::default() };
        assert!(refuse_pick(&status, &[], &TrackId::from(5), "Ivo").is_some(), "waiting already");
        assert_eq!(refuse_pick(&status, &[], &TrackId::from(1), "Ivo"), None, "played already: may come again");
        assert_eq!(refuse_pick(&status, &[], &TrackId::from(9), "Ana"), None, "two of hers wait; the one played doesn't count");
        let sent = [(TrackId::from(8), "Ana".to_string())];
        assert!(refuse_pick(&status, &sent, &TrackId::from(9), "Ana").is_some(), "the third is on its way");
        assert!(refuse_pick(&status, &sent, &TrackId::from(8), "Ivo").is_some(), "on its way: in the queue already");
        let queue = vec![by(1, None), by(2, Some("Ana")), by(3, Some("Ana")), by(4, Some("Ana"))];
        let status = Status { index: 0, queue: Arc::new(queue), ..Default::default() };
        assert!(refuse_pick(&status, &[], &TrackId::from(9), "Ana").is_some(), "three waiting");
        assert!(refuse_pick(&status, &[], &TrackId::from(9), "Ivo").is_none());
    }

    #[test]
    fn guests_find_songs_that_play() {
        let soon = Track { available: false, ..Track::test(2) };
        let tracks = vec![Track::test(1), soon, Track::test(3)];
        let found = found(&tracks);
        assert_eq!(found.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["1", "3"]);
        assert_eq!(found_json(&found)["tracks"][1]["title"], "Song 3");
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
        let radio = View { stations: vec![("radio:u1".into(), "Jazz FM".into(), "jazz · GB".into())], ..View::default() };
        assert_eq!(state(&Status::default(), &radio)["stations"][0]["name"], "Jazz FM");
        let behind = state(&status, &View { track: Some(TrackId::from(1)), liked: true, ..view });
        assert_eq!(behind["track"]["liked"], false, "the app's word on the last track isn't this one's");
    }
}
