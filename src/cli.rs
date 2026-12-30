//! Command-line modes besides the app itself: the login helper and diagnostics.
//!
//! - `--tone [speaker | ip:port]`  4 s test tone on an output
//! - `--list-speakers`            AirPlay speakers found on the network (silent)
//! - `--check-update`             is a newer release out, and can this copy install it
//! - `--self-update`              install the latest release in place (no relaunch)
//! - `--uninstall [--quiet]`     take an installed dust off this computer (Windows)
//! - `--debug-home`                home page structure for the stored session
//! - `--debug-page <id>`           another page's structure (channels/explore, channels/rock, ...)
//! - `--debug-search <query>`      search results: track count and card sections
//! - `--debug-api <method> [json]` raw gw-light reply, for exploring the API
//! - `--debug-artist <id>`         an artist page: top tracks and card sections
//! - `--debug-link <url>`          what a pasted Deezer link resolves to
//! - `--debug-likes`               how many tracks, albums and artists the account likes
//! - `--debug-tracks <kind> <id>`  what a home item plays (mix|album|artist|artistmix|playlist|trackmix, or flow [mood])
//! - `--debug-stream <playlist> [n]`  stream resolution per track, incl. fallbacks
//! - `--debug-decode <playlist> [quality] [start s]`  decrypt and decode 10 s of the first track (no sound)

use crate::credentials;
use crate::deezer::Deezer;
use crate::model::{Origin, PlaylistId, Quality, Section};
use crate::output::airplay::{AirPlaySink, Device, Discovery};
use crate::output::local::LocalSink;
use crate::output::{RATE, Sink};
use std::time::{Duration, Instant};

pub enum Command {
    #[cfg(feature = "login-window")]
    LoginWindow,
    Tone(Option<String>),
    ListSpeakers,
    CheckUpdate,
    SelfUpdate,
    #[cfg(windows)]
    Uninstall {
        quiet: bool,
    },
    DebugHome,
    DebugPage(String),
    DebugSearch(String),
    DebugArtist(String),
    DebugLink(String),
    DebugLikes,
    DebugApi {
        method: String,
        body: String,
    },
    DebugTracks {
        kind: String,
        id: String,
    },
    DebugStream {
        playlist: u64,
        count: usize,
    },
    DebugDecode {
        playlist: u64,
        quality: Quality,
        start: f64,
    },
    /// A diagnostic asked for wrongly: what's wrong with it.
    Invalid(String),
}

/// The next argument as a `T`, which `what` must be.
fn required<T: std::str::FromStr>(args: &mut impl Iterator<Item = String>, what: &str) -> Result<T, String> {
    let arg = args.next().ok_or_else(|| format!("missing {what}"))?;
    arg.parse().map_err(|_| format!("{what} {arg:?} isn't valid"))
}

/// The next argument as a `T` if there is one; `default` without. One that's
/// there but wrong is an error, not the default.
fn optional<T: std::str::FromStr>(args: &mut impl Iterator<Item = String>, what: &str, default: T) -> Result<T, String> {
    match args.next() {
        None => Ok(default),
        Some(arg) => arg.parse().map_err(|_| format!("{what} {arg:?} isn't valid")),
    }
}

impl Command {
    /// None means: run the app.
    pub fn parse(mut args: impl Iterator<Item = String>) -> Option<Command> {
        let cmd = match args.next()?.as_str() {
            #[cfg(feature = "login-window")]
            crate::login::ARG => Command::LoginWindow,
            "--tone" => Command::Tone(args.next()),
            "--list-speakers" => Command::ListSpeakers,
            "--check-update" => Command::CheckUpdate,
            "--self-update" => Command::SelfUpdate,
            #[cfg(windows)]
            crate::install::UNINSTALL_ARG => Command::Uninstall { quiet: args.next().as_deref() == Some(crate::install::QUIET_ARG) },
            "--debug-home" => Command::DebugHome,
            "--debug-page" => Command::DebugPage(args.next().unwrap_or_default()),
            "--debug-api" => {
                Command::DebugApi { method: args.next().unwrap_or_default(), body: args.next().unwrap_or_else(|| "{}".into()) }
            }
            "--debug-likes" => Command::DebugLikes,
            "--debug-link" => Command::DebugLink(args.next().unwrap_or_default()),
            "--debug-artist" => Command::DebugArtist(args.next().unwrap_or_default()),
            "--debug-search" => Command::DebugSearch(args.collect::<Vec<_>>().join(" ")),
            "--debug-tracks" => Command::DebugTracks { kind: args.next().unwrap_or_default(), id: args.next().unwrap_or_default() },
            "--debug-stream" => {
                let mut stream =
                    || Ok(Command::DebugStream { playlist: required(&mut args, "playlist id")?, count: optional(&mut args, "count", 10)? });
                stream().unwrap_or_else(Command::Invalid)
            }
            "--debug-decode" => {
                let mut decode = || {
                    let playlist = required(&mut args, "playlist id")?;
                    let quality = match args.next() {
                        None => Quality::Mp3_320,
                        Some(q) => Quality::from_key(&q).ok_or_else(|| {
                            let keys: Vec<&str> = Quality::ALL.iter().map(|q| q.key()).collect();
                            format!("quality {q:?} isn't one of {}", keys.join(", "))
                        })?,
                    };
                    Ok(Command::DebugDecode { playlist, quality, start: optional(&mut args, "start", 0.0)? })
                };
                decode().unwrap_or_else(Command::Invalid)
            }
            _ => return None,
        };
        Some(cmd)
    }

    pub fn run(self) {
        match self {
            #[cfg(feature = "login-window")]
            Command::LoginWindow => crate::login::run_window(),
            Command::Tone(target) => tone(target),
            Command::ListSpeakers => list_speakers(),
            Command::CheckUpdate => check_update(),
            Command::SelfUpdate => self_update(),
            #[cfg(windows)]
            Command::Uninstall { quiet } => crate::ui::setup::uninstall(quiet),
            Command::DebugHome => debug_home(&logged_in()),
            Command::DebugPage(id) => debug_page(&logged_in(), &id),
            Command::DebugSearch(query) => debug_search(&logged_in(), &query),
            Command::DebugArtist(id) => debug_artist(&logged_in(), &id),
            Command::DebugLikes => match logged_in().likes() {
                Ok(l) => println!("{} tracks, {} albums, {} artists", l.tracks.len(), l.albums.len(), l.artists.len()),
                Err(e) => println!("error: {e}"),
            },
            Command::DebugLink(url) => println!("{:?}", logged_in().resolve_link(&url)),
            Command::DebugApi { method, body } => debug_api(&logged_in(), &method, &body),
            Command::DebugTracks { kind, id } => debug_tracks(&logged_in(), &kind, &id),
            Command::DebugStream { playlist, count } => debug_stream(&logged_in(), playlist, count),
            Command::DebugDecode { playlist, quality, start } => debug_decode(&logged_in(), playlist, quality, start),
            Command::Invalid(problem) => {
                eprintln!("dust: {problem}");
                std::process::exit(2);
            }
        }
    }
}

fn logged_in() -> Deezer {
    let arl = credentials::load(crate::deezer::ID).expect("no stored session; log in with the app first");
    Deezer::login_as(&arl, credentials::load_profile(crate::deezer::ID)).expect("login")
}

/// Play a 440 Hz tone for 4 s on the local output or an AirPlay speaker.
fn tone(target: Option<String>) {
    let mut sink: Box<dyn Sink> = match target {
        None => Box::new(LocalSink::new(0.5).expect("local output")),
        Some(target) => Box::new(AirPlaySink::connect(&find_speaker(&target), 0.3).expect("AirPlay connect")),
    };
    if std::env::var_os("DUST_TONE_FLUSH").is_some() {
        sink.flush(); // what the player does right after switching output (seek)
    }
    let mut n = 0u32;
    let mut chunk = Vec::with_capacity(2048);
    while n < RATE * 4 {
        chunk.clear();
        for _ in 0..1024 {
            let v = ((n as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin() * 8000.0) as i16;
            chunk.extend([v, v]);
            n += 1;
        }
        while sink.write(&chunk) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    while sink.pending_frames() > 0 {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(sink.latency_frames() as u64 * 1000 / RATE as u64));
    drop(sink);
    println!("done");
}

/// Browse, search again once, and print what was found, with the protocol each uses.
fn list_speakers() {
    let discovery = Discovery::start(|| {}).expect("mDNS");
    std::thread::sleep(Duration::from_millis(3500));
    // Exercise a fresh search too (what waking from sleep triggers).
    discovery.refresh();
    std::thread::sleep(Duration::from_secs(2));
    for d in discovery.devices() {
        let protocol = if d.ap2 { "AirPlay 2" } else { "AirPlay 1" };
        let addrs: Vec<String> = d.addrs.iter().map(|a| a.to_string()).collect();
        let note = if d.supported { "" } else { "  (unsupported)" };
        println!("{:<24} {protocol:<10} {}{note}", d.name, addrs.join(", "));
    }
}

fn check_update() {
    match crate::update::check() {
        Ok(Some(release)) => {
            println!("dust {} is available (you have {})", release.version, crate::update::CURRENT);
            println!("installs in place: {}", crate::update::can_install(&release));
            println!("{}", release.page);
        }
        Ok(None) => println!("dust {} is the latest version", crate::update::CURRENT),
        Err(e) => println!("check failed: {e}"),
    }
}

fn self_update() {
    let release = match crate::update::check() {
        Ok(Some(release)) => release,
        Ok(None) => return println!("dust {} is the latest version", crate::update::CURRENT),
        Err(e) => return println!("check failed: {e}"),
    };
    let progress = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    match crate::update::install(&release, &progress) {
        Ok(_) => println!("installed dust {}; start it again to use it", release.version),
        Err(e) => println!("update failed: {e}"),
    }
}

/// A speaker by name (via mDNS), or directly by `ip:port` (for test receivers;
/// DUST_AP2=1 / DUST_PTP=1 select the AirPlay 2 / PTP paths).
fn find_speaker(target: &str) -> Device {
    if let Ok(addr) = target.parse() {
        return Device {
            id: target.into(),
            name: target.into(),
            addrs: vec![addr],
            supported: true,
            password: false,
            auth_setup: false,
            ap2: std::env::var_os("DUST_AP2").is_some(),
            ptp: std::env::var_os("DUST_PTP").is_some(),
            model: String::new(),
        };
    }
    let discovery = Discovery::start(|| {}).expect("mDNS");
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Some(d) = discovery.devices().into_iter().find(|d| d.name == target) {
            println!("connecting to {d:?}");
            return d;
        }
        assert!(Instant::now() < deadline, "AirPlay device {target:?} not found");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn debug_home(client: &Deezer) {
    print_sections(&client.home().expect("home"), 8);
}

fn debug_page(client: &Deezer, id: &str) {
    match client.page(id) {
        Ok(page) => {
            println!("# {}", page.title);
            print_sections(&page.sections, 8);
        }
        Err(e) => println!("error: {e}"),
    }
}

/// Each section's title, size and first `shown` cards.
fn print_sections(sections: &[Section], shown: usize) {
    for sec in sections {
        let grid = if sec.grid { ", grid" } else { "" };
        println!("\n## {} ({} items{grid}) more={:?}", sec.title, sec.items.len(), sec.more);
        for it in sec.items.iter().take(shown) {
            println!("  - {:?}:{} | {} | {} | pic={:?}", it.kind, it.id, it.title, it.subtitle, it.picture);
        }
    }
}

fn debug_search(client: &Deezer, query: &str) {
    let results = client.search(query).expect("search");
    println!("{} tracks", results.tracks.len());
    results.tracks.iter().take(3).for_each(|t| println!("  {} – {}", t.artist, t.title));
    print_sections(&results.sections, 4);
}

fn debug_artist(client: &Deezer, id: &str) {
    let page = client.artist(id).expect("artist");
    println!("{} ({} fans), picture {:?}", page.name, page.fans, page.picture);
    println!("{} top tracks", page.top.len());
    page.top
        .iter()
        .take(3)
        .for_each(|t| println!("  {} – {} {:?}", t.artist, t.title, t.artists.iter().map(|a| &a.id).collect::<Vec<_>>()));
    print_sections(&page.sections, 4);
}

fn debug_api(client: &Deezer, method: &str, body: &str) {
    let body = serde_json::from_str(body).expect("body must be JSON");
    match client.call_raw(method, body) {
        Ok(reply) => println!("{}", serde_json::to_string_pretty(&reply).unwrap_or_default()),
        Err(e) => println!("error: {e}"),
    }
}

fn debug_tracks(client: &Deezer, kind: &str, id: &str) {
    let tracks = match kind {
        "flow" => client.flow(Some(id).filter(|mood| !mood.is_empty())),
        "mix" => client.mix(id),
        "album" => client.album(id),
        "artist" => client.artist_top(id),
        "artistmix" => client.artist_mix(id),
        "trackmix" => client.track_mix(id),
        _ => client.playlist(&PlaylistId::new(id)),
    };
    match tracks {
        Ok(t) => {
            println!("{} tracks", t.len());
            for t in t.iter().take(12) {
                let note = if t.available { String::new() } else { format!("  (unavailable, from {:?})", t.available_from) };
                println!("  {} – {}{note}", t.artist, t.title);
            }
        }
        Err(e) => println!("error: {e}"),
    }
}

fn debug_stream(client: &Deezer, playlist: u64, count: usize) {
    for t in client.playlist(&PlaylistId::from(playlist)).expect("playlist").iter().take(count) {
        let how = match client.stream_source(t, Quality::Mp3_320) {
            Ok(s) if s.song_id != t.id => format!("OK via fallback {} ({:?})", s.song_id, s.format),
            Ok(s) => format!("OK ({:?})", s.format),
            Err(e) => {
                let fallback = match &t.origin {
                    Origin::Deezer(song) => song.fallback.as_ref().map(|f| f.0),
                    _ => None,
                };
                format!("FAIL {e} (fallback: {fallback:?})")
            }
        };
        println!("{:<50} {how}", format!("{} – {}", t.artist, t.title));
    }
}

/// End-to-end check of the playback pipeline: resolve, download, decrypt and decode
/// ~10 s of the first playable track, without an audio device.
fn debug_decode(client: &Deezer, playlist: u64, quality: Quality, start: f64) {
    use crate::media::{Decoded, Playback};
    for track in client.playlist(&PlaylistId::from(playlist)).expect("playlist").iter().take(5) {
        log_info!("opening {} – {}", track.artist, track.title);
        let mut playback = match client.open_track(track, quality, start) {
            Ok(p) => p,
            Err(e) => {
                println!("{} – {}: {e}", track.artist, track.title);
                continue;
            }
        };
        log_info!("opened as {:?}", playback.format());
        let (mut samples, mut seconds, mut first) = (Vec::new(), start, None);
        while seconds < start + 10.0 {
            match playback.decode_next(&mut samples) {
                Decoded::Audio { ends_at } => {
                    first.get_or_insert(ends_at);
                    seconds = ends_at
                }
                Decoded::Nothing => {}
                Decoded::End => break,
                Decoded::Broken(e) => {
                    println!("{} – {}: {e}", track.artist, track.title);
                    break;
                }
            }
        }
        let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
        println!(
            "{} – {}: decoded {:.1}–{seconds:.1} s as {:?}, {} samples, peak {peak}",
            track.artist,
            track.title,
            first.unwrap_or(start),
            playback.format(),
            samples.len()
        );
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Option<Command> {
        Command::parse(args.iter().map(|a| a.to_string()))
    }

    #[test]
    fn diagnostics_say_what_is_wrong_with_their_arguments() {
        assert!(parse(&[]).is_none(), "no arguments: the app");
        assert!(matches!(parse(&["--debug-stream", "42"]), Some(Command::DebugStream { playlist: 42, count: 10 })));
        assert!(matches!(parse(&["--debug-stream"]), Some(Command::Invalid(p)) if p == "missing playlist id"));
        assert!(matches!(parse(&["--debug-stream", "42", "many"]), Some(Command::Invalid(_))), "not quietly 10");
        assert!(matches!(
            parse(&["--debug-decode", "7", "flac", "30"]),
            Some(Command::DebugDecode { playlist: 7, quality: Quality::Flac, start: 30.0 })
        ));
        assert!(matches!(parse(&["--debug-decode", "7", "best"]), Some(Command::Invalid(_))));
    }

    #[cfg(windows)]
    #[test]
    fn uninstalling_never_opens_the_app() {
        assert!(matches!(parse(&["--uninstall"]), Some(Command::Uninstall { quiet: false })));
        assert!(matches!(parse(&["--uninstall", "--quiet"]), Some(Command::Uninstall { quiet: true })));
    }
}
