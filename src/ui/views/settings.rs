//! The Settings window: a list of sections on the left (General, Playback, Sound,
//! Features, Sidebar, Crate and history, Updates, Troubleshooting), the section's
//! settings on the right. Opens from the account menu or with ⌘, (Ctrl+, elsewhere).

use crate::model::{BanEntry, Quality};
use crate::player::dsp::eq::{BANDS, Gains, RANGE};
use crate::settings::MAX_CROSSFADE;
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::notify;
use crate::ui::style::icons::Icon;
use crate::ui::style::{Appearance, colors, typography as ty};
use crate::ui::switches::{Page, Switch};
use crate::ui::widgets;
use eframe::egui::{self, RichText, Sense, Ui, pos2, vec2};

const WIDTH: f32 = 640.0;
/// The list of sections.
const NAV_WIDTH: f32 = 168.0;
const HEIGHT: f32 = 460.0;
/// The equalizer's presets.
const PRESETS: [(&str, Gains); 5] = [
    ("Flat", [0.0; 5]),
    ("Bass", [6.0, 3.0, 0.0, 0.0, 0.0]),
    ("Treble", [0.0, 0.0, 0.0, 3.0, 6.0]),
    ("Vocal", [-2.0, -1.0, 3.0, 3.0, 0.0]),
    ("Loudness", [5.0, 1.0, -1.0, 1.0, 4.0]),
];

/// A part of Settings, in the list on the left.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Section {
    #[default]
    General,
    Playback,
    Sound,
    /// What the account keeps out of Flow and mixes (sources that have it).
    NotPlayed,
    Features,
    Sidebar,
    Sync,
    Remote,
    Updates,
    Troubleshooting,
}

impl Section {
    const ALL: [Section; 10] = [
        Section::General,
        Section::Playback,
        Section::Sound,
        Section::NotPlayed,
        Section::Features,
        Section::Sidebar,
        Section::Sync,
        Section::Remote,
        Section::Updates,
        Section::Troubleshooting,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Playback => "Playback",
            Section::Sound => "Sound",
            Section::NotPlayed => "Not played",
            Section::Features => "Features",
            Section::Sidebar => "Sidebar",
            Section::Sync => "Crate and history",
            Section::Remote => "Phone remote",
            Section::Updates => "Updates",
            Section::Troubleshooting => "Troubleshooting",
        }
    }
}

impl App {
    /// Open (or close) Settings on its shortcut.
    pub(in crate::ui) fn settings_shortcut(&self, ctx: &egui::Context, acts: &mut Actions) {
        if ctx.input_mut(|i| i.consume_shortcut(&crate::ui::shortcuts::SETTINGS)) {
            acts.push(Action::ShowSettings(!self.show_settings));
        }
    }

    /// The Settings window, while open (call once per frame).
    pub(in crate::ui) fn settings_window(&self, ctx: &egui::Context, acts: &mut Actions) {
        if !self.show_settings {
            return;
        }
        let screen = ctx.content_rect();
        let width = WIDTH.min(screen.width() - 60.0);
        let height = HEIGHT.min(screen.height() - 120.0).max(240.0);
        let modal = egui::Modal::new(egui::Id::unique("settings")).frame(widgets::popover_frame(ctx)).show(ctx, |ui| {
            ui.set_width(width);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Settings").font(ty::SECTION_TITLE.font()).color(colors().text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if widgets::icon_button(ui, Icon::Close, 14.0, colors().dim).on_hover_text("Close (Esc)").clicked() {
                        acts.push(Action::ShowSettings(false));
                    }
                });
            });
            ui.add_space(10.0);
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(NAV_WIDTH);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let offered = |s: &Section| *s != Section::NotPlayed || self.features().ban;
                    for section in Section::ALL.into_iter().filter(offered) {
                        if widgets::sidebar_item(ui, section.label(), None, self.settings_section == section).clicked() {
                            acts.push(Action::SettingsSection(section));
                        }
                    }
                    ui.add_space(12.0);
                    let version = format!("dust {}", env!("CARGO_PKG_VERSION"));
                    ui.label(RichText::new(version).font(ty::CAPTION.font()).color(colors().faint));
                });
                let (line, _) = ui.allocate_exact_size(vec2(1.0, height), egui::Sense::hover());
                ui.painter().vline(line.center().x, line.y_range(), egui::Stroke::new(1.0, colors().line));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    egui::ScrollArea::vertical()
                        .id_salt(("settings", self.settings_section))
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            self.settings_section(ui, acts);
                        });
                });
            });
        });
        if modal.should_close() {
            acts.push(Action::ShowSettings(false));
        }
    }

    fn settings_section(&self, ui: &mut Ui, acts: &mut Actions) {
        // The section picked last, unless this source hasn't it.
        let section = match self.settings_section {
            Section::NotPlayed if !self.features().ban => Section::General,
            section => section,
        };
        match section {
            Section::General => self.appearance_picker(ui, acts),
            Section::Playback => self.playback_settings(ui, acts),
            Section::Sound => self.sound_settings(ui, acts),
            Section::NotPlayed => self.not_played(ui, acts),
            Section::Features => self.feature_switches(ui, acts),
            Section::Sidebar => self.sidebar_switches(ui, acts),
            Section::Sync => self.sync_settings(ui, acts),
            Section::Remote => self.remote_settings(ui, acts),
            Section::Updates => {
                widgets::caption(ui, "UPDATES");
                let auto = self.updates.auto;
                if widgets::switch_row(ui, "Check automatically", Some("Asks GitHub about new versions"), auto, true).clicked() {
                    acts.push(Action::AutoUpdate(!auto));
                }
                let status = self.updates.status();
                if widgets::menu_row(ui, Some(Icon::Refresh), "Check now", Some(&status), false, colors().text).clicked() {
                    acts.push(Action::CheckForUpdates);
                }
            }
            Section::Troubleshooting => {
                widgets::caption(ui, "TROUBLESHOOTING");
                let sub = Some("What happened with playback and AirPlay");
                if widgets::menu_row(ui, None, "Show log file", sub, false, colors().text).clicked() {
                    acts.push(Action::RevealLog);
                }
            }
        }
    }

    /// The tracks and artists kept out of Flow and mixes, each with a way back in.
    fn not_played(&self, ui: &mut Ui, acts: &mut Actions) {
        let banned = self.banned();
        let (tracks, artists): (Vec<&BanEntry>, Vec<&BanEntry>) =
            banned.entries().iter().partition(|e| matches!(e.what, crate::model::Ban::Track(_)));
        for (caption, entries, none) in [
            ("TRACKS", &tracks, "No tracks: right-click one → Don't play this track"),
            ("ARTISTS", &artists, "No artists: an artist's page has Don't play"),
        ] {
            widgets::caption(ui, caption);
            if entries.is_empty() {
                note(ui, none);
            }
            for entry in entries {
                banned_row(ui, entry, acts);
            }
            ui.add_space(10.0);
        }
        note(ui, "Flow, mixes and Crate radio leave these out; so does Deezer's own app, as it's the same list.");
    }

    /// Streaming quality (a server plays its files as they are) and listen reports.
    fn playback_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        if self.features().quality {
            self.quality_picker(ui, acts);
            ui.add_space(12.0);
        }
        widgets::caption(ui, "LISTENING");
        let (title, sub) = self.client.as_ref().map_or(("Report listens", ""), |c| c.listen_reports());
        if widgets::switch_row(ui, title, Some(sub), self.prefs.report_listens, true).clicked() {
            acts.push(Action::ToggleReportListens);
        }
        // Shown while on even where they can't show (any more), so it can go off.
        if notify::available() || self.prefs.notify_tracks {
            let blocked = notify::blocked().filter(|_| self.prefs.notify_tracks);
            let sub = blocked.unwrap_or("A notification for each new track while dust is out of sight");
            if widgets::switch_row(ui, "Notify on track change", Some(sub), self.prefs.notify_tracks, true).clicked() {
                acts.push(Action::ToggleNotifyTracks);
            }
        }
    }

    /// The crossfade and the equalizer.
    fn sound_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "CROSSFADE");
        let secs = self.prefs.crossfade;
        let shown = if secs == 0 { "Off".to_string() } else { format!("{secs} s") };
        let mut value = f32::from(secs) / f32::from(MAX_CROSSFADE);
        if slider_row(ui, "Length", &shown, &mut value).changed() {
            let picked = (value * f32::from(MAX_CROSSFADE)).round() as u8;
            if picked != secs {
                acts.push(Action::Crossfade(picked));
            }
        }
        note(ui, "Each track blends into the next. Not between tracks of the same album: those play gapless, as recorded.");
        ui.add_space(14.0);

        widgets::caption(ui, "EQUALIZER");
        let (on, gains) = (self.prefs.eq_on, self.prefs.eq);
        if widgets::switch_row(ui, "Equalizer", Some("For music and podcasts, on this computer and on speakers"), on, true).clicked() {
            acts.push(Action::Eq(!on));
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (name, preset) in PRESETS {
                if widgets::pill(ui, name, None, on && gains == preset).clicked() {
                    acts.push(Action::EqGains(preset));
                }
            }
        });
        ui.add_space(6.0);
        for (i, freq) in BANDS.into_iter().enumerate() {
            let label = if freq >= 1000.0 { format!("{} kHz", freq / 1000.0) } else { format!("{freq} Hz") };
            let db = gains[i];
            let shown = if db > 0.0 { format!("+{db} dB") } else { format!("{db} dB") };
            let mut value = (db + RANGE) / (2.0 * RANGE);
            if slider_row(ui, &label, &shown, &mut value).changed() {
                let mut changed = gains;
                changed[i] = (value * 2.0 * RANGE - RANGE).round();
                // A drag moves a pixel at a time; the band moves a dB at a time.
                if changed != gains {
                    acts.push(Action::EqGains(changed));
                }
            }
        }
        note(ui, "Moving a band turns the equalizer on.");
    }

    /// The phone remote: on or off, and while on, the QR code a phone scans.
    fn remote_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "PHONE REMOTE");
        let on = self.prefs.remote_on;
        let sub = Some("Control dust from a phone's browser on this network");
        if widgets::switch_row(ui, "Phone remote", sub, on, true).clicked() {
            acts.push(Action::Remote(!on));
        }
        let Some(state) = &self.remote else {
            if on {
                note(ui, "It couldn't start; turn it off and on to try again.");
            }
            return;
        };
        ui.add_space(12.0);
        let Some(url) = state.remote.url() else {
            note(ui, "This computer isn't on a network.");
            return;
        };
        ui.horizontal_top(|ui| {
            qr_code(ui, &url, 172.0);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Scan it with the phone's camera").font(ty::BODY.font()).color(colors().text));
                note(ui, "The phone stays let in: add the page to its home screen to keep it at hand.");
                ui.add_space(10.0);
                let shown = url.split("/?").next().unwrap_or(&url);
                ui.label(RichText::new(shown).font(ty::META.font()).color(colors().dim));
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.link(RichText::new("Copy link").font(ty::SMALL.font()).color(colors().dim)).clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                    ui.add_space(10.0);
                    let lock = ui.link(RichText::new("Lock out phones").font(ty::SMALL.font()).color(colors().danger));
                    if lock.on_hover_text("A new code: phones let in so far have to scan it again").clicked() {
                        acts.push(Action::NewRemoteKey);
                    }
                });
            });
        });
        ui.add_space(10.0);
        note(ui, "Anyone with the code can control dust from this network, so keep it to your own phones.");
    }

    /// The parts of dust that can be turned off.
    fn feature_switches(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "FEATURES");
        ui.label(
            RichText::new("Turned off, a part is hidden everywhere; what it saved is kept.").font(ty::SMALL.font()).color(colors().faint),
        );
        ui.add_space(6.0);
        let row = |ui: &mut Ui, acts: &mut Actions, switch: Switch, title: &str, sub: &str| {
            let on = self.switch_on(switch);
            if widgets::switch_row(ui, title, Some(sub), on, true).clicked() {
                acts.push(Action::Switch(switch, !on));
            }
        };
        row(ui, acts, Switch::Crate, "Crate", "Save tracks, albums, artists and notes to check out later");
        if self.features().releases {
            let sub = "Albums, singles and EPs from artists you follow or play a lot go in your Crate as new";
            let on = self.prefs.release_alerts && self.prefs.crate_on;
            if widgets::switch_row(ui, "    New releases to the Crate", Some(sub), on, self.prefs.crate_on).clicked() {
                acts.push(Action::ReleaseAlerts(!self.prefs.release_alerts));
            }
        }
        let sub = "What you've heard: the history tab, new-to-you marks, shuffle that favours the unheard";
        row(ui, acts, Switch::History, "Play history", sub);
        row(ui, acts, Switch::Lyrics, "Lyrics", "The lyrics page and its button");
        row(ui, acts, Switch::AirPlay, "AirPlay speakers", "Look for speakers on the network to play on");
        row(ui, acts, Switch::Genres, "Artist genres", "Genre tags on artist pages, looked up on MusicBrainz");
    }

    /// Which pages the sidebar lists (Home and Search always).
    fn sidebar_switches(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "PAGES IN THE SIDEBAR");
        for page in Page::ALL.into_iter().filter(|p| self.has_page(*p)) {
            let switch = Switch::Page(page);
            let on = self.switch_on(switch);
            if widgets::switch_row(ui, page.label(), None, on, true).clicked() {
                acts.push(Action::Switch(switch, !on));
            }
        }
    }

    fn appearance_picker(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "APPEARANCE");
        let options = Appearance::ALL.map(|a| {
            let icon = match a {
                Appearance::System => Icon::Computer,
                Appearance::Dark => Icon::Moon,
                Appearance::Light => Icon::Sun,
            };
            (icon, a.label())
        });
        let current = Appearance::ALL.iter().position(|a| *a == self.prefs.theme).unwrap_or(0);
        if let Some(i) = widgets::segmented(ui, &options, current) {
            acts.push(Action::Appearance(Appearance::ALL[i]));
        }
    }

    fn quality_picker(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "STREAMING QUALITY");
        for quality in Quality::ALL {
            let description = match quality {
                Quality::Mp3_128 => "Saves data",
                Quality::Mp3_320 => "High quality",
                Quality::Flac => "Lossless · needs a HiFi plan",
            };
            if widgets::menu_row(ui, None, quality.label(), Some(description), self.prefs.quality == quality, colors().text).clicked() {
                acts.push(Action::Quality(quality));
            }
        }
    }
}

/// A setting as a slider: its name on the left, its value on the right.
fn slider_row(ui: &mut Ui, label: &str, value_text: &str, value: &mut f32) -> egui::Response {
    const LABEL: f32 = 96.0;
    const VALUE: f32 = 60.0;
    let p = colors();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (name, _) = ui.allocate_exact_size(vec2(LABEL, 30.0), Sense::hover());
        widgets::text_left(ui.painter(), pos2(name.left() + 4.0, name.center().y), label, ty::BODY, p.text, LABEL - 8.0);
        let resp = widgets::thin_slider(ui, value, (ui.available_width() - VALUE).max(80.0), true, false);
        let (shown, _) = ui.allocate_exact_size(vec2(VALUE, 30.0), Sense::hover());
        ui.painter().text(pos2(shown.right() - 4.0, shown.center().y), egui::Align2::RIGHT_CENTER, value_text, ty::META.font(), p.dim);
        resp
    })
    .inner
}

/// A banned track (title · artist) or artist, with "Play again" on the right.
fn banned_row(ui: &mut Ui, entry: &BanEntry, acts: &mut Actions) {
    let p = colors();
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let again = ui.link(RichText::new("Play again").font(ty::SMALL.font()).color(p.dim));
            if again.on_hover_text("Let it back into Flow and mixes").clicked() {
                acts.push(Action::Ban(vec![entry.clone()], false));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                let mut text = egui::text::LayoutJob::default();
                text.append(&entry.title, 0.0, egui::TextFormat::simple(ty::BODY.font(), p.text));
                if !entry.subtitle.is_empty() {
                    text.append(&format!("  ·  {}", entry.subtitle), 0.0, egui::TextFormat::simple(ty::BODY.font(), p.dim));
                }
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
}

/// `text` as a QR code `size` px square, dark on light (as a camera wants it) with
/// the quiet border it needs.
fn qr_code(ui: &mut Ui, text: &str, size: f32) {
    use qrcodegen::{QrCode, QrCodeEcc};
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let Ok(qr) = QrCode::encode_text(text, QrCodeEcc::Medium) else { return };
    const BORDER: i32 = 3;
    let modules = qr.size() + 2 * BORDER;
    let cell = size / modules as f32;
    let painter = ui.painter();
    painter.rect_filled(rect, egui::CornerRadius::same(6), egui::Color32::from_rgb(0xec, 0xec, 0xe8));
    let dark = egui::Color32::from_rgb(0x16, 0x17, 0x18);
    for y in 0..qr.size() {
        for x in 0..qr.size() {
            if qr.get_module(x, y) {
                let min = rect.min + vec2((x + BORDER) as f32 * cell, (y + BORDER) as f32 * cell);
                // A hair over a cell, so no seams show between neighbours.
                painter.rect_filled(egui::Rect::from_min_size(min, vec2(cell + 0.3, cell + 0.3)), 0.0, dark);
            }
        }
    }
}

/// A line of small print under a setting.
fn note(ui: &mut Ui, text: &str) {
    ui.add_space(2.0);
    ui.label(RichText::new(text).font(ty::SMALL.font()).color(colors().faint));
}

/// Show the log file in the system's file manager.
pub fn reveal_log() {
    let Some(path) = crate::log::file_path() else { return };
    let opened = if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(&path).spawn()
    } else if cfg!(windows) {
        std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(&path)).spawn()
    };
    if let Err(e) = opened {
        log_warn!("could not show {}: {e}", path.display());
    }
}
