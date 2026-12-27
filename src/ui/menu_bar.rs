//! The menus at the top of the screen on macOS. winit makes only the app's own menu
//! (About, Hide, Quit); these replace it.
//!
//! macOS gives a menu's shortcut to the menu, not to the window. A pick that has
//! a shortcut in dust is handed on as that key press, so it does what the key does
//! elsewhere, wherever the listener is (⌘A in a text field, say, or in a list).

use super::action::Action;
use super::app::App;
use super::global_keys::GlobalKey;
use super::shortcuts;
use super::views::Section;
use crate::player::Status;
use eframe::egui::{self, Event, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use std::ffi::CStr;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use tray_icon::menu::accelerator::{Accelerator, Modifiers as MenuModifiers};
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};

/// What a menu item of dust's own does (the system does the rest: Hide, Minimize...).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pick {
    Settings,
    Updates,
    Import,
    Close,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    /// The same as pressing this in the window.
    Press(KeyboardShortcut),
    Player(GlobalKey),
}

impl Pick {
    /// The keys shown by the item, which pick it.
    fn keys(self) -> Option<KeyboardShortcut> {
        let command = |key| Some(KeyboardShortcut::new(Modifiers::COMMAND, key));
        match self {
            Pick::Settings => Some(shortcuts::SETTINGS),
            Pick::Close => command(Key::W),
            Pick::Undo => command(Key::Z),
            Pick::Redo => Some(KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z)),
            Pick::Cut => command(Key::X),
            Pick::Copy => command(Key::C),
            Pick::Paste => command(Key::V),
            Pick::SelectAll => command(Key::A),
            Pick::Press(keys) => Some(keys),
            Pick::Updates | Pick::Import | Pick::Player(_) => None,
        }
    }

    /// What the window is told, for the ones it handles as input.
    fn event(self) -> Option<Event> {
        match self {
            Pick::Cut => Some(Event::Cut),
            Pick::Copy => Some(Event::Copy),
            Pick::Undo | Pick::Redo | Pick::SelectAll | Pick::Press(_) => self.keys().map(|keys| Event::Key {
                key: keys.logical_key,
                physical_key: None,
                pressed: true,
                repeat: false,
                // As egui reports ⌘ held on macOS.
                modifiers: Modifiers { mac_cmd: true, ..keys.modifiers },
            }),
            _ => None,
        }
    }

    /// The AppKit action for it, for when one of the system's own windows (a file
    /// dialog, About) has the keyboard instead of dust's.
    fn system_action(self) -> Option<&'static CStr> {
        Some(match self {
            Pick::Close => c"performClose:",
            Pick::Undo => c"undo:",
            Pick::Redo => c"redo:",
            Pick::Cut => c"cut:",
            Pick::Copy => c"copy:",
            Pick::Paste => c"paste:",
            Pick::SelectAll => c"selectAll:",
            _ => return None,
        })
    }
}

/// `keys` the way menus take them.
fn accelerator(keys: KeyboardShortcut) -> Option<Accelerator> {
    let name = keys.logical_key.name();
    let code = if name.len() == 1 { format!("Key{name}") } else { name.to_string() };
    let mut modifiers = MenuModifiers::META;
    if keys.modifiers.shift {
        modifiers |= MenuModifiers::SHIFT;
    }
    Some(Accelerator::new(modifiers, code.parse().ok()?))
}

/// The menus, up as long as this is kept.
pub struct MenuBar {
    _menu: Menu,
    picked: Receiver<Pick>,
    /// Key presses for the window's next frame.
    events: Vec<Event>,
}

impl MenuBar {
    /// Put the menus up (on the main thread); None elsewhere than macOS. The tray
    /// icon's menu, started later, passes on what isn't its own.
    pub fn start(ctx: &egui::Context) -> Option<Self> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        Self::build(ctx).inspect_err(|e| log_warn!("menu bar: {e}")).ok()
    }

    fn build(ctx: &egui::Context) -> tray_icon::menu::Result<Self> {
        let mut picks = Vec::new();
        let mut item = |text: &str, pick: Pick| {
            let item = MenuItem::new(text, true, pick.keys().and_then(accelerator));
            picks.push((item.id().clone(), pick));
            item
        };
        let line = PredefinedMenuItem::separator;
        let dust = Submenu::with_items(
            "dust",
            true,
            &[
                &PredefinedMenuItem::about(Some("About dust"), None),
                &line(),
                &item("Settings…", Pick::Settings),
                &item("Check for Updates…", Pick::Updates),
                &line(),
                &PredefinedMenuItem::services(None),
                &line(),
                &PredefinedMenuItem::hide(Some("Hide dust")),
                &PredefinedMenuItem::hide_others(None),
                &PredefinedMenuItem::show_all(None),
                &line(),
                &PredefinedMenuItem::quit(Some("Quit dust")),
            ],
        )?;
        let file =
            Submenu::with_items("File", true, &[&item("Import a Playlist…", Pick::Import), &line(), &item("Close Window", Pick::Close)])?;
        let edit = Submenu::with_items(
            "Edit",
            true,
            &[
                &item("Undo", Pick::Undo),
                &item("Redo", Pick::Redo),
                &line(),
                &item("Cut", Pick::Cut),
                &item("Copy", Pick::Copy),
                &item("Paste", Pick::Paste),
                &item("Select All", Pick::SelectAll),
                &line(),
                &item("Search", Pick::Press(shortcuts::SEARCH)),
            ],
        )?;
        let view = Submenu::with_items(
            "View",
            true,
            &[
                &item("Commands…", Pick::Press(shortcuts::PALETTE)),
                &line(),
                &item("Mini Player", Pick::Press(shortcuts::MINI_PLAYER)),
                &item("Full-Screen Player", Pick::Press(shortcuts::STAGE)),
                &line(),
                &PredefinedMenuItem::fullscreen(None),
            ],
        )?;
        let playback = Submenu::with_items(
            "Playback",
            true,
            &[
                &item("Play/Pause", Pick::Player(GlobalKey::Toggle)),
                &item("Next", Pick::Player(GlobalKey::Next)),
                &item("Previous", Pick::Player(GlobalKey::Previous)),
                &line(),
                &item("Love/Unlove", Pick::Player(GlobalKey::Love)),
            ],
        )?;
        let window = Submenu::with_items(
            "Window",
            true,
            &[&PredefinedMenuItem::minimize(None), &PredefinedMenuItem::zoom(None), &line(), &PredefinedMenuItem::bring_all_to_front(None)],
        )?;
        let menu = Menu::with_items(&[&dust, &file, &edit, &view, &playback, &window])?;
        #[cfg(target_os = "macos")]
        {
            menu.init_for_nsapp();
            window.set_as_windows_menu_for_nsapp();
        }
        let (tx, picked) = channel();
        let ctx = ctx.clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
            let Some((_, pick)) = picks.iter().find(|(id, _)| *id == event.id) else { return };
            if !pick.system_action().is_some_and(appkit::send_to_system_window) {
                let _ = tx.send(*pick);
                ctx.request_repaint();
            }
        })));
        Ok(Self { _menu: menu, picked, events: Vec::new() })
    }
}

impl App {
    /// What was picked in the menus, done (`st`: None with no one logged in, when
    /// only editing and closing do anything).
    pub(super) fn menu_bar_tick(&mut self, ctx: &egui::Context, st: Option<&Status>) {
        let picked: Vec<Pick> = self.menu_bar.iter().flat_map(|bar| bar.picked.try_iter()).collect();
        for pick in picked {
            let event = self.menu_pick(ctx, pick, st);
            if let Some(bar) = &mut self.menu_bar {
                bar.events.extend(event);
            }
        }
    }

    /// The key presses picked in the menus, into this frame's input: call before
    /// anything reads it.
    pub(super) fn menu_bar_input(&mut self, ctx: &egui::Context) {
        if let Some(bar) = &mut self.menu_bar {
            ctx.input_mut(|i| i.events.append(&mut bar.events));
        }
    }

    /// Do `pick`, or return the input that does it.
    fn menu_pick(&mut self, ctx: &egui::Context, pick: Pick, st: Option<&Status>) -> Option<Event> {
        match (pick, st) {
            (Pick::Close, _) => appkit::hide_app(),
            // egui reads the clipboard for it.
            (Pick::Paste, _) => ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            (Pick::Player(key), Some(st)) => self.global_key(ctx, key, st),
            (Pick::Settings, Some(_)) => {
                let show = !self.show_settings || !self.in_full_window(ctx);
                self.show_full_window(ctx);
                self.update(ctx, Action::ShowSettings(show));
            }
            (Pick::Updates, Some(_)) => {
                self.show_full_window(ctx);
                self.update(ctx, Action::SettingsSection(Section::About));
                self.update(ctx, Action::ShowSettings(true));
                self.update(ctx, Action::CheckForUpdates);
            }
            (Pick::Import, Some(_)) => {
                self.show_full_window(ctx);
                self.update(ctx, Action::ShowSettings(false));
                self.update(ctx, Action::ImportPlaylist);
            }
            (Pick::Player(_) | Pick::Settings | Pick::Updates | Pick::Import, None) => {}
            _ => return pick.event(),
        }
        None
    }

    /// The full window is on screen, where dialogs show.
    fn in_full_window(&self, ctx: &egui::Context) -> bool {
        self.mini_player.is_none() && self.stage.is_none() && ctx.input(|i| i.viewport().minimized != Some(true))
    }

    fn show_full_window(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        if self.mini_player.is_some() {
            self.toggle_mini_player(ctx);
        }
        if self.stage.is_some() {
            self.toggle_stage(ctx);
        }
    }
}

#[cfg(target_os = "macos")]
mod appkit {
    use objc2::msg_send;
    use objc2::runtime::{AnyClass, AnyObject, Bool, Sel};
    use std::ffi::CStr;

    /// The shared application; None before it's there.
    fn app() -> Option<*mut AnyObject> {
        let class = AnyClass::get(c"NSApplication")?;
        // SAFETY: a plain AppKit message with the types AppKit declares.
        let app: *mut AnyObject = unsafe { msg_send![class, sharedApplication] };
        (!app.is_null()).then_some(app)
    }

    /// Send `action` to the window with the keyboard if it's one of the system's;
    /// false when it's dust's own, or there is none. On the main thread.
    pub fn send_to_system_window(action: &CStr) -> bool {
        let (Some(app), Some(winit_window)) = (app(), AnyClass::get(c"WinitWindow")) else { return false };
        // SAFETY: plain AppKit messages to the shared application and its window, on
        // the main thread (menus are picked there), with the types AppKit declares.
        unsafe {
            let window: *mut AnyObject = msg_send![app, keyWindow];
            if window.is_null() {
                return false;
            }
            let ours: Bool = msg_send![window, isKindOfClass: winit_window];
            if ours.as_bool() {
                return false;
            }
            let nil: *mut AnyObject = std::ptr::null_mut();
            let _: Bool = msg_send![app, sendAction: Sel::register(action), to: nil, from: nil];
        }
        true
    }

    /// Hide dust, as ⌘H does: the music plays on, and the Dock icon brings it back.
    /// On the main thread.
    pub fn hide_app() {
        let Some(app) = app() else { return };
        let nil: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: a plain AppKit message on the main thread (the UI's).
        let _: () = unsafe { msg_send![app, hide: nil] };
    }
}

#[cfg(not(target_os = "macos"))]
mod appkit {
    pub fn send_to_system_window(_: &std::ffi::CStr) -> bool {
        false
    }

    pub fn hide_app() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Cmd;
    use crate::ui::app::testing::{TestApp, deezer, queue};

    #[test]
    fn every_shortcut_has_its_menu_keys() {
        let picks = [
            Pick::Settings,
            Pick::Close,
            Pick::Undo,
            Pick::Redo,
            Pick::Cut,
            Pick::Copy,
            Pick::Paste,
            Pick::SelectAll,
            Pick::Press(shortcuts::SEARCH),
            Pick::Press(shortcuts::PALETTE),
            Pick::Press(shortcuts::MINI_PLAYER),
            Pick::Press(shortcuts::STAGE),
        ];
        for pick in picks {
            assert!(pick.keys().and_then(accelerator).is_some(), "{pick:?}");
        }
    }

    #[test]
    fn a_pick_is_the_key_press_the_window_knows() {
        for keys in [shortcuts::SEARCH, shortcuts::STAGE] {
            let input = egui::RawInput { events: Pick::Press(keys).event().into_iter().collect(), ..Default::default() };
            let mut pressed = false;
            egui::Context::default().run_ui(input, |ui| pressed |= ui.input_mut(|i| i.consume_shortcut(&keys))).textures_delta.clear();
            assert!(pressed, "{keys:?}");
        }
    }

    #[test]
    fn picks_control_the_player_and_open_settings_once_logged_in() {
        let mut t = TestApp::new("");
        let ctx = t.ctx.clone();
        t.app.menu_pick(&ctx, Pick::Settings, None);
        assert!(!t.app.show_settings, "nothing to set before logging in");
        t.app.source_ready(deezer());
        let st = queue(&[1, 2], 0);
        t.app.menu_pick(&ctx, Pick::Player(GlobalKey::Next), Some(&st));
        assert!(t.sent().iter().any(|c| matches!(c, Cmd::Next)));
        t.app.toggle_mini_player(&ctx);
        t.app.menu_pick(&ctx, Pick::Settings, Some(&st));
        assert!(t.app.show_settings && t.app.mini_player.is_none(), "in the full window");
        t.app.menu_pick(&ctx, Pick::Settings, Some(&st));
        assert!(!t.app.show_settings, "⌘, closes them again");
    }
}
