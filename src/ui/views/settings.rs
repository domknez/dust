//! The Settings window: a search box and the sections on the left (General,
//! Account, Sound, Features & sidebar, Devices, Crate & history, Shortcuts, About), the
//! section's settings on the right, or what the search found. Opens from the
//! account menu or with ⌘, (Ctrl+, elsewhere).

use crate::model::{Ban, BanEntry, Quality};
use crate::player::dsp::eq::{BANDS, Gains, RANGE};
use crate::player::{Output, Status};
use crate::settings::{MAX_CROSSFADE, UI_SCALES};
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::notify;
use crate::ui::shortcuts;
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{Accent, Appearance, colors, palette, radius, typography as ty};
use crate::ui::switches::{Page, Switch};
use crate::ui::widgets;
use eframe::egui::{self, Color32, CornerRadius, Rect, RichText, Sense, Stroke, Ui, Vec2, pos2, vec2};

const WIDTH: f32 = 720.0;
/// The search box and the list of sections.
const NAV_WIDTH: f32 = 184.0;
const HEIGHT: f32 = 500.0;
/// The equalizer's curve.
const CURVE_HEIGHT: f32 = 84.0;
/// An accent swatch, ring included.
const SWATCH: f32 = 30.0;
/// Where a problem is reported.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const ISSUES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");
const WEBSITE: &str = "https://knez.dev";
/// Where dust can be supported (a tip, never asked for).
const SUPPORT: &str = "https://ko-fi.com/domknez";
/// What dust is, under its name in About.
const TAGLINE: &str = "Free and open source, for Deezer, Navidrome and your own files.";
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
    /// The account played from: its quality, listen reports and what it won't play.
    Account,
    Sound,
    /// The parts that can be turned off, and the sidebar's pages.
    Features,
    /// AirPlay speakers and the phone remote.
    Devices,
    Sync,
    /// The keyboard shortcuts, and the ones that work from any app.
    Shortcuts,
    /// The version, updates and help.
    About,
}

impl Section {
    pub(in crate::ui) const ALL: [Section; 8] = [
        Section::General,
        Section::Account,
        Section::Sound,
        Section::Features,
        Section::Devices,
        Section::Sync,
        Section::Shortcuts,
        Section::About,
    ];

    fn icon(self) -> Icon {
        match self {
            Section::General => Icon::Settings,
            Section::Account => Icon::Person,
            Section::Sound => Icon::Volume,
            Section::Features => Icon::Grid,
            Section::Devices => Icon::Speaker,
            Section::Sync => Icon::Crate,
            Section::Shortcuts => Icon::Keyboard,
            Section::About => Icon::Info,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Account => "Account",
            Section::Sound => "Sound",
            Section::Features => "Features & sidebar",
            Section::Devices => "Devices",
            Section::Sync => "Crate & history",
            Section::Shortcuts => "Shortcuts",
            Section::About => "About",
        }
    }
}

/// What a setting needs of the source to be there at all.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Needs {
    Nothing,
    /// Notifications this system can show (or ones on, so they can go off).
    Notify,
    Quality,
    Bans,
    Releases,
}

/// What the search box finds: each setting's name, its section and other words
/// it goes by.
const FINDABLE: &[(Section, &str, &str, Needs)] = &[
    (Section::General, "Appearance", "theme dark light system mode", Needs::Nothing),
    (Section::General, "Size", "size scale zoom bigger smaller text font larger", Needs::Nothing),
    (Section::General, "Alarm", "alarm wake up morning clock wake-up radio fade", Needs::Nothing),
    (Section::General, "Accent", "accent colour color tint lime mint sky violet rose amber", Needs::Nothing),
    (Section::General, "Notify on track change", "notifications", Needs::Notify),
    (Section::Account, "Log out", "sign out profile switch account", Needs::Nothing),
    (Section::Account, "Streaming quality", "mp3 flac lossless hifi bitrate", Needs::Quality),
    (Section::Account, "Report listens", "share listening plays server scrobble history", Needs::Nothing),
    (Section::Account, "Scrobbling", "last.fm lastfm listenbrainz scrobble radio local files", Needs::Nothing),
    (Section::Account, "Not played", "don't play ban blocked dislike tracks artists flow", Needs::Bans),
    (Section::Sound, "Crossfade", "fade gapless blend transition", Needs::Nothing),
    (Section::Sound, "Even out loudness", "normalize normalise volume level replaygain loud quiet", Needs::Nothing),
    (Section::Sound, "Equalizer", "eq bass treble vocal loudness presets", Needs::Nothing),
    (Section::Features, "Crate", "save later notes", Needs::Nothing),
    (Section::Features, "New releases to the Crate", "alerts albums singles", Needs::Releases),
    (Section::Features, "Play history", "listening stats recap shuffle heard new to me", Needs::Nothing),
    (Section::Features, "Lyrics", "words", Needs::Nothing),
    (Section::Features, "Artist genres", "musicbrainz tags", Needs::Nothing),
    (
        Section::Features,
        "Pages in the sidebar",
        "loved playlists albums artists podcasts explore new releases discover radio stations",
        Needs::Nothing,
    ),
    (Section::Devices, "Look for AirPlay speakers", "speakers output play on this computer homepod", Needs::Nothing),
    (Section::Devices, "Phone remote", "qr code mobile control browser", Needs::Nothing),
    (
        Section::General,
        if cfg!(target_os = "macos") { "Icon in the menu bar" } else { "Icon in the system tray" },
        "tray system tray status icon menu bar mini controls",
        Needs::Nothing,
    ),
    (Section::Shortcuts, "Keyboard shortcuts", "keys hotkeys", Needs::Nothing),
    (Section::Shortcuts, "Global shortcuts", "hotkeys keyboard background media keys system wide", Needs::Nothing),
    (Section::Devices, "Party mode", "guests party queue add songs friends", Needs::Nothing),
    (Section::Sync, "Sync through a folder", "icloud dropbox syncthing google drive computers", Needs::Nothing),
    (Section::Sync, "Export the Crate", "markdown json copy save", Needs::Nothing),
    (Section::Sync, "Backups", "restore", Needs::Nothing),
    (Section::About, "Updates", "check version new", Needs::Nothing),
    (Section::About, "Support dust", "ko-fi donate tip coffee", Needs::Nothing),
    (Section::About, "Website", "knez.dev homepage", Needs::Nothing),
    (Section::About, "Source code", "github repository open source", Needs::Nothing),
    (Section::About, "What's new", "release notes changelog version", Needs::Nothing),
    (Section::About, "License", "licence mit free open source", Needs::Nothing),
    (Section::About, "Show log file", "troubleshooting debug log", Needs::Nothing),
    (Section::About, "Report a problem", "bug issue github help", Needs::Nothing),
];

/// The settings `query` finds, in section order, of those `offered`.
fn find(query: &str, offered: impl Fn(Needs) -> bool) -> Vec<(Section, &'static str)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut found: Vec<(Section, &str)> = FINDABLE
        .iter()
        .filter(|(_, _, _, needs)| offered(*needs))
        .filter(|(section, title, words, _)| [section.label(), title, words].iter().any(|text| text.to_lowercase().contains(&query)))
        .map(|(section, title, _, _)| (*section, *title))
        .collect();
    found.sort_by_key(|(section, _)| Section::ALL.iter().position(|s| s == section));
    found
}

impl App {
    /// Open (or close) Settings on its shortcut.
    pub(in crate::ui) fn settings_shortcut(&self, ctx: &egui::Context, acts: &mut Actions) {
        if ctx.input_mut(|i| i.consume_shortcut(&shortcuts::SETTINGS)) {
            acts.push(Action::ShowSettings(!self.show_settings));
        }
    }

    /// Whether this source has what a setting needs.
    fn offers(&self, needs: Needs) -> bool {
        let features = self.features();
        match needs {
            Needs::Nothing => true,
            Needs::Notify => notify::available() || self.prefs.notify_tracks,
            Needs::Quality => features.quality,
            Needs::Bans => features.ban,
            Needs::Releases => features.releases,
        }
    }

    /// The Settings window, while open (call once per frame).
    pub(in crate::ui) fn settings_window(&self, ctx: &egui::Context, st: &Status, acts: &mut Actions) {
        let query_id = egui::Id::unique("settings-query");
        if !self.show_settings {
            // However it closed, it opens again on a section, not an old search.
            ctx.data_mut(|d| d.remove::<String>(query_id));
            return;
        }
        let mut query = ctx.data(|d| d.get_temp::<String>(query_id)).unwrap_or_default();
        let mut close = false;
        // Esc while searching clears the search; another Esc closes Settings.
        let cleared = !query.is_empty() && ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if cleared {
            query.clear();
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
                        close = true;
                    }
                });
            });
            ui.add_space(10.0);
            let mut found = Vec::new();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(NAV_WIDTH);
                    widgets::text_field(ui, &mut query, "Search settings", false, None);
                    found = find(&query, |needs| self.offers(needs));
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 1.0;
                    let searching = !query.trim().is_empty();
                    for section in Section::ALL {
                        // While searching, how many settings each section has that match.
                        let hits = found.iter().filter(|(s, _)| *s == section).count();
                        let hint = (hits > 0).then(|| hits.to_string());
                        let selected = !searching && self.settings_section == section;
                        if widgets::sidebar_item(ui, section.icon(), section.label(), hint.as_deref(), selected).clicked() {
                            self.open_section(section, acts);
                            query.clear();
                        }
                    }
                });
                let (line, _) = ui.allocate_exact_size(vec2(1.0, height), egui::Sense::hover());
                ui.painter().vline(line.center().x, line.y_range(), egui::Stroke::new(1.0, colors().line));
                ui.add_space(12.0);
                ui.vertical(|ui| {
                    let searching = !query.trim().is_empty();
                    egui::ScrollArea::vertical()
                        .id_salt(("settings", self.settings_section, searching))
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            if searching {
                                self.search_results(ui, &found, &mut query, acts);
                            } else {
                                heading(ui, self.settings_section.label());
                                self.settings_section(ui, st, acts);
                            }
                        });
                });
            });
        });
        if close || (modal.should_close() && !cleared) {
            acts.push(Action::ShowSettings(false));
        }
        ctx.data_mut(|d| d.insert_temp(query_id, query));
    }

    /// Open `section`; Devices looks for speakers again, as ones that went missing
    /// (sleep, a network change) turn up within a second or two.
    fn open_section(&self, section: Section, acts: &mut Actions) {
        acts.push(Action::SettingsSection(section));
        if section == Section::Devices && self.switch_on(Switch::AirPlay) {
            acts.push(Action::FindSpeakers);
        }
    }

    /// What the search found, by section; picking one opens its section.
    fn search_results(&self, ui: &mut Ui, found: &[(Section, &str)], query: &mut String, acts: &mut Actions) {
        heading(ui, "Search");
        if found.is_empty() {
            note(ui, "Nothing matches. Try “sound”, “speaker” or “backup”.");
            return;
        }
        let mut last = None;
        for (section, title) in found {
            if last != Some(*section) {
                ui.add_space(6.0);
                widgets::caption(ui, &section.label().to_uppercase());
                last = Some(*section);
            }
            if widgets::menu_row(ui, Some(section.icon()), title, None, false, colors().text).clicked() {
                self.open_section(*section, acts);
                query.clear();
            }
        }
    }

    fn settings_section(&self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        match self.settings_section {
            Section::General => self.general_settings(ui, acts),
            Section::Account => self.account_settings(ui, acts),
            Section::Sound => self.sound_settings(ui, acts),
            Section::Features => {
                self.feature_switches(ui, acts);
                ui.add_space(14.0);
                self.sidebar_switches(ui, acts);
            }
            Section::Devices => {
                self.speaker_settings(ui, st, acts);
                ui.add_space(14.0);
                self.remote_settings(ui, acts);
            }
            Section::Sync => self.sync_settings(ui, acts),
            Section::Shortcuts => {
                self.shortcut_list(ui);
                self.global_keys_settings(ui, acts);
            }
            Section::About => self.about_settings(ui, acts),
        }
    }

    /// The appearance and notifications.
    fn general_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        self.appearance_picker(ui, acts);
        ui.add_space(14.0);
        self.accent_picker(ui, acts);
        ui.add_space(14.0);
        self.scale_picker(ui, acts);
        ui.add_space(14.0);
        // Shown while on even where they can't show (any more), so it can go off.
        if notify::available() || self.prefs.notify_tracks {
            let blocked = notify::blocked().filter(|_| self.prefs.notify_tracks);
            let sub = blocked.unwrap_or("While dust is out of sight");
            if widgets::switch_row(ui, Some(Icon::Bell), "Notify on track change", Some(sub), self.prefs.notify_tracks, true).clicked() {
                acts.push(Action::ToggleNotifyTracks);
            }
        }
        self.tray_settings(ui, acts);
        self.alarm_settings(ui, acts);
    }

    /// The menu bar (tray) icon: on or off.
    fn tray_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        let title = if cfg!(target_os = "macos") { "Icon in the menu bar" } else { "Icon in the system tray" };
        let on = self.prefs.tray;
        let sub = cfg!(target_os = "linux").then_some("On GNOME, it needs the AppIndicator extension");
        if widgets::switch_row(ui, Some(Icon::MiniPlayer), title, sub, on, true).clicked() {
            acts.push(Action::Tray(!on));
        }
        if let Some(error) = &self.tray_error {
            note(ui, &format!("It couldn't be shown: {error}."));
        }
    }

    /// dust's keyboard shortcuts, without those of parts that are off.
    fn shortcut_list(&self, ui: &mut Ui) {
        use egui::gui_zoom::kb_shortcuts::{ZOOM_IN, ZOOM_OUT, ZOOM_RESET};
        let keys = shortcuts::label;
        let mut pages = vec![(Icon::Home, "Home", keys(&shortcuts::page(egui::Key::Num1)))];
        pages.extend(
            self.pages_on().into_iter().filter_map(|page| Some((page.icon(), page.label(), keys(&shortcuts::page(page.key_code()?))))),
        );
        pages.extend([
            (Icon::Search, "Search", keys(&shortcuts::SEARCH)),
            (Icon::ChevronLeft, "Back", keys(&shortcuts::BACK)),
            (Icon::ChevronRight, "Forward", keys(&shortcuts::FORWARD)),
        ]);
        let mut playing = vec![
            (Icon::Play, "Play or pause", "Space".to_string()),
            (Icon::Plus, "Add to the last playlist used", keys(&shortcuts::ADD_TO_RECENT)),
        ];
        if self.prefs.crate_on {
            playing.push((Icon::Crate, "Save to the Crate", keys(&shortcuts::SAVE_TO_CRATE)));
        }
        playing.extend([
            (Icon::Expand, "Full-screen player", keys(&shortcuts::STAGE)),
            (Icon::MiniPlayer, "Mini player", keys(&shortcuts::MINI_PLAYER)),
        ]);
        let mut app = vec![
            (Icon::Search, "Commands", keys(&shortcuts::PALETTE)),
            (Icon::Settings, "Settings", keys(&shortcuts::SETTINGS)),
            (Icon::List, "Select every track", keys(&shortcuts::SELECT_ALL)),
            (Icon::Plus, "Bigger", keys(&ZOOM_IN)),
            (Icon::Minimize, "Smaller", keys(&ZOOM_OUT)),
            (Icon::Refresh, "Normal size", keys(&ZOOM_RESET)),
        ];
        if cfg!(target_os = "macos") {
            // The system's, from the menus.
            let menus = [
                (Icon::Maximize, "Full screen", "⌃⌘F"),
                (Icon::Minimize, "Minimize", "⌘M"),
                (Icon::Close, "Close the window", "⌘W"),
                (Icon::LogOut, "Quit dust", "⌘Q"),
            ];
            app.extend(menus.map(|(icon, what, keys)| (icon, what, keys.to_string())));
        }
        for (i, (caption, rows)) in [("PAGES", pages), ("WHAT'S PLAYING", playing), ("DUST", app)].into_iter().enumerate() {
            if i > 0 {
                ui.add_space(14.0);
            }
            widgets::caption(ui, caption);
            card(ui, |ui| {
                for (icon, what, keys) in &rows {
                    keys_row(ui, *icon, what, keys);
                }
            });
        }
    }

    /// Global shortcuts: on or off, and while on, the keys.
    fn global_keys_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        ui.add_space(14.0);
        let on = self.prefs.global_keys;
        let sub = Some("From any app, with dust in the background");
        if widgets::switch_row(ui, Some(Icon::Keyboard), "Global shortcuts", sub, on, true).clicked() {
            acts.push(Action::GlobalKeys(!on));
        }
        if let Some(error) = &self.global_keys_error {
            note(ui, &format!("They couldn't be set: {error}."));
            return;
        }
        let Some(keys) = &self.global_keys else { return };
        ui.add_space(8.0);
        card(ui, |ui| {
            for key in crate::ui::global_keys::GlobalKey::ALL {
                if keys.taken.contains(&key) {
                    keys_row(ui, key.icon(), &format!("{} (another app has these keys)", key.label()), &key.keys());
                } else {
                    keys_row(ui, key.icon(), key.label(), &key.keys());
                }
            }
        });
    }

    /// Who is logged in where, the streaming quality (a server plays its files as
    /// they are), listen reports, and what the account won't play.
    fn account_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        let p = colors();
        if let Some(client) = &self.client {
            let deezer = client.id() == crate::deezer::ID;
            let icon = match client.id() {
                crate::deezer::ID => Icon::Streaming,
                crate::local::ID => Icon::Folder,
                _ => Icon::Server,
            };
            info_row(ui, Some(icon), &self.account_name(), &client.label());
            let switchable = deezer && self.login.family.is_some();
            if switchable && widgets::menu_row(ui, Some(Icon::Streaming), "Switch profile…", None, false, p.text).clicked() {
                acts.push(Action::ShowSettings(false));
                acts.push(Action::ChooseProfile);
            }
            if widgets::menu_row(ui, Some(Icon::LogOut), &client.log_out_label(), None, false, p.danger).clicked() {
                acts.push(Action::ShowSettings(false));
                acts.push(Action::LogOut);
            }
        }
        if self.client.as_ref().is_some_and(|c| c.id() == crate::local::ID) {
            self.local_settings(ui, acts);
        }
        if self.features().quality {
            ui.add_space(14.0);
            self.quality_picker(ui, acts);
        }
        if self.features().listen_reports {
            ui.add_space(14.0);
            let (title, sub) = self.client.as_ref().map_or(("Report listens", ""), |c| c.listen_reports());
            if widgets::switch_row(ui, Some(Icon::Streaming), title, Some(sub), self.prefs.report_listens, true).clicked() {
                acts.push(Action::ToggleReportListens);
            }
        }
        if self.features().ban {
            ui.add_space(14.0);
            self.not_played(ui, acts);
        }
        ui.add_space(14.0);
        self.scrobbling_settings(ui, acts);
    }

    /// Last.fm and ListenBrainz, for what no source reports: radio and local files.
    fn scrobbling_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        use crate::ui::scrobbling::ScrobbleAction;
        widgets::caption(ui, "SCROBBLING");
        note(ui, "Radio and local files only: Deezer and music servers scrobble their own.");
        let s = &self.scrobbling;
        let health = s.health();
        let state = |user: &str, error: Option<String>| match error {
            Some(e) => format!("{user} · {e}"),
            None => format!("Scrobbling as {user}"),
        };
        match &s.lastfm {
            Some(session) => {
                if action_row(ui, Icon::Globe, "Last.fm", &state(&session.user, health.lastfm), "Disconnect") {
                    acts.push(Action::Scrobble(ScrobbleAction::DisconnectLastFm));
                }
            }
            None if !crate::scrobble::lastfm::available() => {
                info_row(ui, Some(Icon::Globe), "Last.fm", "Not available in this build of dust")
            }
            None if s.lastfm_load.is_loading() => {
                if action_row(ui, Icon::Globe, "Last.fm", "Allow dust on last.fm, in your browser…", "Cancel") {
                    acts.push(Action::Scrobble(ScrobbleAction::CancelLastFm));
                }
            }
            None => {
                if action_row(ui, Icon::Globe, "Last.fm", "Sign in from your browser", "Connect…") {
                    acts.push(Action::Scrobble(ScrobbleAction::ConnectLastFm));
                }
            }
        }
        match &s.listenbrainz {
            Some(session) => {
                if action_row(ui, Icon::Globe, "ListenBrainz", &state(&session.user, health.listenbrainz), "Disconnect") {
                    acts.push(Action::Scrobble(ScrobbleAction::DisconnectListenBrainz));
                }
            }
            None if s.listenbrainz_load.is_loading() => info_row(ui, Some(Icon::Globe), "ListenBrainz", "Checking the token…"),
            None => {
                info_row(ui, Some(Icon::Globe), "ListenBrainz", "Your token is in listenbrainz.org → Settings");
                let id = ui.make_persistent_id("listenbrainz-token");
                let mut typed = ui.data(|d| d.get_temp::<String>(id)).unwrap_or_default();
                ui.horizontal(|ui| {
                    let field = egui::TextEdit::singleline(&mut typed)
                        .hint_text("User token")
                        .password(true)
                        .font(ty::SMALL.font())
                        .desired_width(ui.available_width() - 80.0)
                        .margin(vec2(8.0, 6.0));
                    let resp = ui.add(field);
                    let entered = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let usable = !typed.trim().is_empty();
                    if ui.add_enabled(usable, egui::Button::new("Connect")).clicked() || (entered && usable) {
                        acts.push(Action::Scrobble(ScrobbleAction::ConnectListenBrainz(typed.trim().to_string())));
                        typed.clear();
                    }
                });
                ui.data_mut(|d| d.insert_temp(id, typed));
            }
        }
    }

    /// The tracks or the artists kept out of Flow and mixes, each with a way back in.
    fn not_played(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "NOT PLAYED");
        let banned = self.banned();
        let (tracks, artists): (Vec<&BanEntry>, Vec<&BanEntry>) = banned.entries().iter().partition(|e| matches!(e.what, Ban::Track(_)));
        let id = ui.make_persistent_id("not-played-artists");
        let mut show_artists = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::pill(ui, &format!("Tracks · {}", tracks.len()), None, !show_artists).clicked() {
                show_artists = false;
            }
            if widgets::pill(ui, &format!("Artists · {}", artists.len()), None, show_artists).clicked() {
                show_artists = true;
            }
        });
        ui.data_mut(|d| d.insert_temp(id, show_artists));
        ui.add_space(6.0);
        let (entries, none) = if show_artists {
            (&artists, "No artists: an artist's page has Don't play")
        } else {
            (&tracks, "No tracks: right-click one → Don't play this track")
        };
        if entries.is_empty() {
            note(ui, none);
        }
        for entry in entries {
            banned_row(ui, entry, acts);
        }
        if self.client.as_ref().is_some_and(|c| c.id() == crate::deezer::ID) {
            ui.add_space(6.0);
            note(ui, "Deezer's own app leaves these out too.");
        }
    }

    /// The crossfade, loudness and the equalizer.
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
        note(ui, "Tracks of the same album stay gapless.");
        ui.add_space(14.0);

        let even = self.prefs.even_loudness;
        if widgets::switch_row(
            ui,
            Some(Icon::Volume),
            "Even out loudness",
            Some("Quiet and loud tracks play at a similar level"),
            even,
            true,
        )
        .clicked()
        {
            acts.push(Action::EvenLoudness(!even));
        }
        let (on, gains) = (self.prefs.eq_on, self.prefs.eq);
        if widgets::switch_row(ui, Some(Icon::Sliders), "Equalizer", None, on, true).clicked() {
            acts.push(Action::Eq(!on));
        }
        ui.add_space(6.0);
        eq_curve(ui, &gains, on);
        ui.add_space(8.0);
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
    }

    /// Looking for AirPlay speakers, and while on, this computer and the speakers
    /// found to play on.
    fn speaker_settings(&self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        let p = colors();
        let on = self.switch_on(Switch::AirPlay);
        if widgets::switch_row(ui, Some(Icon::AirPlay), "Look for AirPlay speakers", None, on, true).clicked() {
            acts.push(Action::Switch(Switch::AirPlay, !on));
        }
        if !on {
            return;
        }
        let local = st.output == Output::Local.name();
        if widgets::menu_row(ui, Some(Icon::Computer), crate::ui::views::output_picker::LOCAL, None, local, p.text).clicked() && !local {
            acts.push(Action::Output(Output::Local));
        }
        let (any_found, speakers) = self.playable_speakers();
        for speaker in speakers {
            let current = st.output == speaker.name;
            if widgets::menu_row(ui, Some(Icon::Speaker), &speaker.name, Some(&speaker.kind()), current, p.text).clicked() && !current {
                acts.push(Action::Output(Output::AirPlay(speaker)));
            }
        }
        if !any_found {
            note(ui, "Looking for speakers…");
        }
    }

    /// The phone remote: on or off, and while on, the QR code a phone scans.
    fn remote_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        let on = self.prefs.remote_on;
        let sub = Some("Control dust from a phone on this network");
        if widgets::switch_row(ui, Some(Icon::Phone), "Phone remote", sub, on, true).clicked() {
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
                note(ui, "Anyone with this code can control dust: keep it to your own phones.");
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
        self.party_settings(ui, acts);
    }

    /// Party mode: guests add songs from their phones, with a code of their own.
    fn party_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        ui.add_space(18.0);
        let on = self.prefs.party;
        let sub = Some("Guests add songs from their phones");
        if widgets::switch_row(ui, Some(Icon::Person), "Party mode", sub, on, true).clicked() {
            acts.push(Action::Party(!on));
        }
        let Some(url) = self.remote.as_ref().and_then(|state| state.remote.guest_url()) else { return };
        ui.add_space(12.0);
        ui.horizontal_top(|ui| {
            qr_code(ui, &url, 172.0);
            ui.add_space(14.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Guests scan this one").font(ty::BODY.font()).color(colors().text));
                note(ui, "Up to three songs each at a time. They can't control playback.");
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui.link(RichText::new("Copy link").font(ty::SMALL.font()).color(colors().dim)).clicked() {
                        ui.ctx().copy_text(url.clone());
                    }
                    ui.add_space(10.0);
                    let lock = ui.link(RichText::new("Lock out guests").font(ty::SMALL.font()).color(colors().danger));
                    if lock.on_hover_text("A new party code: guests let in so far need the new one").clicked() {
                        acts.push(Action::NewPartyKey);
                    }
                });
            });
        });
    }

    /// The version, updates, the log and reporting a problem.
    /// Who dust is (logo, version, what it is), updates, links and help.
    fn about_settings(&self, ui: &mut Ui, acts: &mut Actions) {
        let p = colors();
        let version = env!("CARGO_PKG_VERSION");
        card(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(16.0);
                ui.add(egui::Image::from_texture((self.logo.id(), Vec2::splat(64.0))));
                ui.add_space(6.0);
                let (r, _) = ui.allocate_exact_size(vec2(140.0, 38.0), Sense::hover());
                widgets::wordmark(ui.painter(), r.center(), egui::Align2::CENTER_CENTER, ty::ABOUT_WORDMARK);
                ui.add_space(4.0);
                version_pill(ui, &format!("Version {version}"));
                ui.add_space(10.0);
                ui.label(RichText::new(TAGLINE).font(ty::SECONDARY.font()).color(p.dim));
                ui.add_space(16.0);
            });
        });
        ui.add_space(10.0);
        card(ui, |ui| {
            let status = self.updates.status();
            // With one to install, the button does that, as the sidebar's does.
            let (title, button, action) = match self.updates.install_label() {
                Some(label) => ("Update dust", label, Action::InstallUpdate),
                None => ("Check for updates", "Check now", Action::CheckForUpdates),
            };
            if action_row(ui, Icon::Refresh, title, &status, button) {
                acts.push(action);
            }
            let auto = self.updates.auto;
            if widgets::switch_row(ui, Some(Icon::Timer), "Check automatically", None, auto, true).clicked() {
                acts.push(Action::AutoUpdate(!auto));
            }
        });
        let notes = self.updates.notes();
        if !notes.is_empty() {
            ui.add_space(14.0);
            widgets::caption(ui, "NEW IN THE UPDATE");
            card(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                    for line in notes.lines() {
                        // A version, or one of its changes.
                        let (style, color) = if line.starts_with('•') { (ty::SECONDARY, p.dim) } else { (ty::ITEM.strong(), p.text) };
                        ui.label(RichText::new(line).font(style.font()).color(color));
                    }
                });
            });
        }
        ui.add_space(14.0);
        card(ui, |ui| {
            link_row(ui, Icon::Heart, "Support dust", "Ko-fi", SUPPORT);
            link_row(ui, Icon::Globe, "Website", "knez.dev", WEBSITE);
            link_row(ui, Icon::Code, "Source code", "GitHub", REPOSITORY);
            link_row(ui, Icon::Note, "What's new", version, &format!("{REPOSITORY}/releases/tag/v{version}"));
            link_row(ui, Icon::Document, "License", "MIT", &format!("{REPOSITORY}/blob/main/LICENSE"));
            link_row(ui, Icon::Lyrics, "Report a problem", "GitHub", ISSUES);
            if widgets::menu_row(ui, Some(Icon::Folder), "Show log file", None, false, p.text).clicked() {
                acts.push(Action::RevealLog);
            }
        });
    }

    /// The parts of dust that can be turned off; one that's off says its data is kept.
    fn feature_switches(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "FEATURES");
        let row = |ui: &mut Ui, acts: &mut Actions, switch: Switch, icon: Icon, title: &str, sub: Option<&str>, keeps: bool| {
            let on = self.switch_on(switch);
            let sub = if keeps && !on { Some("Off · what it saved is kept") } else { sub };
            if widgets::switch_row(ui, Some(icon), title, sub, on, true).clicked() {
                acts.push(Action::Switch(switch, !on));
            }
        };
        row(ui, acts, Switch::Crate, Icon::Crate, "Crate", Some("Music to check out later"), true);
        if self.features().releases {
            let sub = "From artists you follow or play a lot";
            let on = self.prefs.release_alerts && self.prefs.crate_on;
            if widgets::switch_row(ui, Some(Icon::Calendar), "New releases to the Crate", Some(sub), on, self.prefs.crate_on).clicked() {
                acts.push(Action::ReleaseAlerts(!self.prefs.release_alerts));
            }
        }
        let sub = Some("Also marks what's new to you, and shuffles it first");
        row(ui, acts, Switch::History, Icon::Queue, "Play history", sub, true);
        row(ui, acts, Switch::Lyrics, Icon::Lyrics, "Lyrics", None, false);
        row(ui, acts, Switch::Genres, Icon::Note, "Artist genres", Some("Looked up on MusicBrainz"), false);
        let source = self.client.as_ref().map_or("the source", |c| c.id().name);
        let sub = Some("To love what a station plays and save it to your Crate");
        row(ui, acts, Switch::RadioSongs, Icon::Radio, &format!("Radio songs in {source}"), sub, false);
    }

    /// Which pages the sidebar lists (Home always).
    fn sidebar_switches(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "PAGES IN THE SIDEBAR");
        for page in Page::ALL.into_iter().filter(|p| self.has_page(*p)) {
            let switch = Switch::Page(page);
            let on = self.switch_on(switch);
            if widgets::switch_row(ui, Some(page.icon()), page.label(), None, on, true).clicked() {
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
            (Some(icon), a.label())
        });
        let current = Appearance::ALL.iter().position(|a| *a == self.prefs.theme).unwrap_or(0);
        if let Some(i) = widgets::segmented(ui, &options, current) {
            acts.push(Action::Appearance(Appearance::ALL[i]));
        }
    }

    /// A swatch per accent; the one in use is ringed.
    fn accent_picker(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "ACCENT");
        let p = colors();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for accent in Accent::ALL {
                let (rect, resp) = ui.allocate_exact_size(Vec2::splat(SWATCH), Sense::click());
                let picked = self.prefs.accent == accent;
                widgets::choice_named(&resp, accent.label(), picked);
                let center = rect.center();
                if picked || resp.hovered() {
                    let ring = if picked { p.text } else { p.border };
                    ui.painter().circle_stroke(center, SWATCH / 2.0 - 1.0, Stroke::new(2.0, ring));
                }
                ui.painter().circle_filled(center, SWATCH / 2.0 - 5.0, palette::accent_fill(accent));
                if accent == Accent::Auto {
                    let ink = Color32::from_black_alpha(170);
                    ui.painter().text(center, egui::Align2::CENTER_CENTER, "A", ty::META.strong().font(), ink);
                }
                if resp.on_hover_text(accent.label()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !picked {
                    acts.push(Action::Accent(accent));
                }
            }
        });
    }

    /// How big text and controls are (also ⌘+ and ⌘−, ⌘0 for 100%).
    fn scale_picker(&self, ui: &mut Ui, acts: &mut Actions) {
        widgets::caption(ui, "SIZE");
        let labels = UI_SCALES.map(|s| format!("{}%", (s * 100.0).round()));
        let options: Vec<(Option<Icon>, &str)> = labels.iter().map(|l| (None, l.as_str())).collect();
        let current = UI_SCALES.iter().position(|s| *s == self.prefs.ui_scale);
        if let Some(i) = widgets::segmented(ui, &options, current.unwrap_or(usize::MAX)) {
            acts.push(Action::UiScale(UI_SCALES[i]));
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

/// A section's title.
fn heading(ui: &mut Ui, title: &str) {
    ui.label(RichText::new(title).font(ty::SECTION_TITLE.font()).color(colors().text));
    ui.add_space(10.0);
}

/// A line that only says something: an optional icon, a title and a line under it.
/// A rounded panel grouping rows, as About's cards are.
fn card(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    egui::Frame::new().fill(colors().surface).corner_radius(CornerRadius::same(radius::PANEL)).inner_margin(egui::Margin::same(6)).show(
        ui,
        |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        },
    );
}

/// "Version 0.49.0" in a pill, centred.
fn version_pill(ui: &mut Ui, text: &str) {
    let p = colors();
    let galley = ui.painter().layout_no_wrap(text.to_string(), ty::META.font(), p.dim);
    let (rect, _) = ui.allocate_exact_size(galley.size() + vec2(20.0, 8.0), Sense::hover());
    ui.painter().rect(rect, CornerRadius::same(u8::MAX), p.raised, Stroke::new(1.0, p.line), egui::StrokeKind::Inside);
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, p.dim);
}

/// A row with an icon, two lines and a button at the right end; whether the
/// button was clicked. A second line too long to fit shows whole on hover.
fn action_row(ui: &mut Ui, icon: Icon, title: &str, sub: &str, button: &str) -> bool {
    let p = colors();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(16.0)), icon, p.accent);
    let x = rect.left() + 38.0;
    let width = rect.width() - 160.0;
    if widgets::line(ui.painter(), sub, ty::SMALL, p.dim, width).elided {
        resp.on_hover_text(sub);
    }
    let title = widgets::TextLine { text: title, style: ty::ITEM.strong(), color: p.text };
    let sub = widgets::TextLine { text: sub, style: ty::SMALL, color: p.dim };
    widgets::two_lines(ui.painter(), x, rect.center().y, width, title, sub);
    let right = Rect::from_min_max(pos2(rect.right() - 130.0, rect.top()), rect.right_bottom() - vec2(10.0, 0.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
        widgets::pill(ui, button, None, false).clicked()
    })
    .inner
}

/// An icon and what a shortcut does, and its keys as a key cap at the right end.
fn keys_row(ui: &mut Ui, icon: Icon, what: &str, keys: &str) {
    let p = colors();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, widgets::all_said(&[what, keys])));
    let galley = ui.painter().layout_no_wrap(keys.to_string(), ty::META.font(), p.dim);
    let size = vec2((galley.size().x + 14.0).max(24.0), 22.0);
    let cap = Rect::from_center_size(pos2(rect.right() - 8.0 - size.x / 2.0, rect.center().y), size);
    ui.painter().rect(cap, CornerRadius::same(radius::THUMB), p.bg, Stroke::new(1.0, p.border), egui::StrokeKind::Inside);
    ui.painter().galley(cap.center() - galley.size() / 2.0, galley, p.dim);
    icons::paint(ui.painter(), Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(15.0)), icon, p.dim);
    widgets::text_left(ui.painter(), pos2(rect.left() + 38.0, rect.center().y), what, ty::ITEM, p.text, cap.left() - rect.left() - 48.0);
}

/// A link: icon and name, where it leads at the right end; opens it when clicked.
fn link_row(ui: &mut Ui, icon: Icon, title: &str, shown: &str, url: &str) {
    let p = colors();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Link, true, title));
    let resp = resp.on_hover_text(url).on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(radius::CONTROL - 1), p.raised);
    }
    icons::paint(painter, Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), Vec2::splat(15.0)), icon, p.dim);
    widgets::text_left(painter, pos2(rect.left() + 38.0, rect.center().y), title, ty::ITEM, p.text, 160.0);
    let arrow = Rect::from_center_size(pos2(rect.right() - 16.0, rect.center().y), Vec2::splat(12.0));
    icons::paint(painter, arrow, Icon::External, if resp.hovered() { p.text } else { p.faint });
    let galley = painter.layout_no_wrap(shown.to_string(), ty::SMALL.font(), p.faint);
    let room = rect.width() - 38.0 - 170.0 - 30.0;
    if galley.size().x <= room {
        painter.galley(pos2(arrow.left() - 8.0 - galley.size().x, rect.center().y - galley.size().y / 2.0), galley, p.faint);
    }
    if resp.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

fn info_row(ui: &mut Ui, icon: Option<Icon>, title: &str, sub: &str) {
    let p = colors();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
    let mut x = rect.left() + 10.0;
    if let Some(icon) = icon {
        icons::paint(ui.painter(), Rect::from_center_size(pos2(x + 8.0, rect.center().y), Vec2::splat(16.0)), icon, p.dim);
        x += 28.0;
    }
    let title = widgets::TextLine { text: title, style: ty::ITEM.strong(), color: p.text };
    let sub = widgets::TextLine { text: sub, style: ty::SMALL, color: p.dim };
    widgets::two_lines(ui.painter(), x, rect.center().y, rect.right() - x - 10.0, title, sub);
}

/// The equalizer's curve through its bands' gains, eased between them; faint while off.
fn eq_curve(ui: &mut Ui, gains: &Gains, on: bool) {
    const STEPS: usize = 64;
    let p = colors();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), CURVE_HEIGHT), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(radius::CONTROL), p.surface);
    let inner = rect.shrink2(vec2(16.0, 12.0));
    painter.hline(inner.x_range(), inner.center().y, Stroke::new(1.0, p.line));
    debug_assert!(gains.len() > 1);
    let last = (gains.len() - 1) as f32;
    let y = |db: f32| inner.center().y - db / RANGE * inner.height() / 2.0;
    // The gain at a point between two bands (`at` counts bands from 0), on a
    // Catmull-Rom spline through them, so the curve flows as the sound does.
    let band = |i: isize| gains[i.clamp(0, gains.len() as isize - 1) as usize];
    let gain = |at: f32| {
        let i = at.floor() as isize;
        let t = at - i as f32;
        let (p0, p1, p2, p3) = (band(i - 1), band(i), band(i + 1), band(i + 2));
        let db = 0.5 * (2.0 * p1 + (p2 - p0) * t + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t * t + (3.0 * (p1 - p2) + p3 - p0) * t * t * t);
        db.clamp(-RANGE, RANGE)
    };
    let points: Vec<_> = (0..=STEPS)
        .map(|step| {
            let along = step as f32 / STEPS as f32;
            pos2(inner.left() + along * inner.width(), y(gain(along * last)))
        })
        .collect();
    let color = if on { p.accent } else { p.faint };
    painter.add(egui::Shape::line(points, Stroke::new(2.0, color)));
    for (i, db) in gains.iter().enumerate() {
        painter.circle_filled(pos2(inner.left() + i as f32 / last * inner.width(), y(*db)), 3.0, color);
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
        let mut resp = widgets::thin_slider(ui, value, (ui.available_width() - VALUE).max(80.0), true, false);
        widgets::slider_named(ui, &mut resp, label, value_text, value);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_search_finds_settings_by_name_and_other_words() {
        let all = |_| true;
        assert!(find("  ", all).is_empty());
        assert_eq!(find("eq", all), vec![(Section::Sound, "Equalizer")]);
        assert_eq!(find("HomePod", all), vec![(Section::Devices, "Look for AirPlay speakers")]);
        let sound: Vec<_> = find("sound", all).into_iter().map(|(s, _)| s).collect();
        assert!(!sound.is_empty() && sound.iter().all(|s| *s == Section::Sound), "a section's name finds its settings");
        assert!(find("ban", |needs| needs != Needs::Bans).is_empty(), "not offered: not found");
        let found = find("e", all);
        let order: Vec<_> = found.iter().map(|(s, _)| Section::ALL.iter().position(|x| x == s)).collect();
        assert!(order.is_sorted(), "in section order");
    }
}
