//! The alarm: at a time, on the days picked, dust starts playing (Flow, a
//! favourite radio station or a playlist), turning the volume up from nothing
//! over a few minutes. Only while dust runs and the computer is awake; one that
//! slept through it goes off on waking, up to [`LATE`] after.

use super::app::App;
use super::radio::RadioAction;
use super::state::{CollSource, PlayMode};
use crate::model::PlaylistId;
use crate::player::{Cmd, State, Status};
use eframe::egui;
use jiff::civil::{DateTime, Time};
use std::time::{Duration, Instant};

/// How long after its time an alarm still goes off (the computer was asleep).
const LATE: Duration = Duration::from_secs(15 * 60);
/// Minutes the volume can take to come up; 0 plays at once at full volume.
pub const FADES: [u8; 5] = [0, 1, 5, 10, 15];
/// The days, Monday first, as the settings show them.
pub const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
/// Monday to Friday.
pub const WEEKDAYS: u8 = 0b001_1111;
/// How often the volume steps up while it comes up.
const FADE_STEP: Duration = Duration::from_millis(250);
/// The longest wait between looks at the clock (it may be changed, or the
/// computer may sleep and wake).
const LOOK: Duration = Duration::from_secs(30);

/// What the alarm plays.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wake {
    Flow,
    /// A favourite radio station, by its track id.
    Station(String),
    Playlist(PlaylistId),
}

impl Wake {
    /// As kept in the settings: `flow`, `station:<id>`, `playlist:<id>`.
    pub fn key(&self) -> String {
        match self {
            Wake::Flow => "flow".into(),
            Wake::Station(id) => format!("station:{id}"),
            Wake::Playlist(id) => format!("playlist:{}", id.as_str()),
        }
    }

    pub fn from_key(key: &str) -> Wake {
        if let Some(id) = key.strip_prefix("station:").filter(|id| !id.is_empty()) {
            Wake::Station(id.into())
        } else if let Some(id) = key.strip_prefix("playlist:").filter(|id| !id.is_empty()) {
            Wake::Playlist(PlaylistId::new(id))
        } else {
            Wake::Flow
        }
    }
}

/// The volume coming up from nothing.
struct Fade {
    began: Instant,
    over: Duration,
    target: f32,
    /// What it was last set to, to tell the listener's own turn of it.
    set: f32,
}

#[derive(Default)]
pub struct AlarmState {
    fade: Option<Fade>,
}

impl AlarmState {
    /// The volume is being turned up (not to be saved as the listener's).
    pub fn fading(&self) -> bool {
        self.fade.is_some()
    }
}

/// The alarm's time, `at` minutes after midnight.
pub fn time_of(at: u16) -> Time {
    Time::new((at / 60).min(23) as i8, (at % 60) as i8, 0, 0).unwrap_or_default()
}

fn on_day(days: u8, when: DateTime) -> bool {
    days & (1 << when.weekday().to_monday_zero_offset()) != 0
}

/// Whether the alarm goes off at `now`: a day it's on, its time passed by less
/// than [`LATE`], and not gone off that day yet (`last`, the day it last did).
pub fn due(now: DateTime, at: u16, days: u8, last: &str) -> bool {
    let today = now.date();
    let ring = today.to_datetime(time_of(at));
    let since = now.duration_since(ring);
    on_day(days, now) && !since.is_negative() && since.unsigned_abs() < LATE && last != today.to_string()
}

/// When the alarm next goes off after `now` (within a week); None with no days.
pub fn next(now: DateTime, at: u16, days: u8) -> Option<DateTime> {
    (0..=7)
        .filter_map(|d| now.date().checked_add(jiff::Span::new().days(d)).ok())
        .map(|date| date.to_datetime(time_of(at)))
        .find(|ring| *ring > now && on_day(days, *ring))
}

/// "Tomorrow at 07:30", "Fri at 07:30": when it next goes off, as the settings say it.
pub fn next_label(now: DateTime, at: u16, days: u8) -> String {
    let Some(ring) = next(now, at, days) else { return "Pick a day".into() };
    let time = format!("{:02}:{:02}", at / 60, at % 60);
    let ahead = (ring.date() - now.date()).get_days();
    match ahead {
        0 => format!("Today at {time}"),
        1 => format!("Tomorrow at {time}"),
        _ => format!("{} at {time}", DAYS[ring.weekday().to_monday_zero_offset() as usize]),
    }
}

impl App {
    /// Go off when it's time, and bring the volume up; also while the window is
    /// hidden (it asks to be woken for the next look).
    pub(super) fn alarm_tick(&mut self, ctx: &egui::Context, st: &Status) {
        if !self.prefs.alarm_on {
            self.alarm.fade = None;
            return;
        }
        let now = jiff::Zoned::now().datetime();
        if due(now, self.prefs.alarm_at, self.prefs.alarm_days, &self.prefs.alarm_last) {
            let today = now.date().to_string();
            self.prefs.update(|p| p.alarm_last = today);
            // Playing already: up anyway.
            if st.state != State::Playing {
                self.ring(ctx);
            }
        }
        self.fade_step(st);
        let wait = if self.alarm.fade.is_some() {
            FADE_STEP
        } else {
            next(now, self.prefs.alarm_at, self.prefs.alarm_days)
                .and_then(|ring| now.duration_until(ring).unsigned_abs().checked_add(Duration::from_millis(500)))
                .map_or(LOOK, |until| until.min(LOOK))
        };
        ctx.request_repaint_after(wait);
    }

    /// Start playing what the alarm plays, the volume from nothing.
    fn ring(&mut self, ctx: &egui::Context) {
        let target = self.prefs.volume.max(0.05);
        let minutes = self.prefs.alarm_fade;
        if minutes > 0 {
            self.player.send(Cmd::Volume(0.0));
            let over = Duration::from_secs(u64::from(minutes) * 60);
            self.alarm.fade = Some(Fade { began: Instant::now(), over, target, set: 0.0 });
        } else {
            self.player.send(Cmd::Volume(target));
        }
        match self.alarm_wake() {
            Wake::Station(id) => {
                let station = self.radio.favourites.stations().iter().find(|s| s.id.as_str() == id).cloned();
                if let Some(station) = station {
                    self.radio_action(ctx, RadioAction::Play(station));
                }
            }
            Wake::Playlist(id) => self.update(ctx, super::action::Action::PlaySource(CollSource::Playlist(id), PlayMode::Now)),
            Wake::Flow => self.player.send(Cmd::PlayFlow(None)),
        }
        self.toasts.info(ctx, "Good morning");
    }

    /// What the alarm plays: as set, or Flow when that's gone (a station no
    /// longer kept, a playlist of another source).
    pub(super) fn alarm_wake(&self) -> Wake {
        match Wake::from_key(&self.prefs.alarm_play) {
            Wake::Station(id) if self.radio.favourites.stations().iter().any(|s| s.id.as_str() == id) => Wake::Station(id),
            Wake::Playlist(id) if self.library.playlists.iter().any(|p| p.id == id) => Wake::Playlist(id),
            _ => Wake::Flow,
        }
    }

    /// The volume a step up, until it's where it was; the listener turning it
    /// themselves stops it there.
    fn fade_step(&mut self, st: &Status) {
        let Some(fade) = &mut self.alarm.fade else { return };
        if (st.volume - fade.set).abs() > 0.03 && fade.set > 0.0 {
            self.alarm.fade = None;
            return;
        }
        let share = (fade.began.elapsed().as_secs_f32() / fade.over.as_secs_f32()).min(1.0);
        let volume = fade.target * share;
        if (volume - fade.set).abs() >= 0.005 || share >= 1.0 {
            fade.set = volume;
            self.player.send(Cmd::Volume(volume));
        }
        if share >= 1.0 {
            self.alarm.fade = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::testing::{TestApp, deezer};
    use jiff::civil::date;

    #[test]
    fn it_plays_what_it_was_set_to_from_silence() {
        let station = crate::radio::station_track("Jazz FM", "", crate::model::Station { uuid: "u1".into(), ..Default::default() });
        let mut t = TestApp::new("alarm=true\nalarm_fade=5\nalarm_play=station:radio:u1\nvolume=0.6");
        t.app.source_ready(deezer());
        t.sent();
        t.app.ring(&t.ctx.clone());
        let sent = t.sent();
        assert!(matches!(sent.first(), Some(Cmd::Volume(v)) if *v == 0.0), "from nothing");
        assert!(sent.iter().any(|c| matches!(c, Cmd::PlayFlow(None))), "a station no longer kept: Flow");
        assert!(t.app.alarm.fading());
        t.app.radio.favourites.set(&station, true).unwrap();
        t.app.ring(&t.ctx.clone());
        assert!(t.sent().iter().any(|c| matches!(c, Cmd::Play(q, 0) if q[0].id == station.id)));
    }

    /// Thursday 24 December 2026, at `h`:`m`.
    fn thursday(h: i8, m: i8) -> DateTime {
        date(2026, 12, 24).at(h, m, 0, 0)
    }

    #[test]
    fn it_goes_off_once_on_its_days_up_to_a_while_late() {
        let at = 7 * 60 + 30;
        assert!(!due(thursday(7, 29), at, WEEKDAYS, ""), "not yet");
        assert!(due(thursday(7, 30), at, WEEKDAYS, ""));
        assert!(due(thursday(7, 44), at, WEEKDAYS, ""), "woken late");
        assert!(!due(thursday(7, 46), at, WEEKDAYS, ""), "too late");
        assert!(!due(thursday(7, 31), at, WEEKDAYS, "2026-12-24"), "once a day");
        assert!(due(thursday(7, 31), at, WEEKDAYS, "2026-12-23"));
        assert!(!due(date(2026, 12, 26).at(7, 30, 0, 0), at, WEEKDAYS, ""), "Saturday is off");
    }

    #[test]
    fn the_next_time_is_on_a_day_it_is_on() {
        let at = 7 * 60;
        assert_eq!(next(thursday(6, 0), at, WEEKDAYS), Some(thursday(7, 0)));
        assert_eq!(next(thursday(8, 0), at, WEEKDAYS), Some(date(2026, 12, 25).at(7, 0, 0, 0)), "Friday");
        assert_eq!(next(date(2026, 12, 25).at(8, 0, 0, 0), at, WEEKDAYS), Some(date(2026, 12, 28).at(7, 0, 0, 0)), "Monday");
        assert_eq!(next(thursday(8, 0), at, 1 << 3), Some(date(2026, 12, 31).at(7, 0, 0, 0)), "a week on");
        assert_eq!(next(thursday(8, 0), at, 0), None);
        assert_eq!(next_label(thursday(6, 0), at, WEEKDAYS), "Today at 07:00");
        assert_eq!(next_label(thursday(8, 0), at, WEEKDAYS), "Tomorrow at 07:00");
        assert_eq!(next_label(date(2026, 12, 25).at(8, 0, 0, 0), at, WEEKDAYS), "Mon at 07:00");
    }

    #[test]
    fn what_it_plays_is_kept_by_key() {
        for wake in [Wake::Flow, Wake::Station("radio:u1".into()), Wake::Playlist(PlaylistId::new("12"))] {
            assert_eq!(Wake::from_key(&wake.key()), wake);
        }
        assert_eq!(Wake::from_key("station:"), Wake::Flow);
        assert_eq!(Wake::from_key("odd"), Wake::Flow);
    }
}
