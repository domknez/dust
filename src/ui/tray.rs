//! An icon in the menu bar (macOS) or the system tray (Windows; Linux through
//! StatusNotifierItem), with a menu: what's playing, play/pause, next, previous,
//! love, and showing or quitting dust. Off unless turned on (Settings → General).

use super::app::App;
use super::global_keys::GlobalKey;
use crate::model::Likeable;
use crate::player::{State, Status};
use eframe::egui;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};
use tray_icon::menu::{Menu, MenuEvent, MenuEventHandler, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};

/// Where the menu's (and the icon's) clicks go while the icon is up: the app's
/// channel, and its context to wake it. The icon's handler can be set only once
/// a process, so both handlers read this.
static SINK: Mutex<Option<(Sender<Row>, egui::Context)>> = Mutex::new(None);

fn send(row: Row) {
    if let Some((tx, ctx)) = SINK.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
        let _ = tx.send(row);
        ctx.request_repaint();
    }
}

/// What a menu row does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    Toggle,
    Next,
    Previous,
    Love,
    Show,
    Quit,
}

impl Row {
    const ALL: [Row; 6] = [Row::Toggle, Row::Next, Row::Previous, Row::Love, Row::Show, Row::Quit];

    fn id(self) -> &'static str {
        match self {
            Row::Toggle => "dust-toggle",
            Row::Next => "dust-next",
            Row::Previous => "dust-previous",
            Row::Love => "dust-love",
            Row::Show => "dust-show",
            Row::Quit => "dust-quit",
        }
    }

    fn of(id: &MenuId) -> Option<Row> {
        Row::ALL.into_iter().find(|row| id.0 == row.id())
    }
}

/// What the menu shows, to change it only when that changes.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Shown {
    /// "Title — Artist", or None with nothing playing.
    pub playing: Option<String>,
    pub paused: bool,
    /// The track playing is music (it can be loved), and is loved.
    pub can_love: bool,
    pub loved: bool,
}

/// The longest "Title — Artist" the menu shows, in characters.
const NOW_PLAYING: usize = 48;

impl Shown {
    pub fn of(st: &Status, loved: bool) -> Shown {
        let track = st.track.as_ref();
        let playing = track.map(|t| {
            let line = if t.artist.is_empty() { t.title.clone() } else { format!("{} — {}", t.title, t.artist) };
            let line = if line.chars().count() > NOW_PLAYING {
                format!("{}…", line.chars().take(NOW_PLAYING - 1).collect::<String>())
            } else {
                line
            };
            // Menus take "&" for a mnemonic; "&&" shows one.
            line.replace('&', "&&")
        });
        let can_love = track.is_some_and(|t| t.is_song());
        Shown { playing, paused: !matches!(st.state, State::Playing | State::Loading), can_love, loved: can_love && loved }
    }
}

/// The icon and its menu while it's on; dropping it takes the icon away.
pub struct Tray {
    _icon: TrayIcon,
    now: MenuItem,
    toggle: MenuItem,
    next: MenuItem,
    previous: MenuItem,
    love: MenuItem,
    clicked: Receiver<Row>,
    /// Who hears of menu clicks without the icon (macOS's menu bar).
    before: Option<MenuEventHandler>,
    shown: Option<Shown>,
}

impl Tray {
    /// Put the icon up (on the main thread, which runs the event loop).
    pub fn start(ctx: &egui::Context) -> Result<Tray, String> {
        let item = |row: Row, text: &str| MenuItem::with_id(row.id(), text, true, None);
        let now = MenuItem::new("Nothing playing", false, None);
        let (toggle, next, previous, love) =
            (item(Row::Toggle, "Play"), item(Row::Next, "Next"), item(Row::Previous, "Previous"), item(Row::Love, "Love"));
        let (show, quit) = (item(Row::Show, "Show dust"), item(Row::Quit, "Quit dust"));
        let menu = Menu::new();
        let separator = PredefinedMenuItem::separator;
        for entry in [
            &now as &dyn tray_icon::menu::IsMenuItem,
            &separator(),
            &toggle,
            &next,
            &previous,
            &separator(),
            &love,
            &separator(),
            &show,
            &quit,
        ] {
            menu.append(entry).map_err(|e| e.to_string())?;
        }
        let (tx, clicked) = channel();
        *SINK.lock().unwrap_or_else(PoisonError::into_inner) = Some((tx, ctx.clone()));
        let before = MenuEvent::set_event_handler(None);
        let others = before.clone();
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            if let Some(row) = Row::of(&event.id) {
                send(row);
            } else if let Some(others) = &others {
                others(event);
            }
        })));
        // Handled, so they don't pile up unread. Linux's tray opens the menu on a
        // right click only: a left click shows dust (elsewhere it opens the menu).
        TrayIconEvent::set_event_handler(Some(|event: TrayIconEvent| {
            if cfg!(target_os = "linux")
                && let TrayIconEvent::Click { button: tray_icon::MouseButton::Left, .. } = event
            {
                send(Row::Show);
            }
        }));
        let builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("dust").with_menu_on_left_click(true);
        // macOS draws a template icon in the menu bar's own colour.
        #[cfg(target_os = "macos")]
        let builder = builder.with_icon_templated(icon(true)?);
        #[cfg(not(target_os = "macos"))]
        let builder = builder.with_icon(icon(false)?);
        let tray = match builder.build() {
            Ok(tray) => tray,
            Err(e) => {
                MenuEvent::set_event_handler(before);
                return Err(e.to_string());
            }
        };
        Ok(Tray { _icon: tray, now, toggle, next, previous, love, clicked, before, shown: None })
    }

    /// Bring the menu in line with `shown`; cheap when nothing changed.
    fn update(&mut self, shown: Shown) {
        if self.shown.as_ref() == Some(&shown) {
            return;
        }
        self.now.set_text(shown.playing.as_deref().unwrap_or("Nothing playing"));
        self.toggle.set_text(if shown.paused { "Play" } else { "Pause" });
        let has_track = shown.playing.is_some();
        for item in [&self.toggle, &self.next, &self.previous] {
            item.set_enabled(has_track);
        }
        self.love.set_text(if shown.loved { "Unlove" } else { "Love" });
        self.love.set_enabled(shown.can_love);
        self.shown = Some(shown);
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        MenuEvent::set_event_handler(self.before.take());
        *SINK.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// The dust particles of the small logo, on a 16 × 16 grid: left, top, size, and
/// whether it's one of the fainter ones.
const PARTICLES: [(usize, usize, usize, bool); 9] = [
    (3, 8, 5, false),
    (9, 8, 2, false),
    (9, 11, 1, false),
    (3, 5, 2, false),
    (6, 5, 1, false),
    (11, 5, 2, true),
    (8, 3, 1, true),
    (12, 9, 1, true),
    (13, 2, 1, true),
];

/// The particles as `size` × `size` RGBA (a multiple of 16): black, for a template
/// macOS tints, or the logo's lime on its dark tile (so it shows on a light taskbar
/// too).
fn particles(size: usize, template: bool) -> Vec<u8> {
    let scale = size / 16;
    let mut rgba = vec![0u8; size * size * 4];
    if !template {
        // The tile, its corners rounded like the logo's (3 of 16).
        let radius = 3.0 * scale as f32;
        let last = (size - 1) as f32;
        for y in 0..size {
            for x in 0..size {
                let (fx, fy) = (x as f32, y as f32);
                let cx = fx.clamp(radius - 0.5, last - radius + 0.5);
                let cy = fy.clamp(radius - 0.5, last - radius + 0.5);
                if (fx - cx).hypot(fy - cy) <= radius {
                    rgba[(y * size + x) * 4..][..4].copy_from_slice(&[0x16, 0x17, 0x18, 255]);
                }
            }
        }
    }
    for (left, top, side, faint) in PARTICLES {
        let [r, g, b] = match (template, faint) {
            (true, _) => [0, 0, 0],
            (false, false) => [0xc6, 0xf3, 0x6b],
            (false, true) => [0x6f, 0x87, 0x40],
        };
        let alpha = if template && faint { 140 } else { 255 };
        for y in top * scale..(top + side) * scale {
            for x in left * scale..(left + side) * scale {
                rgba[(y * size + x) * 4..][..4].copy_from_slice(&[r, g, b, alpha]);
            }
        }
    }
    rgba
}

/// The icon: 32 px, which macOS shows at 16 pt (sharp on Retina), and Windows at
/// 16 px halving the grid exactly.
fn icon(template: bool) -> Result<Icon, String> {
    let scale = if cfg!(target_os = "macos") { 2.0 } else { 1.0 };
    Icon::from_rgba_with_scale(particles(32, template), 32, 32, scale).map_err(|e| e.to_string())
}

/// Bring dust forward from wherever it went: hidden (⌘H) or minimised; a status
/// item's click doesn't make the app active by itself.
fn show_window(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    #[cfg(target_os = "macos")]
    activate_app();
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}

#[cfg(target_os = "macos")]
fn activate_app() {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    let Some(class) = AnyClass::get(c"NSApplication") else { return };
    // SAFETY: plain AppKit messages to the shared application, on the main thread
    // (the UI's), with the types AppKit declares.
    unsafe {
        let app: *mut AnyObject = msg_send![class, sharedApplication];
        if app.is_null() {
            return;
        }
        let nil: *mut AnyObject = std::ptr::null_mut();
        let _: () = msg_send![app, unhide: nil];
        let _: () = msg_send![app, activateIgnoringOtherApps: Bool::YES];
    }
}

impl App {
    /// Put the icon up or take it away as the preferences say.
    pub(super) fn apply_tray(&mut self, ctx: &egui::Context) {
        match (self.prefs.tray, self.tray.is_some()) {
            (true, false) => match Tray::start(ctx) {
                Ok(tray) => {
                    self.tray = Some(tray);
                    self.tray_error = None;
                }
                Err(e) => {
                    log_warn!("tray icon: {e}");
                    self.tray_error = Some(e);
                }
            },
            (false, true) => self.tray = None,
            _ => {}
        }
        if !self.prefs.tray {
            self.tray_error = None;
        }
    }

    pub(super) fn set_tray(&mut self, ctx: &egui::Context, on: bool) {
        self.prefs.update(|p| p.tray = on);
        self.apply_tray(ctx);
    }

    /// The menu's clicks done, and the menu kept in step (`st`: None with no
    /// one logged in, when only showing and quitting do anything).
    pub(super) fn tray_tick(&mut self, ctx: &egui::Context, st: Option<&Status>) {
        let Some(tray) = &self.tray else { return };
        let clicked: Vec<Row> = tray.clicked.try_iter().collect();
        for row in clicked {
            match (row, st) {
                (Row::Show, _) => show_window(ctx),
                (Row::Quit, _) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                (_, None) => {}
                (Row::Toggle, Some(st)) => self.global_key(ctx, GlobalKey::Toggle, st),
                (Row::Next, Some(st)) => self.global_key(ctx, GlobalKey::Next, st),
                (Row::Previous, Some(st)) => self.global_key(ctx, GlobalKey::Previous, st),
                (Row::Love, Some(st)) => self.global_key(ctx, GlobalKey::Love, st),
            }
        }
        let shown = match st {
            Some(st) => {
                let loved = st.track.as_ref().is_some_and(|t| self.is_liked(&Likeable::Track(t.id.clone())));
                Shown::of(st, loved)
            }
            None => Shown::default(),
        };
        if let Some(tray) = &mut self.tray {
            tray.update(shown);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Track;
    use std::sync::Arc;

    #[test]
    fn the_menu_says_whats_playing_short() {
        let long = Track { title: "x".repeat(80), ..Track::test(1) };
        let st = Status { state: State::Paused, track: Some(long), queue: Arc::new(Vec::new()), ..Default::default() };
        let shown = Shown::of(&st, true);
        assert_eq!(shown.playing.as_ref().map(|p| p.chars().count()), Some(NOW_PLAYING));
        let both = Track { artist: "Simon & Garfunkel".into(), ..Track::test(3) };
        let st_both = Status { track: Some(both), ..Default::default() };
        assert_eq!(Shown::of(&st_both, false).playing.as_deref(), Some("Song 3 — Simon && Garfunkel"), "a mnemonic otherwise");
        assert!(shown.paused && shown.can_love && shown.loved);
        let st = Status { state: State::Playing, track: Some(Track::test(2)), ..Default::default() };
        assert_eq!(Shown::of(&st, false), Shown { playing: Some("Song 2 — A".into()), paused: false, can_love: true, loved: false });
        assert_eq!(Shown::of(&Status::default(), true), Shown { paused: true, ..Shown::default() });
    }

    #[test]
    fn the_icon_is_the_logos_particles() {
        let rgba = particles(32, true);
        let alpha = |x: usize, y: usize| rgba[(y * 32 + x) * 4 + 3];
        assert_eq!(alpha(7, 17), 255, "the big particle");
        assert_eq!(alpha(20, 20), 0, "between particles");
        assert_eq!(alpha(16, 6), 140, "a faint one");
        let tile = particles(32, false);
        assert_eq!(&tile[..4], &[0, 0, 0, 0], "a rounded corner");
        assert_eq!(&tile[(20 * 32 + 20) * 4..][..4], &[0x16, 0x17, 0x18, 255], "the dark tile between particles");
        assert!(Row::of(&MenuId::new(Row::Love.id())) == Some(Row::Love));
    }
}
