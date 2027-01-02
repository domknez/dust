//! Updates in the background: check, download and stage a new release quietly,
//! then offer "Restart to update" in the sidebar. A staged update that was never
//! applied installs when dust quits.

use crate::ui::action::{Action, Actions};
use crate::ui::app::App;
use crate::ui::style::icons::{self, Icon};
use crate::ui::style::{colors, radius, typography as ty};
use crate::ui::widgets::{self, text_left};
use crate::update::{self, Release, Restart, Staged};
use eframe::egui::{self, CornerRadius, Rect, Sense, Ui, Vec2, pos2, vec2};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, SystemTime};

/// Lines of what's new shown on hover over the sidebar button; Settings has them all.
const HOVER_LINES: usize = 12;
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);
/// After a check or download that failed; twice as long after each one more.
const RETRY: Duration = Duration::from_secs(5 * 60);
/// Let startup traffic (login, home page, covers) go first.
const FIRST_CHECK: Duration = Duration::from_secs(5);

pub enum State {
    UpToDate,
    /// Fetching and unpacking in the background; nothing in the sidebar yet.
    Downloading {
        release: Release,
        progress: Arc<AtomicU32>,
        done: Receiver<Result<Staged, String>>,
    },
    /// Staged next to this copy: one click swaps it in and restarts.
    Ready(Release, Staged),
    /// dust can't replace itself here (dev build, read-only folder): offer the page.
    Manual(Release),
    /// Swapping in failed; the button falls back to the release page.
    Failed(Release, String),
}

pub struct Updates {
    /// "Check automatically" (setting).
    pub auto: bool,
    pub state: State,
    checking: Option<Receiver<Result<Option<Release>, String>>>,
    /// A check has completed since startup.
    checked: bool,
    /// Wall-clock time: `Instant` doesn't move while macOS sleeps.
    next_check: SystemTime,
    /// Checks and downloads that failed since one went well.
    failures: u32,
    /// What failed last, a check or a download, and why, for Settings.
    last_error: Option<String>,
}

impl Updates {
    pub fn new(auto: bool) -> Self {
        Self {
            auto,
            state: State::UpToDate,
            checking: None,
            checked: false,
            next_check: SystemTime::now() + FIRST_CHECK,
            failures: 0,
            last_error: None,
        }
    }

    /// What's new in the update found, for Settings ("" when there is none).
    pub fn notes(&self) -> &str {
        match &self.state {
            State::UpToDate => "",
            State::Downloading { release, .. } | State::Ready(release, _) | State::Manual(release) | State::Failed(release, _) => {
                &release.notes
            }
        }
    }

    /// One line for Settings.
    pub fn status(&self) -> String {
        let current = update::CURRENT;
        match &self.state {
            _ if self.checking.is_some() => "Checking…".into(),
            State::Downloading { release, progress, .. } => {
                // Progress is in thousandths.
                format!("Downloading dust {}… {}%", release.version, progress.load(Ordering::Relaxed) / 10)
            }
            State::Ready(release, _) => format!("dust {} is ready to install", release.version),
            State::Manual(release) => format!("dust {} is available", release.version),
            State::Failed(release, e) => format!("Couldn't install dust {}: {e}", release.version),
            State::UpToDate => match &self.last_error {
                Some(e) => e.clone(),
                None if self.checked => format!("dust {current} is the latest version"),
                None => format!("You have dust {current}"),
            },
        }
    }

    pub fn set_auto(&mut self, auto: bool) {
        self.auto = auto;
    }

    /// Start a check now (menu "Check now", or when one is due).
    pub fn check_now(&mut self, ctx: &egui::Context) {
        // A staged update doesn't stop checks: a newer release replaces it.
        let busy = matches!(self.state, State::Downloading { .. });
        if self.checking.is_some() || busy {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(update::check());
            ctx.request_repaint();
        });
        self.checking = Some(rx);
        self.next_check = SystemTime::now() + INTERVAL;
    }

    /// Call every frame: runs due checks and collects background results.
    pub fn poll(&mut self, ctx: &egui::Context) {
        if self.auto && SystemTime::now() >= self.next_check {
            self.check_now(ctx);
        }
        if let Some(rx) = &self.checking {
            match rx.try_recv() {
                Ok(result) => {
                    self.checking = None;
                    self.checked = true;
                    match result {
                        Ok(release) => {
                            self.last_error = None;
                            if let Some(release) = release {
                                self.found(ctx, release);
                            }
                            // A download that starts now may still fail.
                            if !matches!(self.state, State::Downloading { .. }) {
                                self.failures = 0;
                            }
                        }
                        Err(e) => {
                            log_debug!("update check failed: {e}");
                            self.failed(format!("Couldn't check for updates: {e}"));
                        }
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.checking = None,
            }
        }
        if let State::Downloading { done, release, .. } = &self.state {
            ctx.request_repaint_after(Duration::from_millis(500));
            match done.try_recv() {
                Ok(Ok(staged)) => {
                    log_info!("update: {} staged, waiting for a restart", staged.version);
                    self.failures = 0;
                    self.state = State::Ready(release.clone(), staged);
                }
                // Quietly try again at the next check.
                Ok(Err(e)) => {
                    log_warn!("update download failed: {e}");
                    let error = format!("Couldn't download dust {}: {e}", release.version);
                    self.failed(error);
                    self.state = State::UpToDate;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.state = State::UpToDate,
            }
        }
        // Last: a failure just above brings the next check forward.
        if self.auto {
            ctx.request_repaint_after(self.next_check.duration_since(SystemTime::now()).unwrap_or_default());
        }
    }

    /// A check or download failed (no network yet, say): try again sooner than usual.
    fn failed(&mut self, error: String) {
        self.next_check = SystemTime::now() + retry_after(self.failures);
        self.failures += 1;
        self.last_error = Some(error);
    }

    /// A newer release exists: download it in the background, or offer its page.
    fn found(&mut self, ctx: &egui::Context, release: Release) {
        if self.offered().is_some_and(|v| !update::is_newer(&release.version, v)) {
            return;
        }
        if !update::can_install(&release) {
            log_info!("update: {} available (install manually)", release.version);
            self.state = State::Manual(release);
            return;
        }
        log_info!("update: {} available, downloading", release.version);
        let progress = Arc::new(AtomicU32::new(0));
        let (tx, done) = std::sync::mpsc::channel();
        let (p, ctx, pending) = (progress.clone(), ctx.clone(), release.clone());
        std::thread::spawn(move || {
            let _ = tx.send(update::stage(&pending, &p));
            ctx.request_repaint();
        });
        self.state = State::Downloading { release, progress, done };
    }

    /// The version the sidebar offers (staged, or to install by hand), if any. Not one
    /// that failed to install: the next check tries it again.
    fn offered(&self) -> Option<&str> {
        match &self.state {
            State::Ready(release, _) | State::Manual(release) => Some(&release.version),
            State::UpToDate | State::Downloading { .. } | State::Failed(..) => None,
        }
    }

    /// What Settings' button says while there's an update to install. After one that
    /// failed to install, the download page, as the sidebar's button offers.
    pub fn install_label(&self) -> Option<&'static str> {
        match &self.state {
            State::Ready(..) => Some("Restart"),
            State::Manual(_) | State::Failed(..) => Some("Download"),
            State::UpToDate | State::Downloading { .. } => None,
        }
    }

    /// The sidebar button, or Settings', was clicked. Returns a restart when the update was
    /// swapped in; the caller relaunches and quits.
    fn act(&mut self, ctx: &egui::Context) -> Option<Restart> {
        match std::mem::replace(&mut self.state, State::UpToDate) {
            State::Ready(release, staged) => match update::apply(&staged) {
                Ok(restart) => return Some(restart),
                Err(e) => {
                    log_warn!("update failed: {e}");
                    self.state = State::Failed(release, e);
                }
            },
            other => {
                if let State::Manual(release) | State::Failed(release, _) = &other {
                    ctx.open_url(egui::OpenUrl::new_tab(&release.page));
                }
                self.state = other;
            }
        }
        None
    }

    /// dust is quitting: install a staged update so the next start is the new version.
    pub fn apply_on_exit(&mut self) {
        if let State::Ready(_, staged) = &self.state {
            match update::apply(staged) {
                Ok(_) => log_info!("update: installed on quit"),
                Err(e) => log_warn!("update on quit failed: {e}"),
            }
        }
    }
}

/// How long to wait after a failure that came after `failures` others.
fn retry_after(failures: u32) -> Duration {
    RETRY.saturating_mul(2u32.saturating_pow(failures)).min(INTERVAL)
}

// ---------------------------------------------------------------- sidebar button

const BUTTON_HEIGHT: f32 = 36.0;
const BUTTON_GAP: f32 = 6.0;

impl App {
    /// Footer space the update button needs (none while there is nothing to offer).
    pub(in crate::ui) fn update_button_height(&self) -> f32 {
        match self.updates.state {
            State::Ready(..) | State::Manual(_) | State::Failed(..) => BUTTON_HEIGHT + BUTTON_GAP,
            State::UpToDate | State::Downloading { .. } => 0.0,
        }
    }

    pub(in crate::ui) fn update_button(&self, ui: &mut Ui, acts: &mut Actions) {
        let p = colors();
        let (icon, label, hint, color) = match &self.updates.state {
            State::UpToDate | State::Downloading { .. } => return,
            State::Ready(release, _) => (
                Icon::Refresh,
                format!("Restart to update to {}", release.version),
                "Installs the update and reopens dust".to_string(),
                p.accent,
            ),
            State::Manual(release) => {
                (Icon::Refresh, format!("dust {} is out", release.version), "Open the download page".to_string(), p.accent)
            }
            State::Failed(_, error) => {
                (Icon::Close, "Update failed".to_string(), format!("{error}\nClick to download it manually"), p.danger)
            }
        };
        ui.add_space(BUTTON_GAP);
        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), BUTTON_HEIGHT), Sense::click());
        widgets::button_named(&resp, &label);
        let fill = if resp.hovered() { p.raised } else { p.surface };
        ui.painter().rect_filled(rect, CornerRadius::same(radius::PANEL), fill);
        let icon_rect = Rect::from_center_size(pos2(rect.left() + 20.0, rect.center().y), Vec2::splat(14.0));
        icons::paint(ui.painter(), icon_rect, icon, color);
        text_left(ui.painter(), pos2(rect.left() + 38.0, rect.center().y), &label, ty::ITEM.strong(), color, rect.width() - 46.0);
        let resp = resp.on_hover_ui(|ui| {
            ui.label(hint);
            let notes = self.updates.notes();
            if !notes.is_empty() {
                let mut shown = notes.lines().take(HOVER_LINES).collect::<Vec<_>>().join("\n");
                if notes.lines().count() > HOVER_LINES {
                    shown += "\n… more in Settings → About";
                }
                ui.add_space(4.0);
                ui.label(egui::RichText::new(shown).font(ty::SMALL.font()).color(p.dim));
            }
        });
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            acts.push(Action::InstallUpdate);
        }
    }

    /// The update button was clicked: swap the update in and restart, or open the
    /// download page.
    pub(in crate::ui) fn install_update(&mut self, ctx: &egui::Context) {
        if let Some(restart) = self.updates.act(ctx) {
            update::relaunch(&restart);
            self.quit(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(version: &str) -> Release {
        let mut release = Release::default();
        release.version = version.into();
        release
    }

    /// As if a check had just come back with `result`.
    fn checked(updates: &mut Updates, result: Result<Option<Release>, String>) {
        let (tx, rx) = std::sync::mpsc::channel();
        tx.send(result).unwrap();
        updates.checking = Some(rx);
        updates.next_check = SystemTime::now() + INTERVAL;
        updates.poll(&egui::Context::default());
    }

    /// Minutes until the next check, rounded.
    fn wait(updates: &Updates) -> u64 {
        (updates.next_check.duration_since(SystemTime::now()).unwrap().as_secs() + 30) / 60
    }

    #[test]
    fn a_failed_check_is_tried_again_soon_then_less_and_less() {
        let mut updates = Updates::new(true);
        for minutes in [5, 10, 20, 40, 80, 160, 320, 360, 360] {
            checked(&mut updates, Err("no network".into()));
            assert_eq!(wait(&updates), minutes);
        }
        checked(&mut updates, Ok(None));
        assert_eq!(wait(&updates), 360);
        checked(&mut updates, Err("no network".into()));
        assert_eq!(wait(&updates), 5, "from the start again");
        assert_eq!(retry_after(u32::MAX), INTERVAL);
    }

    #[test]
    fn an_update_that_failed_to_install_is_tried_again() {
        // Without files to install from, so it ends as one to install by hand.
        let release = release("99.0.0");
        let mut updates = Updates::new(true);
        updates.state = State::Failed(release.clone(), "read-only".into());
        assert_eq!(updates.status(), "Couldn't install dust 99.0.0: read-only");
        assert_eq!(updates.install_label(), Some("Download"), "Settings offers the download page too");
        checked(&mut updates, Ok(Some(release)));
        assert!(matches!(updates.state, State::Manual(_)));
    }

    #[test]
    fn a_failed_download_says_so() {
        let (tx, done) = std::sync::mpsc::channel();
        tx.send(Err("timed out".into())).unwrap();
        let release = release("99.0.0");
        let mut updates = Updates::new(true);
        updates.next_check = SystemTime::now() + INTERVAL;
        updates.state = State::Downloading { release, progress: Arc::default(), done };
        updates.poll(&egui::Context::default());
        assert_eq!(updates.status(), "Couldn't download dust 99.0.0: timed out");
        assert_eq!(wait(&updates), 5);
    }
}
