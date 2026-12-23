//! The Radio page's state and what it does: the favourite stations, the lists
//! from the directory (the most played, a genre's, a country's, a search's) and
//! playing a station. Kept apart from the source's library, so switching sources
//! keeps it.

use super::app::App;
use super::load::Load;
use crate::model::{Error, Track};
use crate::player::Cmd;
use crate::radio::{Favourites, browser};
use eframe::egui;

/// The page's tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioTab {
    Favourites,
    Popular,
    Genres,
    Countries,
    /// What a search found.
    Found,
}

pub enum RadioAction {
    Tab(RadioTab),
    Search(String),
    Genre(String),
    /// A two-letter country code.
    Country(String),
    Play(Track),
    Favourite(Track, bool),
    /// List only stations of at least this many kbps (0: all).
    MinBitrate(u16),
}

pub struct RadioState {
    pub favourites: Favourites,
    pub tab: RadioTab,
    /// The search field's text.
    pub query: String,
    pub genre: Option<String>,
    pub country: Option<String>,
    /// What's typed in the country and genre pickers to narrow them.
    pub country_filter: String,
    pub genre_filter: String,
    /// The list shown (not for Favourites), and what it lists.
    pub list: Load<Vec<Track>>,
    pub listed: Option<browser::Search>,
    pub genres: Load<Vec<String>>,
    pub countries: Load<Vec<(String, String)>>,
}

impl RadioState {
    pub fn new(favourites: Favourites) -> RadioState {
        let tab = if favourites.stations().is_empty() { RadioTab::Popular } else { RadioTab::Favourites };
        RadioState {
            favourites,
            tab,
            query: String::new(),
            genre: None,
            country: None,
            country_filter: String::new(),
            genre_filter: String::new(),
            list: Load::default(),
            listed: None,
            genres: Load::default(),
            countries: Load::default(),
        }
    }

    /// Take in what arrived.
    pub fn poll(&mut self) {
        self.list.poll();
        self.genres.poll();
        self.countries.poll();
    }
}

fn from_directory<T>(result: Result<T, String>) -> crate::model::Result<T> {
    result.map_err(Error::Other)
}

/// This computer's country (its region setting, e.g. `hr-HR`), to offer first.
pub fn home_country() -> Option<String> {
    sys_locale::get_locales().find_map(|locale| region(&locale))
}

/// The country of a locale (`hr-HR`, `en_GB.UTF-8`, `zh-Hant-TW`); None without one.
fn region(locale: &str) -> Option<String> {
    let tag = locale.split(['.', '@']).next()?;
    tag.split(['_', '-'])
        .skip(1)
        .find(|part| part.len() == 2 && part.chars().all(|c| c.is_ascii_alphabetic()))
        .map(|r| r.to_ascii_uppercase())
}

impl App {
    /// The Radio page was opened: load what its tab shows, if not yet.
    pub(super) fn show_radio(&mut self) {
        self.radio_tab(self.radio.tab);
    }

    fn radio_tab(&mut self, tab: RadioTab) {
        self.radio.tab = tab;
        match tab {
            RadioTab::Favourites | RadioTab::Found => {}
            RadioTab::Popular => self.list_stations(browser::Search::default()),
            RadioTab::Genres => {
                if self.radio.genres.wants_load() {
                    self.radio.genres.start(&self.jobs, || from_directory(browser::tags()));
                }
                if let Some(genre) = self.radio.genre.clone() {
                    self.list_stations(browser::Search { tag: genre, ..Default::default() });
                }
            }
            RadioTab::Countries => {
                if self.radio.countries.wants_load() {
                    self.radio.countries.start(&self.jobs, || from_directory(browser::countries()));
                }
                let country = self.radio.country.clone().or_else(home_country);
                if let Some(country) = country {
                    self.radio.country = Some(country.clone());
                    self.list_stations(browser::Search { country, ..Default::default() });
                }
            }
        }
    }

    /// Show the stations `search` finds, at the bitrate asked for (unless they're
    /// what's shown, or on their way).
    fn list_stations(&mut self, mut search: browser::Search) {
        search.min_bitrate = self.prefs.radio_min_bitrate;
        let shown = self.radio.listed.as_ref() == Some(&search) && (self.radio.list.is_loading() || self.radio.list.ready().is_some());
        if shown {
            return;
        }
        self.radio.listed = Some(search.clone());
        self.radio.list.start(&self.jobs, move || from_directory(browser::stations(&search)));
    }

    pub(super) fn radio_action(&mut self, ctx: &egui::Context, action: RadioAction) {
        match action {
            RadioAction::Tab(tab) => self.radio_tab(tab),
            RadioAction::Search(query) => {
                let name = query.trim().to_string();
                if name.is_empty() {
                    return;
                }
                self.radio.tab = RadioTab::Found;
                self.list_stations(browser::Search { name, ..Default::default() });
            }
            RadioAction::Genre(genre) => {
                self.radio.genre = Some(genre.clone());
                self.list_stations(browser::Search { tag: genre, ..Default::default() });
            }
            RadioAction::Country(country) => {
                self.radio.country = Some(country.clone());
                self.list_stations(browser::Search { country, ..Default::default() });
            }
            RadioAction::Play(station) => {
                if let Some(uuid) = station.station().map(|s| s.uuid.clone()).filter(|u| !u.is_empty()) {
                    browser::click(&uuid);
                }
                self.player.send(Cmd::Play(vec![station], 0));
            }
            RadioAction::Favourite(station, kept) => {
                if let Err(e) = self.radio.favourites.set(&station, kept) {
                    self.toasts.error(ctx, e);
                }
            }
            RadioAction::MinBitrate(kbps) => {
                self.prefs.update(|p| p.radio_min_bitrate = kbps);
                // List again what's shown; favourites stay as kept.
                match (self.radio.tab, self.radio.listed.clone()) {
                    (RadioTab::Found, Some(search)) => self.list_stations(search),
                    (tab, _) => self.radio_tab(tab),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_locale_names_its_country() {
        assert_eq!(region("hr-HR").as_deref(), Some("HR"));
        assert_eq!(region("en_GB.UTF-8").as_deref(), Some("GB"));
        assert_eq!(region("zh-Hant-TW").as_deref(), Some("TW"));
        assert_eq!(region("de"), None);
    }

    #[test]
    fn the_first_tab_is_favourites_once_there_are_some() {
        assert_eq!(RadioState::new(Favourites::default()).tab, RadioTab::Popular);
    }
}
