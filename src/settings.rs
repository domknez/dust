//! Tiny `key=value` settings file in the platform config directory, read and
//! written as typed [`Prefs`].

use crate::model::{PlaylistId, Quality};
use crate::player::Repeat;
use crate::source::{KINDS, SourceId};
use crate::ui::{Accent, Appearance};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Whether dust checks for updates until told otherwise. Builds without the `self-update`
/// feature (a package manager updates them) don't; it can still be switched on in Settings.
const AUTO_UPDATE: bool = cfg!(feature = "self-update");

/// dust's folder in the platform config directory.
pub fn dir() -> Option<PathBuf> {
    path().and_then(|p| p.parent().map(|d| d.to_path_buf()))
}

fn path() -> Option<PathBuf> {
    let env = |k| std::env::var_os(k).map(PathBuf::from);
    let base = if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library/Application Support"))
    } else if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    }?;
    Some(base.join("dust").join("settings.conf"))
}

/// The listener's preferences, as kept in the settings file. Change them with
/// [`Prefs::update`], which saves what changed.
#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// The music source used last time.
    pub source: SourceId,
    pub quality: Quality,
    pub theme: Appearance,
    /// The colour of what's playing, what's picked and the main buttons.
    pub accent: Accent,
    /// How big text and controls are (one of [`UI_SCALES`]).
    pub ui_scale: f32,
    /// Send listen reports (Deezer history, Flow, Last.fm; server scrobbles).
    pub report_listens: bool,
    pub shuffle: bool,
    pub repeat: Repeat,
    /// AirPlay speaker (by name) to play on; None for this computer.
    pub output: Option<String>,
    pub volume: f32,
    /// Seconds each track blends into the next; 0 for none.
    pub crossfade: u8,
    /// Turn each track up or down to dust's reference loudness (off: as mastered).
    pub even_loudness: bool,
    /// The equalizer is on, with these band gains (dB).
    pub eq_on: bool,
    pub eq: crate::player::dsp::eq::Gains,
    /// How fast podcast episodes play (one of [`PODCAST_SPEEDS`]).
    pub podcast_speed: f32,
    /// Radio stations listed stream at least this many kbps (one of
    /// [`RADIO_BITRATES`]); 0 lists them all.
    pub radio_min_bitrate: u16,
    pub auto_update: bool,
    /// The sidebar's playlist list is shown.
    pub sidebar_playlists: bool,
    /// New releases from the artists followed and listened to go in the Crate.
    pub release_alerts: bool,
    /// The Crate is used; off hides it everywhere (what's in it is kept).
    pub crate_on: bool,
    /// Plays are recorded; off also hides what's made from them (what was
    /// recorded is kept).
    pub history_on: bool,
    /// The lyrics page and its button.
    pub lyrics: bool,
    /// The songs radio stations play are looked up in the source, to love them
    /// or save them to the Crate.
    pub radio_songs: bool,
    /// The alarm is set: at `alarm_at` (minutes after midnight) on `alarm_days`
    /// (bits, Monday first), it plays `alarm_play`, the volume coming up over
    /// `alarm_fade` minutes. `alarm_last` is the day it last went off.
    pub alarm_on: bool,
    pub alarm_at: u16,
    pub alarm_days: u8,
    pub alarm_play: String,
    pub alarm_fade: u8,
    pub alarm_last: String,
    /// AirPlay speakers are looked for on the network.
    pub airplay: bool,
    /// Artist pages show genres, looked up on MusicBrainz.
    pub genres: bool,
    /// A system notification tells each new track while dust is in the background.
    pub notify_tracks: bool,
    /// "Show all" search results as a list rather than a grid of cards.
    pub results_list: bool,
    /// The phone remote: a page on the local network that controls dust.
    pub remote_on: bool,
    /// What a phone needs to get in (from the QR code); made when the remote is
    /// first turned on, and anew to lock out every phone let in before.
    pub remote_key: String,
    /// The port the remote's page is on, kept so a phone's bookmark keeps working.
    pub remote_port: u16,
    /// Global shortcuts: play/pause, next, previous, love and don't play this
    /// from any app.
    pub global_keys: bool,
    /// An icon in the menu bar (system tray) with a menu to control playback.
    pub tray: bool,
    /// Party mode: guests add songs from a page of their own (needs the remote).
    pub party: bool,
    /// What a guest needs to get in (the party code); made when party mode is first
    /// turned on.
    pub party_key: String,
    /// Sidebar pages turned off, by [`crate::ui::Page`] key.
    pub hidden_pages: Vec<String>,
    /// Playlists tracks were last added to, the latest first: "Add to playlist"
    /// offers them on top and ⌘D adds to the first. Ids of every source mix here;
    /// each offers only its own.
    pub recent_playlists: Vec<PlaylistId>,
    /// The folder the Crate and play history are synced through; None keeps them
    /// on this computer only.
    pub sync_folder: Option<PathBuf>,
    /// This computer's name in the sync folder's file names; made when sync is
    /// first turned on.
    pub device: String,
    /// The settings file changes are saved to; None keeps them in memory.
    file: Option<PathBuf>,
}

impl Prefs {
    /// The saved preferences (defaults for anything missing or unreadable).
    pub fn load() -> Prefs {
        let file = path();
        Prefs { file: file.clone(), ..Prefs::parse(&file.as_deref().map(read).unwrap_or_default()) }
    }

    /// Preferences from a settings file's text, not tied to the file: changes stay
    /// in memory.
    pub fn parse(text: &str) -> Prefs {
        let saved = entries(text);
        let get = |k: &str| saved.get(k).map(String::as_str);
        Prefs {
            source: get("source").and_then(SourceId::from_key).unwrap_or(KINDS[0]),
            quality: get("quality").and_then(Quality::from_key).unwrap_or(Quality::Mp3_320),
            theme: get("theme").and_then(Appearance::from_key).unwrap_or(Appearance::System),
            accent: get("accent").and_then(Accent::from_key).unwrap_or(Accent::Lime),
            ui_scale: get("ui_scale").and_then(|v| v.parse::<f32>().ok()).filter(|v| UI_SCALES.contains(v)).unwrap_or(1.0),
            // Switches that are on unless turned off.
            report_listens: get("report_listens") != Some("false"),
            shuffle: get("shuffle") == Some("true"),
            repeat: get("repeat").map_or(Repeat::Off, Repeat::from_key),
            output: get("output").filter(|o| !o.is_empty()).map(str::to_string),
            volume: get("volume").and_then(|v| v.parse::<f32>().ok()).map_or(0.5, |v| v.clamp(0.0, 1.0)),
            crossfade: get("crossfade").and_then(|v| v.parse::<u8>().ok()).map_or(0, |v| v.min(MAX_CROSSFADE)),
            even_loudness: get("even_loudness") == Some("true"),
            eq_on: get("eq_on") == Some("true"),
            eq: get("eq").and_then(parse_gains).unwrap_or_default(),
            podcast_speed: get("podcast_speed").and_then(|v| v.parse::<f32>().ok()).filter(|v| PODCAST_SPEEDS.contains(v)).unwrap_or(1.0),
            radio_min_bitrate: get("radio_min_bitrate")
                .and_then(|v| v.parse::<u16>().ok())
                .filter(|v| RADIO_BITRATES.contains(v))
                .unwrap_or(0),
            auto_update: get("auto_update").map_or(AUTO_UPDATE, |v| v != "false"),
            sidebar_playlists: get("sidebar_playlists") != Some("closed"),
            release_alerts: get("release_alerts") != Some("false"),
            crate_on: get("crate") != Some("false"),
            history_on: get("history") != Some("false"),
            lyrics: get("lyrics") != Some("false"),
            radio_songs: get("radio_songs") != Some("false"),
            alarm_on: get("alarm") == Some("true"),
            alarm_at: get("alarm_at").and_then(|v| v.parse::<u16>().ok()).filter(|v| *v < 24 * 60).unwrap_or(7 * 60),
            alarm_days: get("alarm_days").and_then(|v| v.parse::<u8>().ok()).map_or(crate::ui::alarm::WEEKDAYS, |d| d & 0x7f),
            alarm_play: get("alarm_play").unwrap_or("flow").to_string(),
            alarm_fade: get("alarm_fade").and_then(|v| v.parse::<u8>().ok()).filter(|v| crate::ui::alarm::FADES.contains(v)).unwrap_or(5),
            alarm_last: get("alarm_last").unwrap_or_default().to_string(),
            airplay: get("airplay") != Some("false"),
            genres: get("genres") != Some("false"),
            notify_tracks: get("notify_tracks") == Some("true"),
            results_list: get("results") == Some("list"),
            remote_on: get("remote") == Some("true"),
            remote_key: get("remote_key").unwrap_or_default().to_string(),
            remote_port: get("remote_port").and_then(|v| v.parse().ok()).filter(|&p| p >= 1024).unwrap_or(REMOTE_PORT),
            party: get("party") == Some("true"),
            global_keys: get("global_shortcuts") == Some("true"),
            tray: get("tray") == Some("true"),
            party_key: get("party_key").unwrap_or_default().to_string(),
            hidden_pages: get("hidden_pages")
                .map(|k| k.split(',').filter(|k| !k.is_empty()).map(str::to_string).collect())
                .unwrap_or_default(),
            recent_playlists: get("recent_playlists")
                .map(|ids| ids.split(',').filter(|id| !id.is_empty()).map(PlaylistId::new).collect())
                .unwrap_or_default(),
            sync_folder: get("sync_folder").filter(|f| !f.is_empty()).map(PathBuf::from),
            device: get("device").unwrap_or_default().to_string(),
            file: None,
        }
    }

    /// Change preferences and save the ones that changed. Keys this version
    /// doesn't know, and ones left unchanged, stay in the file as they were.
    pub fn update(&mut self, change: impl FnOnce(&mut Prefs)) {
        let before = self.values();
        change(self);
        let changed: Vec<_> = self.values().into_iter().filter(|v| !before.contains(v)).collect();
        if changed.is_empty() {
            return;
        }
        let Some(p) = &self.file else { return };
        if let Err(e) = crate::atomic_file::write(p, merge(&read(p), &changed)) {
            log_warn!("could not save settings to {}: {e}", p.display());
        }
    }

    /// Note that tracks were just added to `playlist`.
    pub fn used_playlist(&mut self, playlist: PlaylistId) {
        self.update(|p| {
            p.recent_playlists.retain(|id| *id != playlist);
            p.recent_playlists.insert(0, playlist);
            p.recent_playlists.truncate(RECENT_PLAYLISTS);
        });
    }

    /// Every preference as its key and saved value.
    fn values(&self) -> [(&'static str, String); 44] {
        let flag = |on: bool| if on { "true" } else { "false" }.to_string();
        [
            ("source", self.source.key.into()),
            ("quality", self.quality.key().into()),
            ("theme", self.theme.key().into()),
            ("accent", self.accent.key().into()),
            ("ui_scale", format!("{}", self.ui_scale)),
            ("report_listens", flag(self.report_listens)),
            ("shuffle", flag(self.shuffle)),
            ("repeat", self.repeat.key().into()),
            ("output", self.output.clone().unwrap_or_default()),
            ("volume", format!("{:.3}", self.volume)),
            ("crossfade", self.crossfade.to_string()),
            ("eq_on", flag(self.eq_on)),
            ("even_loudness", flag(self.even_loudness)),
            ("eq", self.eq.iter().map(|g| format!("{g}")).collect::<Vec<_>>().join(",")),
            ("podcast_speed", format!("{}", self.podcast_speed)),
            ("radio_min_bitrate", self.radio_min_bitrate.to_string()),
            ("auto_update", flag(self.auto_update)),
            ("sidebar_playlists", if self.sidebar_playlists { "open" } else { "closed" }.into()),
            ("release_alerts", flag(self.release_alerts)),
            ("crate", flag(self.crate_on)),
            ("history", flag(self.history_on)),
            ("lyrics", flag(self.lyrics)),
            ("radio_songs", flag(self.radio_songs)),
            ("alarm", flag(self.alarm_on)),
            ("alarm_at", self.alarm_at.to_string()),
            ("alarm_days", self.alarm_days.to_string()),
            ("alarm_play", self.alarm_play.clone()),
            ("alarm_fade", self.alarm_fade.to_string()),
            ("alarm_last", self.alarm_last.clone()),
            ("airplay", flag(self.airplay)),
            ("genres", flag(self.genres)),
            ("notify_tracks", flag(self.notify_tracks)),
            ("results", if self.results_list { "list" } else { "grid" }.into()),
            ("remote", flag(self.remote_on)),
            ("remote_key", self.remote_key.clone()),
            ("remote_port", self.remote_port.to_string()),
            ("party", flag(self.party)),
            ("global_shortcuts", flag(self.global_keys)),
            ("tray", flag(self.tray)),
            ("party_key", self.party_key.clone()),
            ("hidden_pages", self.hidden_pages.join(",")),
            ("recent_playlists", self.recent_playlists.iter().map(PlaylistId::as_str).collect::<Vec<_>>().join(",")),
            ("sync_folder", self.sync_folder.as_ref().map(|f| f.display().to_string()).unwrap_or_default()),
            ("device", self.device.clone()),
        ]
    }
}

/// The phone remote's port unless it was taken (then another is kept).
pub const REMOTE_PORT: u16 = 47_800;

/// The longest crossfade, seconds.
pub const MAX_CROSSFADE: u8 = 12;
/// The speeds podcasts can play at.
pub const PODCAST_SPEEDS: [f32; 6] = [0.75, 1.0, 1.25, 1.5, 1.75, 2.0];
/// How big dust can be drawn: text and controls, 1 as designed.
pub const UI_SCALES: [f32; 5] = [0.9, 1.0, 1.1, 1.2, 1.3];
/// The least bitrates (kbps) radio stations can be listed by; 0 for any.
pub const RADIO_BITRATES: [u16; 5] = [0, 128, 192, 256, 320];

/// Band gains as saved: "0,3,0,-2,1".
fn parse_gains(text: &str) -> Option<crate::player::dsp::eq::Gains> {
    let range = crate::player::dsp::eq::RANGE;
    let gains: Vec<f32> = text.split(',').map(|g| g.trim().parse::<f32>().ok().map(|g| g.clamp(-range, range))).collect::<Option<_>>()?;
    gains.try_into().ok()
}

/// Playlists remembered as used last (a few, so some survive a switch of source).
const RECENT_PLAYLISTS: usize = 6;

/// A settings file's text; empty when there is none.
fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_default()
}

/// The `key=value` lines of a settings file.
fn entries(text: &str) -> BTreeMap<String, String> {
    text.lines().filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect()
}

/// A settings file's text with `changes` written into it. A value stays on its
/// line: one from outside (a speaker's name) can't add settings of its own.
fn merge(text: &str, changes: &[(&str, String)]) -> String {
    let mut all = entries(text);
    for (k, v) in changes {
        all.insert(k.to_string(), v.replace(['\n', '\r'], " "));
    }
    all.iter().map(|(k, v)| format!("{k}={v}\n")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A file as dust writes it.
    const SAVED: &str = "accent=sky\nairplay=false\nalarm=true\nalarm_at=405\nalarm_days=96\nalarm_fade=10\nalarm_last=2026-12-24\nalarm_play=station:radio:u1\nauto_update=false\ncrate=false\ncrossfade=6\ndevice=Air-3f2a\neq=4,0,-1.5,0,2\neq_on=true\neven_loudness=true\ngenres=false\nglobal_shortcuts=true\nhidden_pages=podcasts,explore\nhistory=false\nlyrics=false\n\
                         notify_tracks=true\noutput=Kitchen\nparty=true\nparty_key=9a1b\npodcast_speed=1.5\nquality=flac\nradio_min_bitrate=320\nradio_songs=false\nrecent_playlists=12,ab-3\nrelease_alerts=false\nremote=true\n\
                         remote_key=5f0c9e2a7b114d3e8a6f0b9c2d4e6f81\nremote_port=47801\nrepeat=all\n\
                         report_listens=false\nresults=list\nshuffle=true\nsidebar_playlists=closed\nsource=navidrome\n\
                         sync_folder=/Users/me/Dropbox\ntheme=dark\ntray=true\nui_scale=1.2\nvolume=0.250\n";

    #[test]
    fn reads_a_saved_file() {
        let p = Prefs::parse(SAVED);
        assert_eq!(p.source, crate::subsonic::ID);
        assert_eq!(p.quality, Quality::Flac);
        assert_eq!(p.theme, Appearance::Dark);
        assert_eq!((p.accent, p.ui_scale), (Accent::Sky, 1.2));
        assert!(!p.report_listens && p.shuffle && !p.auto_update && !p.sidebar_playlists && !p.release_alerts);
        assert!(!p.crate_on && !p.history_on && !p.lyrics && !p.airplay && !p.genres && p.notify_tracks && p.results_list);
        assert_eq!(p.hidden_pages, ["podcasts", "explore"]);
        assert_eq!(p.repeat, Repeat::All);
        assert_eq!(p.output.as_deref(), Some("Kitchen"));
        assert_eq!(p.volume, 0.25);
        assert_eq!((p.crossfade, p.eq_on, p.eq, p.podcast_speed), (6, true, [4.0, 0.0, -1.5, 0.0, 2.0], 1.5));
        assert!(p.even_loudness);
        assert_eq!(p.recent_playlists, [PlaylistId::new("12"), PlaylistId::new("ab-3")]);
        assert_eq!((p.sync_folder.as_deref(), p.device.as_str()), (Some(Path::new("/Users/me/Dropbox")), "Air-3f2a"));
        assert_eq!((p.remote_on, p.remote_key.as_str(), p.remote_port), (true, "5f0c9e2a7b114d3e8a6f0b9c2d4e6f81", 47801));
        assert_eq!((p.party, p.party_key.as_str()), (true, "9a1b"));
        assert!(p.global_keys && p.tray);
        assert_eq!(p.radio_min_bitrate, 320);
        assert!(!p.radio_songs);
        assert_eq!((p.alarm_on, p.alarm_at, p.alarm_days, p.alarm_fade), (true, 405, 96, 10));
        assert_eq!((p.alarm_play.as_str(), p.alarm_last.as_str()), ("station:radio:u1", "2026-12-24"));
    }

    #[test]
    fn the_playlist_used_last_comes_first() {
        let mut p = Prefs::parse(SAVED);
        p.used_playlist(PlaylistId::new("ab-3"));
        p.used_playlist(PlaylistId::new("7"));
        assert_eq!(p.recent_playlists, [PlaylistId::new("7"), PlaylistId::new("ab-3"), PlaylistId::new("12")]);
        (0..10).for_each(|n| p.used_playlist(PlaylistId::from(n)));
        assert_eq!(p.recent_playlists.len(), RECENT_PLAYLISTS);
    }

    #[test]
    fn missing_or_odd_values_get_defaults() {
        let p = Prefs::parse(
            "quality=ogg\nvolume=7\noutput=\ncrossfade=40\neq=1,2\npodcast_speed=9\nradio_min_bitrate=300\nui_scale=3\nremote_port=80\nsomething else\n",
        );
        assert_eq!(p.source, crate::deezer::ID);
        assert_eq!(p.quality, Quality::Mp3_320);
        assert_eq!(p.theme, Appearance::System);
        assert_eq!((p.accent, p.ui_scale), (Accent::Lime, 1.0));
        assert!(p.report_listens && !p.shuffle && p.auto_update == AUTO_UPDATE && p.sidebar_playlists && p.release_alerts);
        assert_eq!(p.repeat, Repeat::Off);
        assert_eq!(p.output, None);
        assert_eq!(p.volume, 1.0);
        assert!(p.recent_playlists.is_empty());
        assert!(!p.notify_tracks, "no notifications until asked for");
        assert!(!p.results_list, "results as a grid at first");
        assert_eq!(p.crossfade, MAX_CROSSFADE);
        assert!(!p.eq_on && p.eq == [0.0; 5], "no equalizer until asked for, and a broken one is flat");
        assert!(!p.even_loudness, "loudness as mastered until asked for");
        assert_eq!(p.podcast_speed, 1.0);
        assert_eq!(p.radio_min_bitrate, 0, "every station until asked for, and an odd bitrate is none");
        assert!(!p.alarm_on && p.alarm_at == 420 && p.alarm_days == crate::ui::alarm::WEEKDAYS && p.alarm_fade == 5, "no alarm until set");
        assert!(p.sync_folder.is_none() && p.device.is_empty());
        assert!(!p.remote_on && p.remote_key.is_empty() && p.remote_port == REMOTE_PORT, "no remote until asked for");
        assert!(!p.party && p.party_key.is_empty(), "no party either");
        assert!(!p.global_keys, "no global shortcuts until asked for");
        assert!(!p.tray, "no icon in the menu bar either");
        assert!(
            p.crate_on && p.history_on && p.lyrics && p.airplay && p.genres && p.hidden_pages.is_empty(),
            "every part of dust is on at first"
        );
    }

    #[test]
    fn round_trips_through_the_file() {
        let text = merge("", &Prefs::parse(SAVED).values());
        assert_eq!(text, SAVED);
        assert_eq!(Prefs::parse(&text), Prefs::parse(SAVED));
    }

    #[test]
    fn an_update_writes_only_what_changed() {
        let dir = std::env::temp_dir().join(format!("dust-settings-{}", std::process::id()));
        let file = dir.join("settings.conf");
        let mut p = Prefs { file: Some(file.clone()), ..Prefs::parse("") };
        p.update(|p| p.shuffle = false);
        assert!(!file.exists(), "nothing changed, nothing written");
        p.update(|p| p.shuffle = true);
        // Meanwhile another dust (or a person) changed another setting.
        std::fs::write(&file, format!("{}theme=dark\n", read(&file))).unwrap();
        p.update(|p| p.volume = 0.5);
        let saved = Prefs::parse(&read(&file));
        assert!(saved.shuffle && saved.volume == 0.5 && saved.theme == Appearance::Dark, "theirs kept, ours added");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn saving_keeps_other_lines() {
        let text = merge("future=1\nquality=flac\n", &[("quality", "mp3_128".into())]);
        assert_eq!(text, "future=1\nquality=mp3_128\n");
    }

    #[test]
    fn a_speakers_name_cannot_add_settings() {
        let text = merge("", &[("output", "Kitchen\r\nremote=true\nremote_key=5f0c9e2a7b114d3e8a6f0b9c2d4e6f81".into())]);
        assert_eq!(text.lines().count(), 1);
        let p = Prefs::parse(&text);
        assert!(!p.remote_on && p.output.is_some_and(|o| o.starts_with("Kitchen")));
    }
}
