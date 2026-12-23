//! Screens and panels, each an `impl App` block drawing one part of the window.

mod account_menu;
mod alarm_settings;
mod artist;
mod artists;
mod channel;
mod collection;
mod content;
mod crate_view;
mod home;
mod login;
mod lyrics;
mod mini_player;
mod output_picker;
mod play_history;
mod player_bar;
mod playlists;
mod profile_picker;
mod queue;
mod radio;
mod results;
mod settings;
mod sidebar;
mod sleep_timer;
mod stage;
mod sync_settings;

pub use alarm_settings::AlarmChange;
pub use crate_view::{Crates, Filter};
pub use lyrics::LyricsState;
pub use play_history::HistoryView;
pub use player_bar::speed_label;
pub use settings::{Section, reveal_log};
pub use sleep_timer::SleepChoice;
pub use stage::{Stage, Waiting};
pub use sync_settings::Export;
