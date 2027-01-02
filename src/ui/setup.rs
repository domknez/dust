//! The windows that install dust on Windows and take it off again (`crate::install`
//! does the work): one question, then what came of it.

use super::style::{self, colors, metrics, typography as ty};
use super::{titlebar, widgets};
use crate::install;
use crate::settings::Prefs;
use crate::update;
use eframe::egui::{self, RichText, Sense, Ui, Vec2, ViewportCommand, vec2};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

const SIZE: [f32; 2] = [420.0, 520.0];
const SWITCH_WIDTH: f32 = 300.0;

#[derive(Clone, Copy, PartialEq)]
enum Job {
    Install,
    Uninstall,
}

enum Step {
    Ask,
    Working(Receiver<Result<Option<PathBuf>, String>>),
    /// Done; the installed executable, when installing.
    Done(Option<PathBuf>),
}

struct Setup {
    job: Job,
    step: Step,
    /// The version that was there when the window opened.
    installed: Option<String>,
    desktop: bool,
    error: Option<String>,
    logo: egui::TextureHandle,
}

/// The installer: with a window, or without (`--quiet`).
pub fn install() -> eframe::Result {
    if std::env::args().any(|a| a == install::QUIET_ARG) {
        quietly(install::install(false).map(drop));
        return Ok(());
    }
    window(Job::Install)
}

/// `dust --uninstall`, the same way.
pub fn uninstall(quiet: bool) {
    if quiet {
        quietly(install::uninstall());
    } else if let Err(e) = window(Job::Uninstall) {
        quietly(Err(e.to_string()));
    }
}

/// Without a window, the exit code says whether it worked.
fn quietly(done: Result<(), String>) {
    if let Err(e) = done {
        eprintln!("dust: {e}");
        std::process::exit(1);
    }
}

fn window(job: Job) -> eframe::Result {
    let title = if job == Job::Install { "Install dust" } else { "Uninstall dust" };
    let viewport = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size(SIZE)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(!titlebar::OWN)
        .with_icon(std::sync::Arc::new(crate::icon::window_icon()));
    let options = eframe::NativeOptions { viewport, centered: true, ..Default::default() };
    eframe::run_native(title, options, Box::new(move |cc| Ok(Box::new(Setup::new(&cc.egui_ctx, job)))))
}

impl Setup {
    fn new(ctx: &egui::Context, job: Job) -> Self {
        // The listener's own theme when dust was here before.
        let prefs = Prefs::load();
        style::install_fonts(ctx);
        style::apply(ctx, prefs.theme.is_dark(ctx), prefs.accent);
        Self { job, step: Step::Ask, installed: install::installed(), desktop: false, error: None, logo: crate::icon::logo_texture(ctx) }
    }

    fn start(&mut self, ctx: &egui::Context, job: Job) {
        let (desktop, ctx, (tx, rx)) = (self.desktop, ctx.clone(), channel());
        self.error = None;
        self.step = Step::Working(rx);
        std::thread::spawn(move || {
            let _ = tx.send(match job {
                Job::Install => install::install(desktop).map(Some),
                Job::Uninstall => install::uninstall().map(|()| None),
            });
            ctx.request_repaint();
        });
    }

    fn ask(&mut self, ui: &mut Ui) {
        let p = colors();
        let installing = self.job == Job::Install;
        let up_to_date = self.installed.as_ref().is_some_and(|v| !update::is_newer(update::CURRENT, v));
        if installing && self.installed.is_none() {
            ui.allocate_ui(vec2(SWITCH_WIDTH, 0.0), |ui| {
                if widgets::switch_row(ui, None, "Shortcut on the desktop", None, self.desktop, true).clicked() {
                    self.desktop = !self.desktop;
                }
            });
            ui.add_space(14.0);
        }
        if installing && up_to_date {
            ui.label(RichText::new("dust is up to date.").color(p.text).font(ty::TITLE.font()));
            ui.add_space(18.0);
        } else if installing {
            let label = if self.installed.is_some() { "Update dust" } else { "Install dust" };
            if widgets::pill(ui, label, None, true).clicked() {
                self.start(ui.ctx(), Job::Install);
            }
            ui.add_space(10.0);
        }
        if !installing || self.installed.is_some() {
            if widgets::pill(ui, "Uninstall dust", None, !installing).clicked() {
                self.start(ui.ctx(), Job::Uninstall);
            }
            ui.add_space(10.0);
            ui.label(RichText::new("Your settings and history stay.").color(p.faint).font(ty::SMALL.font()));
        }
        if let Some(e) = &self.error {
            ui.add_space(12.0);
            ui.label(RichText::new(e).color(p.danger));
        }
    }

    fn done(&self, ui: &mut Ui, exe: Option<&PathBuf>) {
        let said = match exe {
            Some(_) if self.installed.is_some() => "dust is updated.",
            Some(_) => "dust is installed.",
            None => "dust is uninstalled.",
        };
        ui.label(RichText::new(said).color(colors().text).font(ty::TITLE.font()));
        ui.add_space(18.0);
        if widgets::pill(ui, if exe.is_some() { "Open dust" } else { "Close" }, None, true).clicked() {
            if let Some(Err(e)) = exe.map(|exe| std::process::Command::new(exe).spawn()) {
                log_warn!("opening dust: {e}");
            }
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl eframe::App for Setup {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if let Step::Working(rx) = &self.step
            && let Ok(result) = rx.try_recv()
        {
            self.step = match result {
                Ok(exe) => Step::Done(exe),
                Err(e) => {
                    self.error = Some(e);
                    Step::Ask
                }
            };
        }
        titlebar::show(ui, false);
        let p = colors();
        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.sidebar).inner_margin(20)).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(44.0);
                ui.add(egui::Image::from_texture((self.logo.id(), Vec2::splat(metrics::LOGO))));
                ui.add_space(10.0);
                let (rect, _) = ui.allocate_exact_size(vec2(200.0, 56.0), Sense::hover());
                widgets::wordmark(ui.painter(), rect.center(), egui::Align2::CENTER_CENTER, ty::DISPLAY);
                ui.label(RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION"))).color(p.dim).font(ty::META.font()));
                ui.add_space(30.0);
                match &self.step {
                    Step::Ask => self.ask(ui),
                    Step::Working(_) => {
                        ui.spinner();
                    }
                    Step::Done(exe) => self.done(ui, exe.as_ref()),
                }
            });
        });
    }
}
