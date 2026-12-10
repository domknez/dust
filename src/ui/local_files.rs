//! Local files in the UI: the "Music folders" dialog (folders picked with the
//! system's folder picker, or dropped on it), starting the folders kept from last
//! time, the scan's progress in Settings and pages loaded again once a scan
//! brings changes.

use super::action::{Action, Actions};
use super::app::App;
use super::style::icons::Icon;
use super::style::{colors, typography as ty};
use super::widgets;
use crate::credentials;
use crate::local::{self, Local};
use crate::source::Shared;
use eframe::egui::{self, RichText, vec2};
use std::path::PathBuf;
use std::sync::Arc;

/// The local files source while it's added, and its dialog.
#[derive(Default)]
pub struct LocalFiles {
    /// The folders in use (the same source as in the logged-in sources).
    pub source: Option<Local>,
    /// The last scan whose results the pages show.
    seen: u64,
    /// "No music found" was said for these folders.
    told_empty: bool,
    pub form: Option<FoldersForm>,
}

/// The "Music folders" dialog: the folders as they'll be once saved.
#[derive(Default)]
pub struct FoldersForm {
    pub folders: Vec<PathBuf>,
}

/// The account menu's way in.
pub(super) fn connect(_app: &App) -> Option<(&'static str, Action)> {
    Some(("Add music folders…", Action::OpenFoldersForm))
}

impl App {
    /// At start: the folders kept from last time (the cache has their music at
    /// once; a scan for changes follows).
    pub(super) fn start_local(&mut self) {
        let Some(folders) = credentials::load(local::ID).and_then(|text| local::folders_from_json(&text)) else { return };
        if folders.is_empty() {
            return;
        }
        let source = Local::open(folders, self.db.clone());
        self.sources.local.source = Some(source.clone());
        self.source_ready(Arc::new(source));
    }

    pub(super) fn open_folders_form(&mut self) {
        let folders = self.sources.local.source.as_ref().map(|s| s.folders().to_vec()).unwrap_or_default();
        self.sources.local.form = Some(FoldersForm { folders });
    }

    /// Use these folders (kept for next time) and switch to them.
    pub(super) fn set_folders(&mut self, ctx: &egui::Context, folders: Vec<PathBuf>) {
        if folders.is_empty() {
            return;
        }
        if self.sources.local.source.as_ref().is_some_and(|s| s.folders() == folders.as_slice()) {
            return;
        }
        if let Err(e) = credentials::save(local::ID, &local::folders_to_json(&folders)) {
            self.toasts.error(ctx, format!("dust can't remember the folders for next time: {e}"));
        }
        if let Some(old) = &self.sources.local.source {
            old.stop();
        }
        let source = Local::open(folders, self.db.clone());
        self.sources.local = LocalFiles { source: Some(source.clone()), ..Default::default() };
        let shared: Shared = Arc::new(source);
        self.sources.add(shared.clone());
        self.switch_source(shared);
    }

    pub(super) fn rescan_local(&mut self) {
        if let Some(source) = &self.sources.local.source {
            source.rescan();
        }
    }

    /// Once a scan finishes: the pages showing the library load again (each frame).
    pub(super) fn local_tick(&mut self, ctx: &egui::Context) {
        let Some(source) = &self.sources.local.source else { return };
        let status = source.scan_status();
        if status.scanning {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        let in_use = self.client.as_ref().is_some_and(|c| c.id() == local::ID);
        if in_use && !status.scanning && status.songs == 0 && !self.sources.local.told_empty {
            self.sources.local.told_empty = true;
            self.toasts.info(ctx, "No music found in these folders");
        }
        if status.generation == self.sources.local.seen {
            return;
        }
        self.sources.local.seen = status.generation;
        if in_use {
            self.reload_library_pages();
        }
    }

    /// The source's lists and the page in view, loaded again.
    fn reload_library_pages(&mut self) {
        let Some(client) = self.client.clone() else { return };
        let library = &mut self.library;
        library.home = Default::default();
        library.followed = Default::default();
        library.favorite_albums = Default::default();
        let c = client.clone();
        library.playlists_load.start(&self.jobs, move || c.playlists());
        library.likes_load.start(&self.jobs, move || client.likes());
        let view = self.browse.view.clone();
        self.show_view(view);
    }

    /// The "Music folders" dialog, while open (call once per frame).
    pub(super) fn folders_dialog(&mut self, ctx: &egui::Context, acts: &mut Actions) {
        let Some(mut form) = self.sources.local.form.take() else { return };
        let p = colors();
        // Folders dropped on the window while it's open.
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_dir()).collect());
        for folder in dropped {
            add_folder(&mut form.folders, folder);
        }
        let mut close = false;
        let mut save = false;
        let modal = egui::Modal::new(egui::Id::unique("folders-dialog")).frame(widgets::popover_frame(ctx)).show(ctx, |ui| {
            ui.set_width(super::sources::DIALOG_WIDTH);
            egui::Frame::new().inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("MUSIC SOURCE").font(ty::OVERLINE.font()).color(p.accent));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close |= widgets::icon_button(ui, Icon::Close, 14.0, p.dim).on_hover_text("Close (Esc)").clicked();
                    });
                });
                ui.add_space(12.0);
                ui.label(RichText::new("Music folders").font(ty::SECTION_TITLE.font()).color(p.text));
                ui.add_space(6.0);
                ui.label(
                    RichText::new("Play the music in folders on this computer: MP3, FLAC, AAC/ALAC, Ogg Vorbis and WAV. Their .m3u files are your playlists.")
                        .font(ty::SECONDARY.font())
                        .color(p.dim),
                );
                ui.add_space(16.0);
                let mut remove = None;
                for (i, folder) in form.folders.iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.set_min_height(28.0);
                        folder_icon(ui, 14.0, p.dim);
                        ui.add_space(6.0);
                        let shown = folder.to_string_lossy();
                        ui.add(egui::Label::new(RichText::new(shown.as_ref()).font(ty::BODY.font()).color(p.text)).truncate())
                            .on_hover_text(shown.as_ref());
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if widgets::icon_button(ui, Icon::Close, 12.0, p.dim).on_hover_text("Remove").clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = remove {
                    form.folders.remove(i);
                }
                if form.folders.is_empty() {
                    ui.label(RichText::new("No folders yet: add one, or drop it here.").font(ty::SECONDARY.font()).color(p.faint));
                }
                ui.add_space(12.0);
                if widgets::pill(ui, "Add folder…", Some(Icon::Plus), false).clicked()
                    && let Some(folder) = rfd::FileDialog::new().set_title("Add a music folder").pick_folder()
                {
                    add_folder(&mut form.folders, folder);
                }
                ui.add_space(22.0);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let ready = !form.folders.is_empty();
                    save = ui.add_enabled_ui(ready, |ui| widgets::pill(ui, "Done", None, true)).inner.clicked();
                    close |= widgets::pill(ui, "Cancel", None, false).clicked();
                });
            });
        });
        close |= modal.should_close();
        if save {
            acts.push(Action::SetFolders(std::mem::take(&mut form.folders)));
            close = true;
        }
        if !close {
            self.sources.local.form = Some(form);
        }
    }

    /// Settings → Account while local files are in use: the folders and the scan.
    pub(super) fn local_settings(&self, ui: &mut egui::Ui, acts: &mut Actions) {
        let Some(source) = &self.sources.local.source else { return };
        let p = colors();
        ui.add_space(14.0);
        widgets::caption(ui, "MUSIC FOLDERS");
        for folder in source.folders() {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                folder_icon(ui, 13.0, p.dim);
                ui.add_space(4.0);
                ui.add(egui::Label::new(RichText::new(folder.to_string_lossy()).font(ty::BODY.font()).color(p.text)).truncate());
            });
        }
        ui.add_space(6.0);
        let status = source.scan_status();
        let line = if status.scanning {
            if status.found == 0 {
                "Looking for music…".to_string()
            } else {
                format!("Reading tags… {} of {}", status.done, status.found)
            }
        } else {
            let songs = match status.songs {
                1 => "1 track".to_string(),
                n => format!("{n} tracks"),
            };
            let songs = match status.unplayable {
                0 => songs,
                1 => format!("{songs} · 1 file dust can't play (Opus, WMA, …)"),
                n => format!("{songs} · {n} files dust can't play (Opus, WMA, …)"),
            };
            match status.unreadable {
                0 => songs,
                _ => format!("{songs} · some folders couldn't be read (a drive not plugged in?): their music is kept as it was"),
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.add_space(4.0);
            ui.add(egui::Label::new(RichText::new(line).font(ty::META.font()).color(p.dim)).wrap());
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            if widgets::pill(ui, "Change folders…", None, false).clicked() {
                acts.push(Action::ShowSettings(false));
                acts.push(Action::OpenFoldersForm);
            }
            if ui.add_enabled_ui(!status.scanning, |ui| widgets::pill(ui, "Look for changes", Some(Icon::Refresh), false)).inner.clicked() {
                acts.push(Action::RescanFolders);
            }
        });
    }
}

fn folder_icon(ui: &mut egui::Ui, size: f32, color: egui::Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), egui::Sense::hover());
    super::style::icons::paint(ui.painter(), rect, Icon::Folder, color);
}

/// Add `folder` unless it's there already, or inside one that is; one that holds
/// folders already there takes their place.
fn add_folder(folders: &mut Vec<PathBuf>, folder: PathBuf) {
    if folders.iter().any(|f| folder.starts_with(f)) {
        return;
    }
    folders.retain(|f| !f.starts_with(&folder));
    folders.push(folder);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::app::testing::TestApp;

    #[test]
    fn music_folders_become_the_source_until_removed() {
        let dir = std::env::temp_dir().join(format!("dust-ui-local-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut t = TestApp::new("");
        t.update(Action::OpenFoldersForm);
        assert!(t.app.sources.local.form.as_ref().is_some_and(|f| f.folders.is_empty()));
        t.update(Action::SetFolders(vec![dir.clone()]));
        assert_eq!(t.app.client.as_ref().map(|c| c.id()), Some(local::ID), "switched to");
        assert_eq!(credentials::load(local::ID).and_then(|f| local::folders_from_json(&f)), Some(vec![dir.clone()]));
        t.update(Action::OpenFoldersForm);
        assert_eq!(t.app.sources.local.form.as_ref().unwrap().folders, vec![dir.clone()], "the dialog starts from them");

        t.update(Action::LogOut);
        assert!(t.app.client.is_none() && t.app.sources.local.source.is_none());
        assert_eq!(credentials::load(local::ID), None);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn folders_inside_others_are_not_added_twice() {
        let mut folders = vec![PathBuf::from("/Music/Rock"), PathBuf::from("/Music/Jazz")];
        add_folder(&mut folders, PathBuf::from("/Music/Rock/Live"));
        assert_eq!(folders.len(), 2);
        add_folder(&mut folders, PathBuf::from("/Music"));
        assert_eq!(folders, vec![PathBuf::from("/Music")], "it holds both");
        add_folder(&mut folders, PathBuf::from("/Vinyl"));
        assert_eq!(folders.len(), 2);
    }
}
