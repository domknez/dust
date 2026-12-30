//! The [`App`]: UI state, its lifecycle (login, background loads, settings) and the
//! top-level panel layout. Screens are drawn by the modules in `views/`.

use super::action::{Action, Actions};
use super::browse::Browse;
use super::covers::Covers;
use super::crate_store::Crate;
use super::global_keys::GlobalKeys;
use super::history::Visit;
use super::library::Library;
use super::load::{Jobs, Load};
use super::now_playing::NowPlaying;
use super::plays::{Play, Plays};
use super::sources::{Login, Sources};
use super::state::{ArtistView, Coll, CollSource, PlayMode, View, playable, playable_from};
use super::style::{self, Appearance, colors, metrics};
use super::sync::{Log, SyncDir, SyncState};
use super::taskbar::Taskbar;
use super::toasts::Toasts;
use super::tray::Tray;
use super::updates::Updates;
use crate::credentials;
use crate::db::Db;
use crate::deezer::{self, Deezer};
use crate::model::{Error, Link, Quality, Track};
use crate::output::airplay::Discovery;
use crate::output::airplay::dacp::{self, Remote};
use crate::player::saved::QueueFiles;
use crate::player::{Cmd, Flow, Output, PlayerHandle, Repeat, Status};
use crate::settings::Prefs;
use crate::settings::UI_SCALES;
use crate::source::Shared;
use eframe::egui::{self, Key, Margin, Ui};

/// What the panel on the right shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidePanel {
    /// The queue: now playing and up next.
    Queue,
    /// The tracks heard, newest first.
    History,
    /// Saving to the Crate and what's new in it.
    Crate,
}

impl App {
    /// Open the panel on the right at the tab used last, or close it.
    pub(super) fn toggle_side_panel(&mut self) {
        self.side_panel = match self.side_panel {
            Some(_) => None,
            None => Some(self.side_tab),
        };
    }

    /// Show `panel` on the right (None closes it).
    pub(super) fn show_side_panel(&mut self, panel: Option<SidePanel>) {
        if let Some(panel) = panel {
            self.side_tab = panel;
        }
        self.side_panel = panel;
    }

    /// The lyrics page, or back to the page before it if it's showing.
    pub(super) fn toggle_lyrics(&mut self) {
        if self.browse.view != View::Lyrics {
            self.lyrics.reopened();
            self.open_view(View::Lyrics);
        } else if self.browse.history.can_go_back() {
            self.go_back();
        } else {
            self.open_view(View::Home);
        }
    }

    /// Look for AirPlay speakers in the background.
    pub(super) fn start_discovery(&mut self, ctx: &egui::Context) {
        let repaint = ctx.clone();
        self.discovery =
            Discovery::start(move || repaint.request_repaint()).inspect_err(|e| log_warn!("AirPlay discovery unavailable: {e}")).ok();
    }

    /// Keep the tracks the player heard since the last frame (none, with the
    /// history turned off).
    pub(super) fn record_plays(&mut self) {
        let played = self.player.take_played();
        // Scrobbled whether or not the history keeps them.
        self.scrobble_played(&played);
        if !self.prefs.history_on {
            return;
        }
        let any = !played.is_empty();
        for played in played {
            self.plays.record(Play::new(played));
        }
        if any {
            self.send_heard();
        }
    }

    /// What the local data of the source in use is kept under (see
    /// [`Source::data_key`](crate::source::Source::data_key)); "" before any login.
    pub(super) fn data_key(&self) -> &str {
        self.client.as_ref().map_or("", |c| c.data_key())
    }

    /// Tell the player the play history of the source in use: shuffle favours
    /// what wasn't heard for a while. Nothing with the history off.
    pub(super) fn send_heard(&self) {
        let heard = self.prefs.history_on.then(|| std::sync::Arc::new(self.plays.last_heard(self.data_key())));
        self.player.send(Cmd::Heard(heard));
    }
}

/// Field visibility is `pub(super)`: the views in `ui::views` read the state and
/// report what the listener did as [actions](super::action); nothing outside `ui`
/// sees it.
pub struct App {
    pub(super) player: PlayerHandle,
    /// Where background loads run.
    pub(super) jobs: Jobs,
    /// Where each source's queue is saved between runs.
    pub(super) queues: QueueFiles,
    /// `dust.db`: the play history, the local library and local likes.
    pub(super) db: Db,
    /// The music source in use.
    pub(super) client: Option<Shared>,
    /// The logged-in sources.
    pub(super) sources: Sources,
    /// The login screen's state and a Deezer login on its way.
    pub(super) login: Login,

    // Content
    /// The source's playlists, likes and other lists.
    pub(super) library: Library,
    /// The page on screen and its content.
    pub(super) browse: Browse,

    // Interaction
    /// What the sleep timer was last set to (for its ring and lit choice).
    pub(super) sleep_choice: Option<super::views::SleepChoice>,
    /// The panel open on the right, if any.
    pub(super) side_panel: Option<SidePanel>,
    /// Its tab shown last, which it opens at.
    pub(super) side_tab: SidePanel,
    /// Every track heard, kept on this computer.
    pub(super) plays: Plays,
    /// Things to check out later, kept on this computer, and what's being done
    /// with them.
    pub(super) crates: super::views::Crates,
    pub(super) history_view: super::views::HistoryView,
    /// New releases looked for, of the source in use.
    pub(super) releases: super::release_watch::Watch,
    /// Where podcast episodes were left.
    pub(super) episodes: super::episodes::Episodes,
    /// The Radio page: favourite stations and the directory's lists.
    pub(super) radio: super::radio::RadioState,
    /// The song the station playing names, as the source's track.
    pub(super) radio_song: super::radio_song::RadioSong,
    pub(super) alarm: super::alarm::AlarmState,
    /// Last.fm and ListenBrainz: who's signed in, and the scrobbler.
    pub(super) scrobbling: super::scrobbling::Scrobbling,
    /// A playlist being imported from a file.
    pub(super) importing: super::import::Importing,
    /// The command palette, while it's open.
    pub(super) palette: Option<super::palette::Palette>,
    /// The player's state `logic` read, for the frame drawn right after it.
    status: Option<Status>,
    /// Syncing the Crate and history through a folder, and their daily backup.
    pub(super) sync: SyncState,
    /// The Settings window is open.
    pub(super) show_settings: bool,
    pub(super) settings_section: super::views::Section,
    pub(super) lyrics: super::views::LyricsState,
    /// Artists' genres, for their pages.
    pub(super) genres: super::genres::ArtistGenres,
    /// Queue row being dragged (index into the queue).
    pub(super) queue_drag: Option<usize>,
    pub(super) seek_drag: Option<f32>,
    pub(super) volume_drag: Option<f32>,
    pub(super) unmuted_volume: f32,
    /// In mini player mode: the full window's size, restored on the way back.
    pub(super) mini_player: Option<egui::Vec2>,
    /// The full-screen player, while it shows.
    pub(super) stage: Option<super::views::Stage>,
    /// The mini player was asked for on the stage: it comes once the window is out
    /// of full screen (see [`App::stage_shortcut`]).
    pub(super) mini_player_after_stage: Option<super::views::Waiting>,

    // Settings
    /// Saved preferences (quality, theme, the sidebar's playlist list, the last
    /// volume written...); change them with [`Prefs::update`].
    pub(super) prefs: Prefs,
    /// Speaker (by name) to reselect once discovery finds it.
    pub(super) restore_output: Option<String>,

    // Services (the optional ones may be unavailable, and tests go without)
    pub(super) discovery: Option<Discovery>,
    pub(super) covers: Covers,
    pub(super) logo: egui::TextureHandle,
    remote_control: Option<dacp::Server>,
    /// The phone remote, while it's on.
    pub(super) remote: Option<super::remote::RemoteState>,
    now_playing: Option<NowPlaying>,
    taskbar: Option<Taskbar>,
    pub(super) menu_bar: Option<super::menu_bar::MenuBar>,
    /// dust was told to quit, not only to close its window.
    pub(super) quitting: bool,
    /// Where the window was last saved to be.
    pub(super) place: Option<egui::Rect>,
    /// Global shortcuts while they're on, or why they couldn't be.
    pub(super) global_keys: Option<GlobalKeys>,
    pub(super) global_keys_error: Option<String>,
    /// The menu bar (tray) icon while it's on, or why it couldn't be.
    pub(super) tray: Option<Tray>,
    pub(super) tray_error: Option<String>,
    /// The track last told in a notification.
    track_notices: super::notify::TrackNotices,
    pub(super) updates: Updates,
    /// What just happened away from the page on screen (a playlist changed, a like
    /// that didn't go through).
    pub(super) toasts: Toasts,
    /// When a whole list was last added to the queue (for the button's confirmation).
    pub(super) queued_flash: Option<std::time::Instant>,
    /// What the saved queue file last reflected (queue version, index, Flow);
    /// None until the saved queue was offered to the player after login, so the
    /// empty startup queue never overwrites it.
    pub(super) queue_saved: Option<(u64, usize, Option<Flow>)>,
    /// A restore was sent and the player hasn't shown the queue yet.
    pub(super) restore_pending: bool,
}

impl App {
    /// The app as it starts: the player, background threads, speaker discovery,
    /// remote control, media keys, and the stored logins.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let prefs = Prefs::load();
        super::appkit::restore_place();
        super::appkit::wake_for_opened(ctx);
        style::install_fonts(ctx);
        style::apply(ctx, prefs.theme.is_dark(ctx), prefs.accent);
        ctx.set_zoom_factor(prefs.ui_scale);
        crate::update::clean_up();
        #[cfg(windows)]
        crate::install::keep_version();

        let player = PlayerHandle::spawn(ctx.clone(), prefs.volume);
        let mut app = Self::with(ctx, prefs, player, Jobs::threads(ctx), QueueFiles::in_settings_dir());
        if app.queues.dir().is_some() && !app.db.kept() {
            app.toasts.error(ctx, "dust can't use its database (see the log): history and likes are kept only until it quits");
        }
        if app.prefs.airplay {
            app.start_discovery(ctx);
        }
        app.remote_control = start_remote_control(app.player.clone());
        app.apply_remote(ctx);
        app.now_playing = NowPlaying::start(cc, app.player.clone());
        app.taskbar = Taskbar::start(cc, app.player.clone());
        super::titlebar::start(cc);
        app.apply_global_keys(ctx);
        // Before the tray icon, whose menu passes on this one's clicks.
        app.menu_bar = super::menu_bar::MenuBar::start(ctx);
        app.apply_tray(ctx);
        super::notify::probe();
        if app.prefs.notify_tracks {
            let ctx = cc.egui_ctx.clone();
            super::notify::ask(move || ctx.request_repaint());
        }
        app.start_scrobbling();
        app.start_sources();
        app
    }

    /// The app's state around `player`, with nothing started: background work goes
    /// to `jobs` and queues are saved to `queues`. Tests build the app this way.
    pub(super) fn with(ctx: &egui::Context, prefs: Prefs, player: PlayerHandle, jobs: Jobs, queues: QueueFiles) -> Self {
        player.send(Cmd::Shuffle(prefs.shuffle));
        player.send(Cmd::Repeat(prefs.repeat));
        player.send(Cmd::Crossfade(f32::from(prefs.crossfade)));
        player.send(Cmd::EvenLoudness(prefs.even_loudness));
        player.send(Cmd::Eq(prefs.eq_on.then_some(prefs.eq)));
        player.send(Cmd::Speed(prefs.podcast_speed));
        let sync_dir = prefs.sync_folder.as_ref().filter(|_| !prefs.device.is_empty()).map(|f| SyncDir::new(f, &prefs.device));
        let db = queues.dir().map_or_else(Db::memory, Db::open);
        if let Some(dir) = queues.dir() {
            super::plays::import_old(&db, dir);
            crate::local::import_old(&db, dir);
        }
        let plays = Plays::load(db.clone(), Log::new("history", queues.dir(), sync_dir.as_ref()));
        let store = Crate::load(Log::new("crate", queues.dir(), sync_dir.as_ref()));
        let episodes = super::episodes::Episodes::load(queues.dir().map(std::path::Path::to_path_buf));
        let radio = super::radio::RadioState::new(crate::radio::Favourites::load(queues.dir().map(std::path::Path::to_path_buf)));
        let starts = episodes.starts();
        if !starts.is_empty() {
            player.send(Cmd::EpisodeStarts(std::sync::Arc::new(starts)));
        }
        Self {
            player,
            jobs,
            queues,
            db,
            client: None,
            sources: Sources::new(),
            login: Login::default(),
            library: Library::default(),
            browse: Browse::default(),
            sleep_choice: None,
            side_panel: None,
            side_tab: SidePanel::Queue,
            plays,
            crates: super::views::Crates::new(store),
            history_view: Default::default(),
            releases: Default::default(),
            episodes,
            radio,
            radio_song: Default::default(),
            alarm: Default::default(),
            scrobbling: super::scrobbling::Scrobbling::off(),
            importing: Default::default(),
            palette: None,
            status: None,
            sync: SyncState::new(sync_dir),
            show_settings: false,
            settings_section: Default::default(),
            lyrics: Default::default(),
            genres: Default::default(),
            queue_drag: None,
            seek_drag: None,
            volume_drag: None,
            unmuted_volume: prefs.volume,
            mini_player: None,
            stage: None,
            mini_player_after_stage: None,
            restore_output: prefs.output.clone(),
            updates: Updates::new(prefs.auto_update),
            prefs,
            discovery: None,
            covers: Covers::new(ctx),
            logo: crate::icon::logo_texture(ctx),
            remote_control: None,
            remote: None,
            now_playing: None,
            taskbar: None,
            menu_bar: None,
            quitting: false,
            place: None,
            global_keys: None,
            global_keys_error: None,
            tray: None,
            tray_error: None,
            track_notices: Default::default(),
            toasts: Toasts::default(),
            queued_flash: None,
            queue_saved: None,
            restore_pending: false,
        }
    }

    // ------------------------------------------------------------ session

    pub(super) fn log_in_with(&mut self, arl: String) {
        self.login.error = None;
        self.login.remember = true;
        self.login.task.start(&self.jobs, move || Deezer::login_as(&arl, None));
    }

    #[cfg(feature = "login-window")]
    pub(super) fn log_in_with_browser(&mut self) {
        self.login.error = None;
        self.login.remember = true;
        self.login.task.start(&self.jobs, || Deezer::login_as(&crate::login::obtain_arl().map_err(Error::Other)?, None));
    }

    pub(super) fn on_logged_in(&mut self, ctx: &egui::Context, client: Deezer) {
        let remember = std::mem::take(&mut self.login.remember);
        // A member picked in the profile picker (a new login only opens it).
        let picked = std::mem::take(&mut self.login.choosing);
        self.login.arl.clear();
        if client.profile_unconfirmed() {
            const NOT_CONFIRMED: &str = "Couldn't switch to that profile: Deezer didn't confirm it.";
            if picked && self.client.as_ref().is_some_and(|c| c.id() == deezer::ID) {
                // The member listening so far stays, and so does the stored pick.
                self.login.error = Some(NOT_CONFIRMED.into());
                self.login.choosing = true;
                return;
            }
            self.toasts.error(ctx, format!("{NOT_CONFIRMED} Using the plan owner's account."));
        } else if remember && let Err(e) = credentials::save_with_profile(deezer::ID, client.arl(), client.profile()) {
            self.toasts.error(ctx, format!("Logged in, but dust can't remember it for next time: {e}"));
        }
        let several = client.profiles().len() > 1;
        self.login.family = several.then(|| client.clone());
        // A new login to a family plan asks who is listening; it's the owner until a
        // pick (or if the picker is closed).
        self.login.choosing = several && remember && !picked && client.profile().is_none();
        self.source_ready(std::sync::Arc::new(client));
    }

    /// Deezer stopped answering as the family member in use: back to the plan's
    /// owner (what came back for the member is dropped), rather than act as the owner
    /// in the member's name. The stored pick stays, to be tried at the next start.
    pub(super) fn profile_lost(&mut self, ctx: &egui::Context) {
        let Some(family) = self.login.family.clone() else { return };
        self.toasts.error(ctx, format!("{} Back on the plan owner's account.", Error::ProfileLost));
        let arl = family.arl().to_string();
        self.login.remember = false;
        self.login.task.start(&self.jobs, move || Deezer::login_as(&arl, None));
    }

    /// The profile picker's choice: log in again as that family member.
    pub(super) fn pick_profile(&mut self, id: u64) {
        let Some(family) = self.login.family.clone() else { return };
        if self.client.as_ref().is_some_and(|c| c.id() == deezer::ID) && family.user_id() == id {
            self.login.choosing = false;
            return;
        }
        let arl = family.arl().to_string();
        self.login.error = None;
        self.login.remember = true;
        self.login.task.start(&self.jobs, move || Deezer::login_as(&arl, Some(id)));
    }

    /// The picker closed: whoever was listening stays (the owner, after a new
    /// login), and a pick still on its way is dropped.
    pub(super) fn cancel_profile_picker(&mut self) {
        self.login.choosing = false;
        self.login.error = None;
        if self.login.task.is_loading() {
            self.login.task = Load::Idle;
            self.login.remember = false;
        }
    }

    /// "Switch profile…" in the account menu.
    pub(super) fn choose_profile(&mut self) {
        self.login.error = None;
        self.login.choosing = self.login.family.is_some();
    }

    // ------------------------------------------------------------ navigation

    /// The Search page as the sidebar opens it: empty, with nothing from the page
    /// before (its list, a load or error); the query field is in the main area.
    pub(super) fn open_search(&mut self) {
        let current = self.current_visit();
        self.browse.history.leave(current, &Visit { view: View::Search, query: String::new() });
        self.browse.view = View::Search;
        self.browse.clear_list();
        self.browse.searched.clear();
    }

    /// Go to `view`, remembering the current page for Back.
    pub(super) fn open_view(&mut self, view: View) {
        let query = if view == View::Search { self.browse.search.trim().to_string() } else { String::new() };
        let current = self.current_visit();
        self.browse.history.leave(current, &Visit { view: view.clone(), query });
        self.show_view(view);
    }

    /// Switch the main area to `view`, loading its content in the background.
    pub(super) fn show_view(&mut self, view: View) {
        let Some(client) = self.client.clone() else { return };
        self.browse.view = view.clone();
        let library = &mut self.library;
        match &view {
            // Cached lists: loaded the first time they're shown (or after a reset).
            View::Home if library.home.wants_load() => library.home.start(&self.jobs, move || client.home()),
            View::Albums if library.favorite_albums.wants_load() => {
                library.favorite_albums.start(&self.jobs, move || client.favorite_albums())
            }
            View::Podcasts if library.favorite_shows.wants_load() => {
                library.favorite_shows.start(&self.jobs, move || client.favorite_shows())
            }
            View::Artists if library.followed.wants_load() => library.followed.start(&self.jobs, move || client.favorite_artists()),
            View::Radio => self.show_radio(),
            View::Home | View::Albums | View::Podcasts | View::Artists | View::Lyrics | View::Crate | View::Results(_) => {}
            View::Artist(artist) => {
                let id = artist.id.clone();
                self.browse.artist_page.start(&self.jobs, move || client.artist(&id));
            }
            View::Channel(channel) => {
                let id = channel.id.clone();
                self.browse.channel.start(&self.jobs, move || client.page(&id));
            }
            View::Playlists | View::Search | View::Loved | View::Collection(_) => self.load_list(client, view),
        }
    }

    /// A page with a track list: empty it and load the new one.
    fn load_list(&mut self, client: Shared, view: View) {
        // A collection's tracks; an album's page says more (year, label, ...).
        type Tracks = Box<dyn FnOnce() -> crate::model::Result<(Vec<Track>, Option<crate::model::AlbumInfo>)> + Send>;
        let collection: Option<Tracks> = match &view {
            View::Collection(coll) => Some(match &coll.source {
                CollSource::Album(id) => {
                    let (client, id) = (client.clone(), id.clone());
                    Box::new(move || client.album_page(&id).map(|(tracks, info)| (tracks, Some(info))))
                }
                source => {
                    let fetch = source.clone().fetcher(client.clone(), self.library.bans.banned.clone());
                    Box::new(move || fetch().map(|tracks| (tracks, None)))
                }
            }),
            _ => None,
        };
        let browse = &mut self.browse;
        browse.clear_list();
        match view {
            View::Home
            | View::Playlists
            | View::Artists
            | View::Albums
            | View::Podcasts
            | View::Artist(_)
            | View::Channel(_)
            | View::Lyrics
            | View::Crate
            | View::Radio
            | View::Results(_) => {}
            View::Search if browse.search.trim().is_empty() => {}
            // A pasted link to the source opens what it points at instead of searching.
            View::Search if client.is_link(&browse.search) => {
                let link = browse.search.trim().to_string();
                browse.searched.clear();
                browse.link_load.start(&self.jobs, move || client.resolve_link(&link));
            }
            View::Search => {
                let query = browse.search.trim().to_string();
                browse.searched = query.clone();
                browse.search_load.start(&self.jobs, move || client.search(&query));
            }
            View::Loved => browse.tracks_load.start(&self.jobs, move || client.loved().map(|t| (t, None))),
            View::Collection(_) => {
                if let Some(tracks) = collection {
                    browse.tracks_load.start(&self.jobs, tracks);
                }
            }
        }
    }

    fn open_link(&mut self, link: Link) {
        self.browse.search.clear();
        match link {
            Link::Album { id, title, artist, picture } => {
                self.open_collection(Coll { source: CollSource::Album(id), kind: "ALBUM", title, subtitle: artist, picture });
            }
            Link::Artist { id } => self.open_artist(ArtistView { id, name: String::new(), picture: None }),
            Link::Playlist { id, title, picture } => {
                self.open_collection(Coll { source: CollSource::Playlist(id), kind: "PLAYLIST", title, subtitle: String::new(), picture });
            }
        }
    }

    /// Open a collection; artists get their full page instead of a track list.
    pub(super) fn open_collection(&mut self, coll: Coll) {
        if let CollSource::Artist(id) = &coll.source {
            return self.open_artist(ArtistView { id: id.clone(), name: coll.title.clone(), picture: coll.picture.clone() });
        }
        self.open_view(View::Collection(Box::new(coll)));
    }

    pub(super) fn open_artist(&mut self, artist: ArtistView) {
        self.browse.discography_tab = 0;
        self.open_view(View::Artist(Box::new(artist)));
    }

    /// Play `tracks` from `start`: the playable ones, from where `start` lands among
    /// them; with `shuffle`, shuffle goes on and a random one starts.
    pub(super) fn play_from(&mut self, tracks: Vec<Track>, start: usize, shuffle: bool) {
        let Some((queue, index)) = playable_from(tracks, start) else { return };
        let index = if shuffle {
            self.set_shuffle(true);
            fastrand::usize(..queue.len())
        } else {
            index
        };
        self.player.send(Cmd::Play(queue, index));
    }

    /// Fetch a collection and play/queue it without opening it.
    pub(super) fn play_source(&mut self, source: CollSource, mode: PlayMode) {
        let Some(client) = self.client.clone() else { return };
        let fetch = source.fetcher(client, self.library.bans.banned.clone());
        self.browse.quick_play.start(&self.jobs, move || fetch().map(|t| (t, mode)));
    }

    // ------------------------------------------------------------ settings

    pub(super) fn set_quality(&mut self, quality: Quality) {
        self.player.send(Cmd::Quality(quality));
        self.prefs.update(|p| p.quality = quality);
    }

    pub(super) fn set_crossfade(&mut self, secs: u8) {
        let secs = secs.min(crate::settings::MAX_CROSSFADE);
        self.player.send(Cmd::Crossfade(f32::from(secs)));
        self.prefs.update(|p| p.crossfade = secs);
    }

    pub(super) fn set_even_loudness(&mut self, on: bool) {
        self.player.send(Cmd::EvenLoudness(on));
        self.prefs.update(|p| p.even_loudness = on);
    }

    /// Turn the equalizer on or off, and/or set its bands (setting them turns it on).
    pub(super) fn set_eq(&mut self, on: Option<bool>, gains: Option<crate::player::dsp::eq::Gains>) {
        self.prefs.update(|p| {
            if let Some(gains) = gains {
                p.eq = gains;
                p.eq_on = true;
            }
            if let Some(on) = on {
                p.eq_on = on;
            }
        });
        self.player.send(Cmd::Eq(self.prefs.eq_on.then_some(self.prefs.eq)));
    }

    pub(super) fn set_podcast_speed(&mut self, speed: f32) {
        self.player.send(Cmd::Speed(speed));
        self.prefs.update(|p| p.podcast_speed = speed);
    }

    pub(super) fn set_appearance(&mut self, appearance: Appearance) {
        self.prefs.update(|p| p.theme = appearance);
    }

    pub(super) fn set_accent(&mut self, ctx: &egui::Context, accent: style::Accent) {
        self.prefs.update(|p| p.accent = accent);
        style::apply(ctx, style::palette::is_dark(), accent);
    }

    /// A notification for a track that just started (`st`) while dust is out of
    /// sight. From [`App::tick`], which runs while the window is hidden too.
    fn notify_new_track(&mut self, ctx: &egui::Context, st: &Status) {
        let out_of_sight = ctx.input(|i| super::notify::out_of_sight(i.viewport(), i.focused, self.mini_player.is_some()));
        let tell = self.prefs.notify_tracks && out_of_sight;
        if let Some(notice) = self.track_notices.due(st, tell) {
            super::notify::show(notice);
        }
    }

    pub(super) fn toggle_notify_tracks(&mut self, ctx: &egui::Context) {
        self.prefs.update(|p| p.notify_tracks = !p.notify_tracks);
        if self.prefs.notify_tracks {
            let ctx = ctx.clone();
            super::notify::ask(move || ctx.request_repaint());
        }
    }

    pub(super) fn toggle_report_listens(&mut self) {
        self.prefs.update(|p| p.report_listens = !p.report_listens);
        self.player.send(Cmd::ReportListens(self.prefs.report_listens));
    }

    pub(super) fn set_shuffle(&mut self, on: bool) {
        self.player.send(Cmd::Shuffle(on));
        self.prefs.update(|p| p.shuffle = on);
    }

    pub(super) fn set_repeat(&mut self, repeat: Repeat) {
        self.player.send(Cmd::Repeat(repeat));
        self.prefs.update(|p| p.repeat = repeat);
    }

    pub(super) fn select_output(&mut self, output: Output) {
        let remembered = match &output {
            Output::Local => None,
            Output::AirPlay(d) => Some(d.name.clone()),
        };
        self.prefs.update(|p| p.output = remembered);
        self.restore_output = None;
        self.player.send(Cmd::Output(output));
    }

    /// Save the queue of `source` as it is now (unless its restore is still on its
    /// way, which would save an empty queue over it).
    pub(super) fn save_queue_now(&mut self, file: &str) {
        if self.queue_saved.is_some() && !self.restore_pending {
            self.queues.save(&self.player.status(), file);
        }
    }

    /// Keep the source's saved queue in step with the queue (after the restore was
    /// offered).
    pub(super) fn save_queue_if_changed(&mut self, st: &Status) {
        // Until the player shows the restored queue, its (empty) queue isn't news.
        if self.restore_pending {
            if st.queue.is_empty() {
                return;
            }
            self.restore_pending = false;
        }
        let Some(last) = &self.queue_saved else { return };
        let key = (st.queue_version, st.index, st.flow.clone());
        if *last != key {
            if let Some(client) = &self.client {
                self.queues.save(st, &client.queue_file());
            }
            self.queue_saved = Some(key);
        }
    }

    /// Save volume once it settles (not on every slider step) and reselect the
    /// remembered speaker as soon as it shows up on the network.
    fn persist_playback(&mut self, st: &Status) {
        // Not while the alarm turns it up: what it was set to stays.
        if self.volume_drag.is_none() && !self.alarm.fading() && (st.volume - self.prefs.volume).abs() > 0.001 {
            self.prefs.update(|p| p.volume = st.volume);
        }
        if let Some(name) = &self.restore_output
            && let Some(device) = self.discovery.as_ref().and_then(|d| d.devices().into_iter().find(|d| &d.name == name))
        {
            if device.supported && !device.password {
                self.player.send(Cmd::Output(Output::AirPlay(device)));
            }
            self.restore_output = None;
        }
    }

    // ------------------------------------------------------------ frame

    /// Collect what background loads finished since the last frame.
    fn poll_loads(&mut self, ctx: &egui::Context) {
        self.poll_login(ctx);
        self.poll_sources(ctx);
        self.poll_scrobbling(ctx);
        let mut failed = self.library.poll();
        self.poll_likes(ctx, &mut failed);
        self.poll_bans(ctx, &mut failed);
        self.poll_playlist_edits(ctx, &mut failed);
        let link = self.browse.poll(&self.library.playlists, &mut failed);
        self.poll_quick_play(ctx, &mut failed);
        self.poll_import(&mut failed);
        // Each error is shown with what failed to load; an expired session also
        // ends it, and then what else arrived belongs to the old one.
        for error in &failed {
            log_warn!("{error}");
        }
        if failed.iter().any(Error::is_profile_lost) {
            self.profile_lost(ctx);
            return;
        }
        if let Some(expired) = failed.into_iter().find(Error::is_session_expired) {
            self.log_out(ctx);
            self.login.error = Some(expired.to_string());
            return;
        }
        if let Some(link) = link {
            self.open_link(link);
        }
    }

    fn poll_login(&mut self, ctx: &egui::Context) {
        match self.login.task.poll_take() {
            Some(Ok(client)) => self.on_logged_in(ctx, client),
            Some(Err(e)) => {
                self.login.remember = false;
                self.login.error = Some(e.to_string());
            }
            None => {}
        }
    }

    /// Tracks fetched from a card: play or queue them. They aren't shown anywhere,
    /// so a failure is a toast.
    fn poll_quick_play(&mut self, ctx: &egui::Context, failed: &mut Vec<Error>) {
        match self.browse.quick_play.poll_take() {
            Some(Ok((tracks, mode))) => {
                let tracks = playable(tracks);
                if !tracks.is_empty() {
                    self.player.send(mode.command(tracks));
                }
            }
            Some(Err(e)) => {
                // An expired session says so on the login screen instead.
                if !e.is_session_expired() {
                    self.toasts.error(ctx, format!("Couldn't load the tracks: {e}"));
                }
                failed.push(e);
            }
            None => {}
        }
    }

    /// Keyboard shortcuts that work anywhere (some only in the full window).
    fn shortcuts(&mut self, ctx: &egui::Context, st: &Status, acts: &mut Actions) {
        if !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(Key::Space)) {
            acts.push(Action::Player(Cmd::Toggle));
        }
        self.mini_player_shortcut(ctx, acts);
        self.stage_shortcut(ctx, acts);
        self.add_to_recent_shortcut(ctx, st, acts);
        self.crate_shortcut(ctx, st, acts);
        if self.mini_player.is_none() && self.stage.is_none() {
            self.history_input(ctx, acts);
            self.settings_shortcut(ctx, acts);
            self.nav_shortcuts(ctx, acts);
            self.palette_shortcut(ctx);
        }
    }

    /// With the accent from the cover: take it from the cover playing, once it's
    /// loaded (the one before stays till then); lime for a track without one.
    fn sync_accent(&self, ctx: &egui::Context, st: &Status) {
        if self.prefs.accent != style::Accent::Auto {
            return;
        }
        let art = st.track.as_ref().and_then(|t| t.art.as_ref());
        let tint = match art {
            None => None,
            Some(art) => match self.covers.tint(art, metrics::NOW_PLAYING_PX).or_else(|| self.covers.tint(art, metrics::STAGE_PX)) {
                Some(tint) => Some(tint),
                None => return,
            },
        };
        if style::palette::set_cover(tint) {
            style::apply(ctx, style::palette::is_dark(), self.prefs.accent);
        }
    }

    /// Keep a size picked with ⌘+ or ⌘− (egui's own keys), within dust's sizes.
    fn sync_scale(&mut self, ctx: &egui::Context) {
        let zoom = ctx.zoom_factor();
        if (zoom - self.prefs.ui_scale).abs() < 0.001 {
            return;
        }
        let (lo, hi) = (UI_SCALES[0], UI_SCALES[UI_SCALES.len() - 1]);
        let kept = (zoom.clamp(lo, hi) * 10.0).round() / 10.0;
        if (kept - zoom).abs() > 0.001 {
            ctx.set_zoom_factor(kept);
        }
        self.prefs.update(|p| p.ui_scale = kept);
    }

    /// Follow the chosen appearance (and the OS setting live when on System).
    fn sync_appearance(&self, ctx: &egui::Context) {
        let dark = self.prefs.theme.is_dark(ctx);
        if dark != style::palette::is_dark() {
            style::apply(ctx, dark, self.prefs.accent);
        }
    }
}

/// Speaker buttons (volume, play/pause, skip) come back to us over DACP.
fn start_remote_control(player: PlayerHandle) -> Option<dacp::Server> {
    dacp::start(move |remote| {
        player.send(match remote {
            Remote::Volume(v) => Cmd::Volume(v),
            Remote::VolumeStep(d) => Cmd::VolumeStep(d),
            Remote::PlayPause => Cmd::Toggle,
            Remote::Play => Cmd::Resume,
            Remote::Pause => Cmd::Pause,
            Remote::Next => Cmd::Next,
            Remote::Prev => Cmd::Prev,
        })
    })
    .inspect_err(|e| log_warn!("speaker remote control unavailable: {e}"))
    .ok()
}

fn panel_frame(fill: egui::Color32, margin: Margin) -> egui::Frame {
    egui::Frame::new().fill(fill).inner_margin(margin)
}

impl App {
    /// [`eframe::App::logic`]: what finished in the background, the player's state
    /// kept (history, queue, now playing), and the timed checks.
    pub(super) fn tick(&mut self, ctx: &egui::Context) {
        self.poll_loads(ctx);
        self.updates.poll(ctx);
        self.local_tick(ctx);
        if self.client.is_none() {
            self.global_keys_tick(ctx, None);
            self.tray_tick(ctx, None);
            self.menu_bar_tick(ctx, None);
            return;
        }
        self.record_plays();
        self.sync_tick(ctx);
        self.release_tick(ctx);
        self.crate_radio_tick(ctx);
        self.crate_about_tick();
        let st = self.player.status();
        self.scrobble_tick(&st);
        self.persist_playback(&st);
        self.save_queue_if_changed(&st);
        if self.episodes.update(&st, std::time::Instant::now()) {
            self.player.send(Cmd::EpisodeStarts(std::sync::Arc::new(self.episodes.starts())));
        }
        if let Some(np) = &mut self.now_playing {
            np.update(&self.covers, &st);
        }
        if let Some(taskbar) = &mut self.taskbar {
            taskbar.update(&st);
        }
        self.notify_new_track(ctx, &st);
        self.remote_tick(ctx, &st);
        self.alarm_tick(ctx, &st);
        self.global_keys_tick(ctx, Some(&st));
        self.tray_tick(ctx, Some(&st));
        self.menu_bar_tick(ctx, Some(&st));
        // Also in the mini player, so an error doesn't show late, once back.
        self.toasts.player_error(ctx, st.error.as_deref());
        self.status = Some(st);
    }
}

impl eframe::App for App {
    /// Quitting: a downloaded update installs now, so the next start is the new version.
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // Once more with the exact position, to resume right there next time.
        if let Some(client) = &self.client {
            self.save_queue_now(&client.queue_file());
        }
        self.episodes.flush();
        // An AirPlay speaker left with an open session may turn the next start
        // (an update's relaunch, say) away; its goodbye takes well under this.
        self.player.shut_down(std::time::Duration::from_secs(2));
        self.updates.apply_on_exit();
    }

    /// Everything but drawing: before each frame, and also while the window is
    /// hidden or minimized (when something asks for a repaint, as the player does
    /// on each new track), so the history, the saved queue, the system's
    /// now-playing info and sync keep up without the window on screen.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        style::set_still(ctx, super::appkit::reduce_motion());
        self.close_tick(ctx);
        self.tick(ctx);
        self.opened_tick(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        log_repaint_causes(&ctx);
        self.menu_bar_input(&ctx);
        self.keep_place(&ctx);
        self.sync_appearance(&ctx);
        self.sync_scale(&ctx);
        self.covers.begin_frame();
        if super::titlebar::OWN && self.mini_player.is_none() && self.stage.is_none() {
            super::titlebar::show(ui, true);
        }
        let mut acts = Actions::default();
        if self.login.choosing {
            self.profile_picker(ui, &mut acts);
            self.apply(&ctx, acts);
            return;
        }
        if self.client.is_none() {
            self.login_screen(ui, &mut acts);
            self.server_dialog(&ctx, &mut acts);
            self.folders_dialog(&ctx, &mut acts);
            self.apply(&ctx, acts);
            return;
        }
        self.dropped_files(&ctx);
        // What `logic` saw just before this frame.
        let st = self.status.take().unwrap_or_else(|| self.player.status());
        self.sync_accent(&ctx, &st);
        self.find_radio_song(&st);
        super::widgets::offer_crate(&ctx, self.prefs.crate_on);
        super::widgets::offer_ban(&ctx, self.features().ban);
        self.shortcuts(&ctx, &st, &mut acts);
        let p = colors();
        if self.mini_player.is_some() {
            egui::CentralPanel::default().frame(panel_frame(p.bar, Margin::ZERO)).show(ui, |ui| self.mini_player(ui, &st, &mut acts));
            self.apply(&ctx, acts);
            return;
        }
        if self.stage.is_none() && self.mini_player_after_stage.is_none() && !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)) {
            super::titlebar::keep_under_content();
        }
        if self.stage.is_some() {
            egui::CentralPanel::default().frame(panel_frame(p.bg, Margin::ZERO)).show(ui, |ui| self.stage(ui, &st, &mut acts));
            self.apply(&ctx, acts);
            return;
        }
        egui::Panel::bottom("player")
            .exact_size(metrics::PLAYER_BAR_HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(panel_frame(p.bar, Margin::symmetric(20, 0)))
            .show(ui, |ui| self.player_bar(ui, &st, &mut acts));
        let (sidebar, side, margin) = panel_widths(ctx.content_rect().width(), self.side_panel.is_some());
        egui::Panel::left("nav")
            .exact_size(sidebar)
            .resizable(false)
            .show_separator_line(false)
            .frame(panel_frame(p.sidebar, Margin { left: 12, right: 12, top: 0, bottom: 10 }))
            .show(ui, |ui| self.sidebar(ui, &mut acts));
        if let Some(panel) = self.side_panel {
            egui::Panel::right("side-panel")
                .exact_size(side)
                .resizable(false)
                .show_separator_line(false)
                .frame(panel_frame(p.sidebar, Margin { left: 14, right: 14, top: 0, bottom: 10 }))
                .show(ui, |ui| match panel {
                    SidePanel::Queue => self.queue_panel(ui, &st, &mut acts),
                    SidePanel::History => self.history_panel(ui, &mut acts),
                    SidePanel::Crate => self.crate_panel(ui, &st, &mut acts),
                });
        }
        let page = egui::CentralPanel::default()
            .frame(panel_frame(p.bg, Margin { left: margin, right: margin, top: 0, bottom: 0 }))
            .show(ui, |ui| self.content(ui, &st, &mut acts))
            .response
            .rect;
        self.toasts.show(&ctx, page);
        self.import_dialog(&ctx, &mut acts);
        self.playlist_dialog(&ctx, &mut acts);
        self.settings_window(&ctx, &st, &mut acts);
        self.server_dialog(&ctx, &mut acts);
        self.folders_dialog(&ctx, &mut acts);
        self.palette_window(&ctx, &st, &mut acts);
        self.apply(&ctx, acts);
    }
}

/// The sidebar's and right panel's widths and the page's side margin in a window
/// `window` wide. A narrow window with the right panel open narrows both panels,
/// to give the page room.
pub(super) fn panel_widths(window: f32, side_open: bool) -> (f32, f32, i8) {
    if side_open && window < metrics::COMPACT_WINDOW {
        (metrics::SIDEBAR_COMPACT, metrics::QUEUE_COMPACT, metrics::CONTENT_MARGIN_COMPACT)
    } else {
        (metrics::SIDEBAR_WIDTH, metrics::QUEUE_WIDTH, metrics::CONTENT_MARGIN)
    }
}

/// DUST_LOG=trace: print what requested each frame (to hunt idle redraws).
fn log_repaint_causes(ctx: &egui::Context) {
    log_trace!("frame {}: {:?}", ctx.cumulative_pass_nr(), ctx.repaint_causes());
}

/// An [`App`] for tests, built with [`App::with`]: no window, no player thread, no
/// network. What it sends the player waits to be looked at, its background jobs
/// are held (never run) and its queues are saved to a folder of its own.
#[cfg(test)]
pub(super) mod testing {
    use super::*;

    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::Receiver;

    pub struct TestApp {
        pub app: App,
        pub ctx: egui::Context,
        pub jobs: Jobs,
        commands: Receiver<Cmd>,
        /// Where the queues are saved; removed with the TestApp.
        dir: PathBuf,
    }

    impl TestApp {
        /// An app with these preferences (`key=value` lines, as in the settings file).
        pub fn new(settings: &str) -> Self {
            static COUNT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!("dust-test-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
            let ctx = egui::Context::default();
            let (player, commands) = PlayerHandle::detached();
            let jobs = Jobs::held();
            let app = App::with(&ctx, Prefs::parse(settings), player, jobs.clone(), QueueFiles::at(dir.clone()));
            TestApp { app, ctx, jobs, commands, dir }
        }

        /// The listener does something.
        pub fn update(&mut self, action: Action) {
            self.app.update(&self.ctx, action);
        }

        /// What was sent to the player since the last look.
        pub fn sent(&self) -> Vec<Cmd> {
            self.commands.try_iter().collect()
        }

        /// The app's saved queues.
        pub fn queues(&self) -> QueueFiles {
            QueueFiles::at(self.dir.clone())
        }
    }

    impl Drop for TestApp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A Deezer account that never logged in.
    pub fn deezer() -> Shared {
        std::sync::Arc::new(Deezer::offline("Dee Zer"))
    }

    /// A music server that was never reached.
    pub fn navidrome() -> Shared {
        std::sync::Arc::new(crate::subsonic::Subsonic::offline("nas:4533", "me"))
    }

    pub fn track(id: u64, available: bool) -> Track {
        Track { artist: String::new(), album: String::new(), album_id: String::new(), duration: 180, available, ..Track::test(id) }
    }

    /// The numbers of tracks made by [`track`].
    pub fn ids(tracks: &[Track]) -> Vec<u64> {
        tracks.iter().map(|t| t.id.as_str().parse().expect("a test track")).collect()
    }

    /// The player showing a queue of these tracks.
    pub fn queue(ids: &[u64], index: usize) -> Status {
        // Each a queue the player made anew, as its own snapshots are.
        static VERSION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let queue_version = VERSION.fetch_add(1, Ordering::Relaxed);
        Status { queue: std::sync::Arc::new(ids.iter().map(|&id| track(id, true)).collect()), queue_version, index, ..Default::default() }
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{TestApp, deezer, ids, track};
    use super::*;
    use crate::model::Section;
    use crate::ui::load::Load;
    use crate::ui::state::ChannelView;
    use crate::ui::widgets::TrackMenu;

    /// Logged in to Deezer, on the home page.
    fn logged_in() -> TestApp {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        t
    }

    fn page(t: &TestApp) -> (View, &str) {
        (t.app.browse.view.clone(), t.app.browse.search.as_str())
    }

    #[test]
    fn back_and_forward_bring_back_the_page_and_its_search() {
        let mut t = logged_in();
        t.update(Action::Open(View::Loved));
        t.app.browse.search = "daft punk".into();
        t.update(Action::Open(View::Search));
        assert_eq!(t.app.browse.searched, "daft punk");
        // Typed, but not searched for.
        t.app.browse.search = "justice".into();
        t.update(Action::Open(View::Playlists));
        t.update(Action::Back);
        assert_eq!(page(&t), (View::Search, "daft punk"));
        assert!(t.app.browse.search_load.is_loading(), "the search runs again");
        t.update(Action::Back);
        assert_eq!(page(&t).0, View::Loved);
        t.update(Action::Forward);
        assert_eq!(page(&t), (View::Search, "daft punk"));
        t.update(Action::Forward);
        assert_eq!(page(&t).0, View::Playlists);
        assert!(!t.app.browse.history.can_go_forward());
    }

    #[test]
    fn all_of_a_kind_of_result_opens_without_loading_and_back_finds_the_search() {
        use crate::model::{Item, ItemKind};
        let mut t = logged_in();
        t.app.browse.search = "daft punk".into();
        t.update(Action::Open(View::Search));
        let album = |id: &str| Item {
            kind: ItemKind::Album,
            id: id.into(),
            title: id.into(),
            subtitle: String::new(),
            picture: None,
            release: None,
        };
        let results =
            super::super::state::ResultsView { query: "daft punk".into(), section: Section::new("Albums", vec![album("1"), album("2")]) };
        let jobs = t.jobs.waiting();
        t.update(Action::Open(View::Results(Box::new(results.clone()))));
        assert_eq!(page(&t).0, View::Results(Box::new(results)));
        assert_eq!(t.jobs.waiting(), jobs, "the results are there already");
        t.update(Action::ResultsAsList(true));
        assert!(t.app.prefs.results_list);
        t.update(Action::Back);
        assert_eq!(page(&t), (View::Search, "daft punk"));
    }

    #[test]
    fn cached_pages_load_once_and_track_lists_each_time() {
        let mut t = logged_in();
        assert!(t.app.library.home.is_loading(), "home loads with the source");
        t.app.library.home = Load::Ready(vec![Section::new("Mixes", Vec::new())]);
        let jobs = t.jobs.waiting();
        t.update(Action::Open(View::Loved));
        assert!(t.app.browse.tracks_load.is_loading());
        t.update(Action::Open(View::Home));
        assert_eq!(t.jobs.waiting(), jobs + 1, "home was there already");
        t.update(Action::Back);
        assert_eq!(t.jobs.waiting(), jobs + 2, "a track list loads each time it's shown");
        t.update(Action::ReloadHome);
        assert!(t.app.library.home.is_loading(), "refresh loads home again");
    }

    #[test]
    fn channel_pages_load_each_time_they_are_shown() {
        let mut t = logged_in();
        let rock = View::Channel(Box::new(ChannelView::new("channels/rock", "Rock")));
        t.update(Action::Open(rock.clone()));
        assert!(t.app.browse.channel.is_loading());
        let jobs = t.jobs.waiting();
        t.update(Action::Open(View::Channel(Box::new(ChannelView::explore()))));
        t.update(Action::Back);
        assert_eq!((page(&t).0, t.jobs.waiting()), (rock, jobs + 2), "Explore, then Rock again");
    }

    #[test]
    fn a_track_mix_from_the_menu_plays_at_once() {
        let mut t = logged_in();
        t.update(Action::TrackMenu(vec![track(7, true)], TrackMenu::Mix));
        assert!(t.app.browse.quick_play.is_loading(), "fetched, then played");
        assert_eq!(page(&t).0, View::Home, "without leaving the page");
    }

    #[test]
    fn the_menu_of_picked_tracks_queues_the_playable_ones() {
        let mut t = logged_in();
        t.sent();
        let picked = vec![track(1, true), track(2, false), track(3, true)];
        t.update(Action::TrackMenu(picked, TrackMenu::Play(PlayMode::Queue)));
        match &t.sent()[..] {
            [Cmd::Enqueue(tracks)] => assert_eq!(super::testing::ids(tracks), [1, 3]),
            other => panic!("expected one Enqueue, got {} commands", other.len()),
        }
        t.update(Action::TrackMenu(vec![track(2, false)], TrackMenu::Play(PlayMode::Next)));
        assert!(t.sent().is_empty(), "nothing to play, nothing sent");
    }

    #[test]
    fn play_now_goes_in_next_and_on_to_it() {
        let mut t = logged_in();
        t.sent();
        t.update(Action::PlayNow(track(3, true)));
        assert!(matches!(&t.sent()[..], [Cmd::Play(tracks, 0)] if super::testing::ids(tracks) == [3]), "nothing queued: it plays");
        t.app.player.set_status(|st| *st = super::testing::queue(&[1, 2], 0));
        t.update(Action::PlayNow(track(4, true)));
        assert!(matches!(&t.sent()[..], [Cmd::PlayNext(tracks), Cmd::Next] if super::testing::ids(tracks) == [4]));
        t.update(Action::PlayNow(track(5, false)));
        assert!(t.sent().is_empty(), "one that can't play doesn't skip the one playing");
    }

    #[test]
    fn the_queue_and_history_keep_up_without_a_frame_drawn() {
        let mut t = TestApp::new("");
        t.app.source_ready(deezer());
        let played = crate::player::Played {
            source: "deezer".into(),
            track: track(9, true),
            started_unix: 1,
            heard_secs: 200,
            skipped: false,
            flow: None,
        };
        t.app.player.set_status(|st| {
            *st = super::testing::queue(&[1, 2], 1);
            st.played = vec![played];
        });
        // What eframe runs while the window is minimized: logic, no ui.
        t.app.tick(&t.ctx);
        assert_eq!(t.queues().load(crate::deezer::ID.queue_file).map(|s| ids(&s.tracks)), Some(vec![1, 2]), "the queue is saved");
        assert_eq!(t.app.plays.len(), 1, "and the play kept");
        let kept: i64 = t.app.db.with(|c| c.query_row("SELECT count(*) FROM plays", [], |r| r.get(0))).unwrap();
        assert_eq!(kept, 1, "in dust.db");
    }

    #[test]
    fn picked_tracks_leave_an_own_playlist_in_one_edit() {
        let mut t = logged_in();
        let mine = crate::model::Playlist { id: 5.into(), title: "Mine".into(), count: 3, owned: true, private: false, picture: None };
        t.app.library.playlists = vec![mine];
        let coll =
            Coll { source: CollSource::Playlist(5.into()), kind: "PLAYLIST", title: "Mine".into(), subtitle: String::new(), picture: None };
        t.update(Action::OpenCollection(coll));
        t.app.browse.tracks = vec![track(1, true), track(2, false), track(3, true)];
        t.app.browse.selection.all(3);
        let jobs = t.jobs.waiting();
        t.update(Action::TrackMenu(vec![track(1, true), track(2, false)], TrackMenu::Remove));
        assert!(t.app.library.editing.busy(), "the removal runs");
        assert_eq!(t.jobs.waiting(), jobs + 1, "both tracks in one request");
    }

    #[test]
    fn the_sidebar_search_opens_empty() {
        let mut t = logged_in();
        t.app.browse.search = "daft".into();
        t.update(Action::Open(View::Search));
        t.app.browse.tracks = vec![track(1, true)];
        t.update(Action::OpenSearch);
        let browse = &t.app.browse;
        assert!(browse.tracks.is_empty() && browse.searched.is_empty() && !browse.loading_tracks());
        t.update(Action::Back);
        assert_eq!(t.app.browse.searched, "daft", "the search before is a page of its own");
    }

    #[test]
    fn a_narrow_window_with_the_panel_open_leaves_the_page_room() {
        let page = |window: f32, open: bool| {
            let (sidebar, side, margin) = panel_widths(window, open);
            window - sidebar - if open { side } else { 0.0 } - 2.0 * margin as f32
        };
        assert!(page(1180.0, true) >= 600.0, "the default window, the panel open: {}", page(1180.0, true));
        assert_eq!(panel_widths(1180.0, false), panel_widths(1600.0, true), "full size panels otherwise");
        assert_eq!(panel_widths(1600.0, true).1, metrics::QUEUE_WIDTH);
        assert!(page(metrics::MIN_WINDOW_SIZE[0], true) > 150.0, "something left at the smallest window");
    }

    #[test]
    fn sound_settings_reach_the_player_and_are_kept() {
        let mut t = TestApp::new("");
        t.sent();
        t.update(Action::Crossfade(40));
        t.update(Action::EvenLoudness(true));
        t.update(Action::EqGains([2.0, 0.0, 0.0, 0.0, -3.0]));
        t.update(Action::Eq(false));
        t.update(Action::PodcastSpeed(1.25));
        let sent = t.sent();
        assert!(
            matches!(
                sent[..],
                [Cmd::Crossfade(12.0), Cmd::EvenLoudness(true), Cmd::Eq(Some([2.0, 0.0, 0.0, 0.0, -3.0])), Cmd::Eq(None), Cmd::Speed(1.25)]
            ),
            "the longest crossfade; moving a band turns the equalizer on"
        );
        let p = &t.app.prefs;
        assert_eq!((p.crossfade, p.even_loudness, p.eq_on, p.eq[4], p.podcast_speed), (12, true, false, -3.0, 1.25));
    }

    #[test]
    fn the_app_starts_with_nothing_running() {
        let t = TestApp::new("shuffle=true\nrepeat=all\ncrossfade=5\neq_on=true\neq=3,0,0,0,0\npodcast_speed=1.5\n");
        let sent = t.sent();
        assert!(
            matches!(
                sent[..],
                [
                    Cmd::Shuffle(true),
                    Cmd::Repeat(Repeat::All),
                    Cmd::Crossfade(5.0),
                    Cmd::EvenLoudness(false),
                    Cmd::Eq(Some([3.0, 0.0, 0.0, 0.0, 0.0])),
                    Cmd::Speed(1.5)
                ]
            ),
            "the player gets the saved modes"
        );
        assert_eq!(t.jobs.waiting(), 0);
        assert!(t.app.client.is_none() && t.app.discovery.is_none() && t.app.now_playing.is_none());
        assert!(t.queues().load(deezer::ID.queue_file).is_none());
    }

    #[test]
    fn player_actions_go_to_the_player() {
        let mut t = TestApp::new("");
        t.sent();
        t.update(Action::Player(Cmd::Next));
        t.update(Action::Repeat(Repeat::One));
        assert!(matches!(t.sent()[..], [Cmd::Next, Cmd::Repeat(Repeat::One)]));
        assert_eq!(t.app.prefs.repeat, Repeat::One, "remembered (in memory: the test's settings aren't a file)");
    }
}
