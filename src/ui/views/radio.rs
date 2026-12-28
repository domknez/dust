//! The Radio page: favourite stations, the most played, by genre, by country, and
//! a search, from the Radio Browser directory. A click plays a station; the
//! heart keeps it.

use crate::model::Track;
use crate::player::Status;
use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::radio::{RadioAction, RadioTab};
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, radius, typography as ty};
use crate::ui::widgets::{self, text_left};
use eframe::egui::{self, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};

const ROW: f32 = 58.0;
const LOGO: f32 = 42.0;
const BITRATE_MENU_WIDTH: f32 = 140.0;
const PICKER_WIDTH: f32 = 260.0;
const PICKER_HEIGHT: f32 = 320.0;

impl App {
    pub(in crate::ui) fn radio_page(&mut self, ui: &mut Ui, st: &Status, acts: &mut Actions) {
        self.radio.poll();
        let p = colors();
        text_left(ui.painter(), ui.cursor().min + vec2(0.0, 18.0), "Radio", ty::PAGE_TITLE, p.text, 400.0);
        ui.add_space(52.0);
        self.radio_tabs(ui, acts);
        ui.add_space(14.0);
        match self.radio.tab {
            RadioTab::Genres => self.genre_picker(ui, acts),
            RadioTab::Countries => self.country_picker(ui, acts),
            _ => {}
        }
        let playing = st.track.as_ref().filter(|t| t.is_radio()).map(|t| t.id.clone());
        let (stations, loading, error, empty): (Vec<Track>, bool, Option<String>, &str) = match self.radio.tab {
            RadioTab::Favourites => (
                self.radio.favourites.stations().to_vec(),
                false,
                None,
                "Stations you keep (the heart) show up here. Find them in Popular, Genres, Countries or with the search.",
            ),
            RadioTab::Genres if self.radio.genre.is_none() => (Vec::new(), false, None, "Pick a genre."),
            RadioTab::Countries if self.radio.country.is_none() => (Vec::new(), false, None, "Pick a country."),
            _ => {
                let list = &self.radio.list;
                (list.ready().cloned().unwrap_or_default(), list.is_loading(), list.error().map(str::to_string), "No stations found.")
            }
        };
        if stations.is_empty() {
            widgets::load_state(ui, loading, error.as_deref(), Some(empty));
            return;
        }
        egui::ScrollArea::vertical().id_salt(("radio", self.radio.tab as u8)).auto_shrink([false, false]).show(ui, |ui| {
            for (i, station) in stations.iter().enumerate() {
                let kept = self.radio.favourites.contains(station);
                let on = playing.as_ref() == Some(&station.id);
                station_row(ui, &mut self.covers, i, station, kept, on, acts);
            }
        });
    }

    /// Favourites · Popular · Genres · Countries, and the search field.
    fn radio_tabs(&mut self, ui: &mut Ui, acts: &mut Actions) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (tab, label) in [
                (RadioTab::Favourites, "Favourites"),
                (RadioTab::Popular, "Popular"),
                (RadioTab::Genres, "Genres"),
                (RadioTab::Countries, "Countries"),
            ] {
                if widgets::pill(ui, label, None, self.radio.tab == tab).clicked() {
                    acts.push(Action::Radio(RadioAction::Tab(tab)));
                }
            }
            ui.add_space(12.0);
            self.bitrate_pill(ui, acts);
            ui.add_space(4.0);
            ui.scope(|ui| {
                ui.set_max_width(260.0);
                let (resp, _) = widgets::text_field(ui, &mut self.radio.query, "Find a station", false, None);
                if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    acts.push(Action::Radio(RadioAction::Search(self.radio.query.clone())));
                }
            });
        });
    }

    /// "Any quality" or "320 kbps+": the least bitrate stations are listed by; a
    /// click picks another.
    fn bitrate_pill(&self, ui: &mut Ui, acts: &mut Actions) {
        let kbps = self.prefs.radio_min_bitrate;
        let resp = widgets::pill(ui, &bitrate_label(kbps), Some(Icon::Chevrons), false)
            .on_hover_text("List only stations that stream at least this bitrate (not your favourites)");
        let p = colors();
        egui::Popup::menu(&resp).width(BITRATE_MENU_WIDTH).frame(widgets::popover_frame(ui.ctx())).show(|ui| {
            ui.set_width(BITRATE_MENU_WIDTH);
            for choice in crate::settings::RADIO_BITRATES {
                if widgets::menu_row(ui, None, &bitrate_label(choice), None, choice == kbps, p.text).clicked() {
                    acts.push(Action::Radio(RadioAction::MinBitrate(choice)));
                    ui.close();
                }
            }
        });
    }

    /// The genre picked, as a button; a click opens the genres with the most
    /// stations, with a field to narrow them (or to look for one not listed).
    fn genre_picker(&mut self, ui: &mut Ui, acts: &mut Actions) {
        let Some(genres) = self.radio.genres.ready() else {
            widgets::load_state(ui, self.radio.genres.is_loading(), self.radio.genres.error(), None);
            return;
        };
        let names: Vec<String> = genres.iter().map(|g| genre_label(g)).collect();
        let items: Vec<(&str, &str)> = genres.iter().map(String::as_str).zip(names.iter().map(String::as_str)).collect();
        let label = self.radio.genre.as_deref().map_or_else(|| "Pick a genre".to_string(), genre_label);
        let at = Picker { label: &label, hint: "Find a genre", none: "Not listed: Enter looks for it", free: true };
        if let Some(genre) = list_picker(ui, at, &items, self.radio.genre.as_deref(), &mut self.radio.genre_filter) {
            acts.push(Action::Radio(RadioAction::Genre(genre)));
        }
        ui.add_space(14.0);
    }

    /// The country picked, as a button; a click opens every country (this
    /// computer's first, then by name) with a field to narrow them.
    fn country_picker(&mut self, ui: &mut Ui, acts: &mut Actions) {
        let Some(countries) = self.radio.countries.ready() else {
            widgets::load_state(ui, self.radio.countries.is_loading(), self.radio.countries.error(), None);
            return;
        };
        let home = crate::ui::radio::home_country();
        let items = countries_ordered(countries, home.as_deref());
        let picked = self.radio.country.as_deref();
        let label = picked.and_then(|code| items.iter().find(|(c, _)| *c == code)).map_or("Pick a country", |(_, name)| name);
        let at = Picker { label, hint: "Find a country", none: "No such country", free: false };
        if let Some(code) = list_picker(ui, at, &items, picked, &mut self.radio.country_filter) {
            acts.push(Action::Radio(RadioAction::Country(code)));
        }
        ui.add_space(14.0);
    }
}

/// The countries: `home` first, the rest by name.
fn countries_ordered<'a>(countries: &'a [(String, String)], home: Option<&str>) -> Vec<(&'a str, &'a str)> {
    let mut items: Vec<(&str, &str)> = countries.iter().map(|(code, name)| (code.as_str(), name.as_str())).collect();
    items.sort_by_key(|(code, name)| (Some(*code) != home, name.to_lowercase()));
    items
}

/// The `items` (id, name) whose name has `filter` in it, in their order.
fn narrowed<'a>(items: &[(&'a str, &'a str)], filter: &str) -> Vec<(&'a str, &'a str)> {
    let filter = filter.trim().to_lowercase();
    items.iter().copied().filter(|(_, name)| filter.is_empty() || name.to_lowercase().contains(&filter)).collect()
}

/// A genre as tagged ("classic rock"), as shown ("Classic Rock").
fn genre_label(genre: &str) -> String {
    genre
        .split(' ')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// What a [`list_picker`] says.
struct Picker<'a> {
    /// On its button: what's picked.
    label: &'a str,
    /// In its field.
    hint: &'a str,
    /// When nothing matches what's typed.
    none: &'a str,
    /// Enter takes what's typed when nothing matches.
    free: bool,
}

/// A button showing what's picked; a click opens `items` (id, name) with a field
/// to narrow them by name. Returns the id picked (or, if `free`, what's typed).
fn list_picker(ui: &mut Ui, at: Picker, items: &[(&str, &str)], picked: Option<&str>, filter: &mut String) -> Option<String> {
    let resp = widgets::pill(ui, at.label, Some(Icon::Chevrons), false);
    if resp.clicked() {
        filter.clear();
    }
    let shown = narrowed(items, filter);
    let p = colors();
    let mut chosen = None;
    egui::Popup::menu(&resp)
        .width(PICKER_WIDTH)
        .frame(widgets::popover_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(PICKER_WIDTH);
            let (field, _) = widgets::text_field(ui, filter, at.hint, false, None);
            if resp.clicked() {
                field.request_focus();
            }
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.add_space(6.0);
            if shown.is_empty() {
                ui.label(egui::RichText::new(at.none).color(p.dim));
            }
            if enter {
                let typed = filter.trim().to_lowercase();
                chosen = shown.first().map(|(id, _)| id.to_string()).or_else(|| (at.free && !typed.is_empty()).then_some(typed));
            }
            egui::ScrollArea::vertical().max_height(PICKER_HEIGHT).show(ui, |ui| {
                for (id, name) in &shown {
                    if widgets::menu_row(ui, None, name, None, picked == Some(*id), p.text).clicked() {
                        chosen = Some(id.to_string());
                    }
                }
            });
            if chosen.is_some() {
                ui.close();
            }
        });
    chosen
}

fn bitrate_label(kbps: u16) -> String {
    if kbps == 0 { "Any quality".into() } else { format!("{kbps} kbps+") }
}

/// A station: its logo, name and what it plays (genres · country · codec and
/// bitrate), and a heart to keep it. A click plays it; a right-click offers its
/// site too.
fn station_row(
    ui: &mut Ui,
    covers: &mut crate::ui::covers::Covers,
    i: usize,
    station: &Track,
    kept: bool,
    playing: bool,
    acts: &mut Actions,
) {
    let p = colors();
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    widgets::choice_named(&resp, &station.title, playing);
    if resp.hovered() || playing {
        ui.painter().rect_filled(rect, CornerRadius::same(radius::CONTROL), p.surface);
    }
    let logo = Rect::from_min_size(pos2(rect.left() + 8.0, rect.center().y - LOGO / 2.0), Vec2::splat(LOGO));
    ui.painter().rect_filled(logo, CornerRadius::same(radius::CONTROL), p.line);
    icons::paint(ui.painter(), Rect::from_center_size(logo.center(), Vec2::splat(18.0)), Icon::Streaming, p.dim);
    widgets::cover(ui, covers, station.art.as_ref(), 96, logo, radius::CONTROL);
    let x = logo.right() + 14.0;
    let width = (rect.right() - 60.0 - x).max(40.0);
    let name_color = if playing { p.accent } else { p.text };
    text_left(ui.painter(), pos2(x, rect.center().y - 10.0), &station.title, ty::BODY, name_color, width);
    let s = station.station();
    let mut about = vec![station.artist.clone()];
    if let Some(s) = s.filter(|s| !s.codec.is_empty()) {
        about.push(if s.bitrate > 0 { format!("{} {}", s.codec, s.bitrate) } else { s.codec.clone() });
    }
    let about: Vec<String> = about.into_iter().filter(|a| !a.is_empty()).collect();
    text_left(ui.painter(), pos2(x, rect.center().y + 10.0), &about.join(" · "), ty::META, p.dim, width);
    if widgets::heart_at(ui, pos2(rect.right() - 28.0, rect.center().y), ("radio", i), kept, 16.0)
        .on_hover_text(if kept { "Remove from favourites" } else { "Add to favourites" })
        .clicked()
    {
        acts.push(Action::Radio(RadioAction::Favourite(station.clone(), !kept)));
    } else if resp.clicked() {
        acts.push(Action::Radio(RadioAction::Play(station.clone())));
    }
    let homepage = s.map(|s| s.homepage.clone()).filter(|h| h.starts_with("http"));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).context_menu(|ui| {
        if ui.button("Play").clicked() {
            acts.push(Action::Radio(RadioAction::Play(station.clone())));
            ui.close();
        }
        let label = if kept { "Remove from favourites" } else { "Add to favourites" };
        if ui.button(label).clicked() {
            acts.push(Action::Radio(RadioAction::Favourite(station.clone(), !kept)));
            ui.close();
        }
        if let Some(homepage) = &homepage
            && ui.button("Open the station's site").clicked()
        {
            ui.ctx().open_url(egui::OpenUrl::new_tab(homepage));
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countries_are_offered_home_first_then_by_name() {
        let countries: Vec<(String, String)> =
            [("US", "United States"), ("HR", "Croatia"), ("DE", "Germany"), ("AT", "Austria")].map(|(c, n)| (c.into(), n.into())).to_vec();
        let codes = |items: Vec<(&str, &str)>| items.into_iter().map(|(c, _)| c.to_string()).collect::<Vec<_>>();
        assert_eq!(codes(countries_ordered(&countries, Some("HR"))), ["HR", "AT", "DE", "US"]);
        assert_eq!(codes(countries_ordered(&countries, None)), ["AT", "HR", "DE", "US"]);
        assert_eq!(codes(narrowed(&countries_ordered(&countries, Some("HR")), " ger")), ["DE"], "narrowed by what's typed, any case");
    }

    #[test]
    fn genres_are_shown_capitalised() {
        assert_eq!(genre_label("classic rock"), "Classic Rock");
        assert_eq!(genre_label("80s"), "80s");
        assert_eq!(genre_label("drum and bass"), "Drum And Bass");
    }
}
