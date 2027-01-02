//! Global shortcuts: play/pause, next, previous, love and don't play this, from
//! any app while dust is in the background. Off unless turned on (Settings →
//! Shortcuts); on Linux they need X11.

use super::app::App;
use super::notify::{self, Notice};
use super::style::icons::Icon;
use crate::model::{BanEntry, Likeable, Track};
use crate::player::{Cmd, Status};
use eframe::egui;
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Mutex, PoisonError};

/// What a global shortcut does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlobalKey {
    Toggle,
    Next,
    Previous,
    Love,
    DontPlay,
}

/// The modifiers every global shortcut holds: ones apps rarely take together.
/// Elsewhere than macOS they go with keys that type nothing, as Ctrl+Alt is AltGr
/// on Windows: Ctrl+Alt+Shift+L would take Ł from a Polish keyboard.
#[cfg(target_os = "macos")]
const MODIFIERS: Modifiers = Modifiers::CONTROL.union(Modifiers::ALT).union(Modifiers::META);
#[cfg(not(target_os = "macos"))]
const MODIFIERS: Modifiers = Modifiers::CONTROL.union(Modifiers::ALT).union(Modifiers::SHIFT);

impl GlobalKey {
    pub const ALL: [GlobalKey; 5] = [GlobalKey::Toggle, GlobalKey::Next, GlobalKey::Previous, GlobalKey::Love, GlobalKey::DontPlay];

    /// The key held with [`MODIFIERS`], and its name.
    #[cfg(target_os = "macos")]
    fn key(self) -> (Code, &'static str) {
        match self {
            GlobalKey::Toggle => (Code::KeyP, "P"),
            GlobalKey::Next => (Code::KeyN, "N"),
            GlobalKey::Previous => (Code::KeyB, "B"),
            GlobalKey::Love => (Code::KeyL, "L"),
            GlobalKey::DontPlay => (Code::KeyD, "D"),
        }
    }

    #[cfg(not(target_os = "macos"))]
    fn key(self) -> (Code, &'static str) {
        match self {
            GlobalKey::Toggle => (Code::Space, "Space"),
            GlobalKey::Next => (Code::ArrowRight, "Right"),
            GlobalKey::Previous => (Code::ArrowLeft, "Left"),
            GlobalKey::Love => (Code::ArrowUp, "Up"),
            GlobalKey::DontPlay => (Code::ArrowDown, "Down"),
        }
    }

    fn code(self) -> Code {
        self.key().0
    }

    fn hotkey(self) -> HotKey {
        HotKey::new(Some(MODIFIERS), self.code())
    }

    pub fn icon(self) -> Icon {
        match self {
            GlobalKey::Toggle => Icon::Play,
            GlobalKey::Next => Icon::Next,
            GlobalKey::Previous => Icon::Prev,
            GlobalKey::Love => Icon::HeartOutline,
            GlobalKey::DontPlay => Icon::Ban,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GlobalKey::Toggle => "Play or pause",
            GlobalKey::Next => "Next track",
            GlobalKey::Previous => "Previous track",
            GlobalKey::Love => "Love the track playing (again: unlove)",
            GlobalKey::DontPlay => "Don't play the track playing",
        }
    }

    /// The keys as this platform writes them: "⌃⌥⌘P", "Ctrl+Alt+Shift+Space".
    pub fn keys(self) -> String {
        let name = self.key().1;
        if cfg!(target_os = "macos") { format!("⌃⌥⌘{name}") } else { format!("Ctrl+Alt+Shift+{name}") }
    }
}

/// Where pressed shortcuts go: the app's channel, and its context to wake it.
/// The library takes one handler for the process, so it's set once and reads this.
static SINK: Mutex<Option<(Sender<u32>, egui::Context)>> = Mutex::new(None);

/// The shortcuts while they're on; dropping it lets them go.
pub struct GlobalKeys {
    manager: GlobalHotKeyManager,
    /// The ones registered, by the library's id.
    registered: Vec<(u32, GlobalKey)>,
    /// The ones another app has already.
    pub taken: Vec<GlobalKey>,
    pressed: Receiver<u32>,
}

impl GlobalKeys {
    /// Register the shortcuts (on the main thread: macOS wants it there); Err,
    /// saying why, where there can be none.
    pub fn start(ctx: &egui::Context) -> Result<Self, String> {
        // The library grabs keys on X11 only: under Wayland they'd look set and
        // never fire (dust itself is a Wayland window there).
        if cfg!(target_os = "linux")
            && (std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var("XDG_SESSION_TYPE").is_ok_and(|t| t == "wayland"))
        {
            return Err("they need an X11 session; Wayland doesn't let apps set them".into());
        }
        let manager = GlobalHotKeyManager::new().map_err(|e| e.to_string())?;
        let (tx, pressed) = channel();
        *SINK.lock().unwrap_or_else(PoisonError::into_inner) = Some((tx, ctx.clone()));
        GlobalHotKeyEvent::set_event_handler(Some(|event: GlobalHotKeyEvent| {
            if event.state != HotKeyState::Pressed {
                return;
            }
            if let Some((tx, ctx)) = SINK.lock().unwrap_or_else(PoisonError::into_inner).as_ref() {
                let _ = tx.send(event.id);
                ctx.request_repaint();
            }
        }));
        let (mut registered, mut taken) = (Vec::new(), Vec::new());
        for key in GlobalKey::ALL {
            let hotkey = key.hotkey();
            match manager.register(hotkey) {
                Ok(()) => registered.push((hotkey.id(), key)),
                Err(e) => {
                    log_warn!("global shortcut {}: {e}", key.keys());
                    taken.push(key);
                }
            }
        }
        if registered.is_empty() {
            return Err("other apps have all of these keys".into());
        }
        Ok(Self { manager, registered, taken, pressed })
    }

    /// The shortcuts pressed since the last look.
    pub fn pressed(&self) -> Vec<GlobalKey> {
        self.pressed.try_iter().filter_map(|id| self.registered.iter().find(|(r, _)| *r == id).map(|(_, key)| *key)).collect()
    }
}

impl Drop for GlobalKeys {
    fn drop(&mut self) {
        for key in self.registered.iter().map(|(_, key)| key.hotkey()) {
            let _ = self.manager.unregister(key);
        }
        *SINK.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

impl App {
    /// Turn the shortcuts on or off as the preferences say.
    pub(super) fn apply_global_keys(&mut self, ctx: &egui::Context) {
        match (self.prefs.global_keys, self.global_keys.is_some()) {
            (true, false) => match GlobalKeys::start(ctx) {
                Ok(keys) => {
                    self.global_keys = Some(keys);
                    self.global_keys_error = None;
                }
                Err(e) => {
                    log_warn!("global shortcuts: {e}");
                    self.global_keys_error = Some(e);
                }
            },
            (false, true) => self.global_keys = None,
            _ => {}
        }
        if !self.prefs.global_keys {
            self.global_keys_error = None;
        }
    }

    pub(super) fn set_global_keys(&mut self, ctx: &egui::Context, on: bool) {
        self.prefs.update(|p| p.global_keys = on);
        self.apply_global_keys(ctx);
    }

    /// The shortcuts pressed since the last frame, done; dropped when no one is
    /// logged in (`st` None), so they don't all happen once someone is.
    pub(super) fn global_keys_tick(&mut self, ctx: &egui::Context, st: Option<&Status>) {
        let pressed = self.global_keys.as_ref().map(GlobalKeys::pressed).unwrap_or_default();
        let Some(st) = st else { return };
        for key in pressed {
            self.global_key(ctx, key, st);
        }
    }

    pub(super) fn global_key(&mut self, ctx: &egui::Context, key: GlobalKey, st: &Status) {
        log_debug!("global shortcut: {key:?}");
        let music = st.track.as_ref().filter(|t| t.is_song());
        match key {
            GlobalKey::Toggle => self.player.send(Cmd::Toggle),
            GlobalKey::Next => self.player.send(Cmd::Next),
            GlobalKey::Previous => self.player.send(Cmd::Prev),
            GlobalKey::Love => {
                let Some(track) = music else { return };
                let what = Likeable::Track(track.id.clone());
                let loved = !self.is_liked(&what);
                self.toggle_like(what);
                self.tell(ctx, if loved { "Loved" } else { "Unloved" }, track);
            }
            GlobalKey::DontPlay => {
                let Some(track) = music else { return };
                if !self.features().ban {
                    self.toasts.info(ctx, "This account can't keep tracks out");
                    return;
                }
                self.set_banned(vec![BanEntry::track(track)], true);
                self.tell(ctx, "Won't play", track);
            }
        }
    }

    /// What a shortcut did to `track`, told while dust is out of sight (where
    /// notifications can show); in sight, the like's or ban's own toast tells it.
    fn tell(&mut self, ctx: &egui::Context, what: &str, track: &Track) {
        let out_of_sight = ctx.input(|i| notify::out_of_sight(i.viewport(), i.focused, self.mini_player.is_some()));
        if out_of_sight && notify::available() {
            notify::show(Notice { title: what.to_string(), body: format!("{} — {}", track.title, track.artist) });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::testing::{TestApp, deezer, queue, track};

    #[test]
    fn shortcuts_control_the_player_and_love_or_ban_the_track_playing() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        let mut st = queue(&[1, 2], 0);
        st.track = Some(track(1, true));
        let ctx = t.ctx.clone();
        t.app.global_key(&ctx, GlobalKey::Next, &st);
        assert!(t.sent().iter().any(|c| matches!(c, Cmd::Next)));
        t.app.global_key(&ctx, GlobalKey::Love, &st);
        assert!(t.app.is_liked(&Likeable::Track(crate::model::TrackId::from(1))));
        t.app.global_key(&ctx, GlobalKey::DontPlay, &st);
        assert!(t.app.is_banned(&crate::model::Ban::Track(crate::model::TrackId::from(1))));
        assert!(t.sent().iter().any(|c| matches!(c, Cmd::SkipBanned)));
    }

    #[test]
    fn each_shortcut_has_its_own_keys() {
        let mut ids: Vec<u32> = GlobalKey::ALL.iter().map(|k| k.hotkey().id()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), GlobalKey::ALL.len());
        let keys = GlobalKey::Love.keys();
        let expected = if cfg!(target_os = "macos") { "⌃⌥⌘L" } else { "Ctrl+Alt+Shift+Up" };
        assert_eq!(keys, expected);
    }
}
