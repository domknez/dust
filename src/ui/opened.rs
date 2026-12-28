//! Playlist files opened with dust and `dust://` links followed (macOS): a file
//! is imported, a link shows what it points at.
//!
//! A `dust://` link is one the source in use knows, with `dust` in place of
//! `https`: `dust://www.deezer.com/album/302127`. It only shows a page: any web
//! page can offer one, so none plays or changes anything.

use super::action::Action;
use super::app::App;
use super::appkit;
use eframe::egui;
use std::path::PathBuf;

/// Something the system asked dust to open.
#[derive(Debug, PartialEq)]
pub enum Opened {
    File(PathBuf),
    Link(String),
}

impl App {
    /// Open what the system asked for, one thing at a time: the next waits for the
    /// login, and for an import under way to be done with.
    pub(super) fn opened_tick(&mut self, ctx: &egui::Context) {
        if self.can_import()
            && !self.login.choosing
            && let Some(opened) = appkit::next_opened()
        {
            self.open(ctx, opened);
            ctx.request_repaint();
        }
    }

    fn open(&mut self, ctx: &egui::Context, opened: Opened) {
        let Some(client) = &self.client else { return };
        let link = match opened {
            Opened::File(path) => {
                self.show_full_window(ctx);
                self.update(ctx, Action::ShowSettings(false));
                return self.import_file(&path);
            }
            Opened::Link(url) => web_link(&url).filter(|link| client.is_link(link)),
        };
        let source = client.id().name;
        self.show_full_window(ctx);
        match link {
            Some(link) => {
                self.update(ctx, Action::ShowSettings(false));
                self.update(ctx, Action::SearchFor(link));
            }
            None => self.toasts.error(ctx, format!("That link doesn't lead anywhere on {source}")),
        }
    }
}

/// The web link a `dust://` one stands for.
fn web_link(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    scheme.eq_ignore_ascii_case("dust").then(|| format!("https://{rest}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::testing::{TestApp, deezer, navidrome};
    use crate::ui::state::View;

    fn follow(t: &mut TestApp, url: &str) {
        t.app.open(&t.ctx, Opened::Link(url.into()));
    }

    #[test]
    fn a_link_shows_what_it_points_at() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        t.app.show_settings = true;
        follow(&mut t, "dust://www.deezer.com/album/302127");
        assert!(t.app.browse.view == View::Search && t.app.browse.link_load.is_loading());
        assert!(!t.app.show_settings, "nothing in front of it");
        assert!(t.sent().iter().all(|c| !matches!(c, crate::player::Cmd::Play(..))), "a web page can't make dust play");
    }

    #[test]
    fn other_links_go_nowhere() {
        for (source, url) in [
            (deezer(), "dust://example.com/album/302127"),
            (deezer(), "https://www.deezer.com/album/302127"),
            (deezer(), "dust:"),
            (navidrome(), "dust://www.deezer.com/album/302127"),
        ] {
            let mut t = TestApp::new("");
            t.app.source_ready(source);
            follow(&mut t, url);
            assert!(t.app.browse.view != View::Search && !t.app.browse.link_load.is_loading(), "{url}");
        }
    }

    #[test]
    fn a_file_is_imported() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        assert!(t.app.can_import());
        t.app.open(&t.ctx, Opened::File("/nowhere/list.m3u".into()));
        assert!(!t.app.can_import(), "the import is open: another file waits");
    }
}
