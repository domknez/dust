#![cfg_attr(windows, windows_subsystem = "windows")]
// Fixed-size chunk loops read clearer than as_chunks here.
#![allow(clippy::chunks_exact_to_as_chunks)]

//! dust — a free and open source, lightweight Deezer (and Navidrome) client with
//! AirPlay output.

#[macro_use]
mod log;
mod atomic_file;
mod cli;
mod clock;
mod credentials;
mod db;
mod deezer;
mod http;
mod icon;
#[cfg(windows)]
mod install;
mod local;
#[cfg(feature = "login-window")]
mod login;
mod media;
mod model;
mod musicbrainz;
mod output;
mod player;
mod radio;
mod remote;
mod scrobble;
mod settings;
mod source;
mod subsonic;
mod ui;
mod update;
mod uuid;

fn main() -> eframe::Result {
    log::install_panic_hook();
    #[cfg(windows)]
    if install::INSTALLER {
        return ui::setup::install();
    }
    match cli::Command::parse(std::env::args().skip(1)) {
        Some(command) => {
            command.run();
            Ok(())
        }
        None => ui::run(),
    }
}
