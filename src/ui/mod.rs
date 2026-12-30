//! egui front-end. Reactive: nothing is redrawn unless there is input, a background
//! task finishes, or a track is playing (twice a second for the progress bar).
//!
//! - [`app`]: state, lifecycle and panel layout
//! - [`action`]: what the listener did, applied in one place after each frame
//! - [`views`]: one module per screen or panel
//! - [`widgets`]: reusable painted components
//! - [`style`]: colours, type scale, metrics, icons
//! - [`now_playing`]: media keys and the OS "Now Playing" widget; [`notify`]: a
//!   notification for each new track while dust is in the background; [`taskbar`]:
//!   previous, play/pause and next under the window's taskbar thumbnail (Windows)
//! - [`menu_bar`]: the menus at the top of the screen (macOS)
//! - [`appkit`]: what dust asks of macOS itself; [`opened`]: files and links opened
//!   with dust (macOS)
//! - [`updates`]: background update checks and installs
//! - [`sources`]: the logged-in music sources: connecting, switching, the account menu's rows
//! - [`library`]: the source's playlists, likes and lists; [`browse`]: the page on screen
//! - [`selection`]: the rows picked in the track list on screen
//! - [`plays`]: the play history, kept on this computer
//! - [`episodes`]: where podcast episodes were left, to start there next time
//! - [`crate_store`]: the Crate, things to check out later; [`sync`]: where it and
//!   the play history are kept, synced through a folder, backed up daily
//! - [`release_watch`]: new releases from the artists followed and listened to
//! - [`palette`]: the command palette (⌘K)
//! - [`playlist_file`]: lists saved as CSV or M3U; [`import`]: playlists read from files
//! - [`load`]: background loads, each keeping its result or error
//! - [`toasts`]: short messages in the corner about things that happened off the page
//! - [`state`], [`format`], [`files`], [`covers`]: supporting pieces

mod action;
pub(crate) mod alarm;
mod app;
mod appkit;
mod bans;
mod browse;
mod covers;
mod crate_store;
mod episodes;
mod files;
mod format;
mod genres;
mod global_keys;
mod history;
mod import;
mod library;
mod likes;
mod load;
mod local_files;
// The menus are only up on macOS; tested everywhere.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod menu_bar;
mod notify;
mod now_playing;
// Files and links are only opened with dust on macOS; tested everywhere.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod opened;
mod palette;
mod playlist_edit;
mod playlist_file;
mod plays;
mod radio;
mod radio_song;
mod release_watch;
mod remote;
mod scrobbling;
mod selection;
#[cfg(windows)]
pub(crate) mod setup;
mod shortcuts;
mod sources;
mod state;
mod style;
pub(crate) mod switches;
mod sync;
// The glyphs and button states are only drawn on Windows; tested everywhere.
#[cfg_attr(not(windows), allow(dead_code))]
mod taskbar;
mod titlebar;
mod toasts;
mod tray;
mod updates;
mod views;
mod widgets;
mod window;

use app::App;
use eframe::egui;
use style::metrics;
/// The theme preference, kept in [`crate::settings::Prefs`].
pub use style::palette::accent_css;
pub use style::{Accent, Appearance};

/// Open the main window and run the app until it closes.
pub fn run() -> eframe::Result {
    crate::log::to_file();
    log_info!("dust {} starting ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    // As an app on macOS, dust has its icon from there, sharp at every size. An empty
    // one leaves it be; a bare binary has none.
    let icon = if cfg!(target_os = "macos") && notify::available() { egui::IconData::default() } else { crate::icon::window_icon() };
    let viewport = egui::ViewportBuilder::default()
        .with_title("dust")
        .with_inner_size(metrics::WINDOW_SIZE)
        .with_min_inner_size(metrics::MIN_WINDOW_SIZE)
        .with_icon(std::sync::Arc::new(icon));
    // Content under a transparent title bar, traffic lights floating over the sidebar.
    #[cfg(target_os = "macos")]
    let viewport = viewport.with_fullsize_content_view(true).with_title_shown(false).with_titlebar_shown(false);
    // No system title bar: dust draws its own (`titlebar`).
    let viewport = if titlebar::OWN { viewport.with_decorations(false) } else { viewport };
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    appkit::accept_opened();
    eframe::run_native("dust", options, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
