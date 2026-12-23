//! Settings → General → Alarm: on or off, the time, the days, what plays and how
//! slowly the volume comes up.

use crate::ui::action::{Action, Actions};
use crate::ui::alarm::{DAYS, FADES, Wake, next_label};
use crate::ui::app::App;
use crate::ui::style::icons::Icon;
use crate::ui::style::{colors, typography as ty};
use crate::ui::widgets;
use eframe::egui::{self, RichText, Ui};

const PLAY_MENU_WIDTH: f32 = 280.0;
const PLAY_MENU_HEIGHT: f32 = 300.0;

/// A change to the alarm.
#[derive(Clone, Debug, PartialEq)]
pub enum AlarmChange {
    On(bool),
    /// Minutes after midnight.
    At(u16),
    /// Bits, Monday first.
    Days(u8),
    Play(Wake),
    /// Minutes the volume takes to come up.
    Fade(u8),
}

impl App {
    pub(in crate::ui) fn alarm_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        let prefs = &self.prefs;
        widgets::caption(ui, "ALARM");
        let now = jiff::Zoned::now().datetime();
        let sub = if prefs.alarm_on {
            format!("{} · while dust is open and the computer awake", next_label(now, prefs.alarm_at, prefs.alarm_days))
        } else {
            "Wake up to Flow, a radio station or a playlist, the volume coming up slowly".to_string()
        };
        if widgets::switch_row(ui, "Alarm", Some(&sub), prefs.alarm_on, true).clicked() {
            acts.push(Action::Alarm(AlarmChange::On(!prefs.alarm_on)));
        }
        if !prefs.alarm_on {
            return;
        }
        ui.add_space(8.0);
        self.alarm_time(ui, acts);
        ui.add_space(8.0);
        alarm_days(ui, prefs.alarm_days, acts);
        ui.add_space(8.0);
        self.alarm_play(ui, acts);
        ui.add_space(8.0);
        let labels: Vec<String> = FADES.iter().map(|m| if *m == 0 { "At once".into() } else { format!("{m} min") }).collect();
        let options: Vec<(Option<Icon>, &str)> = labels.iter().map(|l| (None, l.as_str())).collect();
        let current = FADES.iter().position(|m| *m == prefs.alarm_fade).unwrap_or(usize::MAX);
        if let Some(i) = widgets::segmented(ui, &options, current) {
            acts.push(Action::Alarm(AlarmChange::Fade(FADES[i])));
        }
    }

    /// 07:30, with − and + for the hour and for the minutes (by five).
    fn alarm_time(&self, ui: &mut Ui, acts: &mut Actions) {
        let at = self.prefs.alarm_at;
        let (hour, minute) = (at / 60, at % 60);
        let day = 24 * 60;
        let set = |acts: &mut Actions, minutes: i32| {
            acts.push(Action::Alarm(AlarmChange::At(minutes.rem_euclid(day) as u16)));
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::pill(ui, "−", None, false).on_hover_text("An hour earlier").clicked() {
                set(acts, i32::from(at) - 60);
            }
            ui.label(RichText::new(format!("{hour:02}")).font(ty::PAGE_TITLE.font()).color(colors().text));
            if widgets::pill(ui, "+", None, false).on_hover_text("An hour later").clicked() {
                set(acts, i32::from(at) + 60);
            }
            ui.add_space(10.0);
            ui.label(RichText::new(":").font(ty::PAGE_TITLE.font()).color(colors().dim));
            ui.add_space(10.0);
            if widgets::pill(ui, "−", None, false).on_hover_text("Five minutes earlier").clicked() {
                set(acts, i32::from(at) - if minute % 5 == 0 { 5 } else { i32::from(minute % 5) });
            }
            ui.label(RichText::new(format!("{minute:02}")).font(ty::PAGE_TITLE.font()).color(colors().text));
            if widgets::pill(ui, "+", None, false).on_hover_text("Five minutes later").clicked() {
                set(acts, i32::from(at) + 5 - i32::from(minute % 5));
            }
        });
    }

    /// What plays: a button with its name, opening Flow, the favourite stations
    /// and the playlists.
    fn alarm_play(&self, ui: &mut Ui, acts: &mut Actions) {
        let endless = if self.features().flow { "Flow" } else { "Radio" };
        let wake = self.alarm_wake();
        let label = match &wake {
            Wake::Flow => format!("Play {endless}"),
            Wake::Station(id) => {
                let name = self.radio.favourites.stations().iter().find(|s| s.id.as_str() == id).map(|s| s.title.clone());
                format!("Play {}", name.unwrap_or_default())
            }
            Wake::Playlist(id) => {
                let name = self.library.playlists.iter().find(|p| p.id == *id).map(|p| p.title.clone());
                format!("Play {}", name.unwrap_or_default())
            }
        };
        let resp = widgets::pill(ui, &label, Some(Icon::Chevrons), false);
        let p = colors();
        egui::Popup::menu(&resp).width(PLAY_MENU_WIDTH).frame(widgets::popover_frame(ui.ctx())).show(|ui| {
            ui.set_width(PLAY_MENU_WIDTH);
            egui::ScrollArea::vertical().max_height(PLAY_MENU_HEIGHT).show(ui, |ui| {
                let mut pick = |ui: &mut Ui, choice: Wake, title: &str, sub: Option<&str>| {
                    if widgets::menu_row(ui, None, title, sub, wake == choice, p.text).clicked() {
                        acts.push(Action::Alarm(AlarmChange::Play(choice)));
                        ui.close();
                    }
                };
                pick(ui, Wake::Flow, endless, None);
                let stations = self.radio.favourites.stations();
                if !stations.is_empty() {
                    widgets::caption(ui, "RADIO");
                    for s in stations {
                        pick(ui, Wake::Station(s.id.as_str().to_string()), &s.title, None);
                    }
                }
                if !self.library.playlists.is_empty() {
                    widgets::caption(ui, "PLAYLISTS");
                    for pl in &self.library.playlists {
                        pick(ui, Wake::Playlist(pl.id.clone()), &pl.title, None);
                    }
                }
            });
        });
    }

    pub(in crate::ui) fn alarm_change(&mut self, change: AlarmChange) {
        self.prefs.update(|p| match change {
            AlarmChange::On(on) => p.alarm_on = on,
            AlarmChange::At(at) => p.alarm_at = at,
            AlarmChange::Days(days) => p.alarm_days = days,
            AlarmChange::Play(wake) => p.alarm_play = wake.key(),
            AlarmChange::Fade(minutes) => p.alarm_fade = minutes,
        });
    }
}

/// A pill per day; the ones it goes off on are lit.
fn alarm_days(ui: &mut Ui, days: u8, acts: &mut Actions) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for (i, name) in DAYS.iter().enumerate() {
            let bit = 1 << i;
            if widgets::pill(ui, name, None, days & bit != 0).clicked() {
                acts.push(Action::Alarm(AlarmChange::Days(days ^ bit)));
            }
        }
    });
}
