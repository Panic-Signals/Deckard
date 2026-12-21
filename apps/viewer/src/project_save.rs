//! Saving the project: Save, Save As and Save a Copy, and the dialog that says why one
//! failed.

use crate::App;
use eframe::egui;
use std::path::{Path, PathBuf};

/// How saving the open project goes.
#[derive(Default)]
pub(crate) struct Saving {
    /// The opened file was copied to `.bak` before the first save.
    backed_up: bool,
    /// The save that failed, until its dialog is answered.
    pub(crate) failed: Option<Failed>,
    /// How the last save under a name typed on the controller went.
    pub(crate) named: deckard_surface::NamingView,
}

pub(crate) struct Failed {
    path: PathBuf,
    pub(crate) error: String,
    /// It was Save a Copy.
    copy: bool,
    /// Windows seems to keep DECKARD out of the folder.
    blocked: bool,
}

/// Whether `error` is how Windows' Controlled folder access turns a write down: access
/// denied (5), or file not found (2) for a file being made in a folder that is there.
pub(crate) fn looks_blocked(error: &str, folder_there: bool) -> bool {
    folder_there && ["(os error 5)", "(os error 2)"].iter().any(|code| error.contains(code))
}

impl App {
    fn project_dialog(&self, name: String) -> rfd::FileDialog {
        let dialog = rfd::FileDialog::new().add_filter("Maschine project", &["mxprj"]).set_file_name(name);
        match self.project_dir() {
            Some(dir) => dialog.set_directory(dir),
            None => dialog,
        }
    }

    /// The project wasn't written to `path`: say so in the status and a dialog.
    fn save_failed(&mut self, path: &Path, error: String, copy: bool, folder_there: bool) {
        self.status = format!("{}: {error}", if copy { "copy not saved" } else { "not saved" });
        let blocked = cfg!(windows) && looks_blocked(&error, folder_there);
        self.saving.failed = Some(Failed { path: path.to_path_buf(), error, copy, blocked });
    }

    pub(crate) fn save(&mut self) {
        let loops = self.store_loops(None);
        self.store_plugin_states();
        self.store_screen();
        let Some(doc) = self.doc.clone() else { return };
        // A new project has no file yet.
        let Some(path) = doc.borrow().path().map(Path::to_path_buf) else { return self.save_as() };
        let backup = path.with_extension("mxprj.bak");
        if !self.saving.backed_up {
            if let Err(e) = std::fs::copy(&path, &backup) {
                // (Not found is then the project's own file, moved or deleted.)
                return self.save_failed(&path, format!("backup {}: {e}", backup.display()), false, path.exists());
            }
            self.saving.backed_up = true;
        }
        let r = doc.borrow_mut().save_as(&path);
        match r {
            Ok(()) => self.status = format!("saved {} (previous version: {})", path.display(), backup.display()),
            Err(e) => self.save_failed(&path, e, false, path.parent().is_some_and(Path::is_dir)),
        }
        self.status += &loops;
    }

    /// Save under a new name, which becomes the project's file.
    pub(crate) fn save_as(&mut self) {
        if self.doc.is_none() {
            return;
        }
        let name = self.path.as_ref().and_then(|p| p.file_name()).map_or("Project.mxprj".into(), |n| n.to_string_lossy().into_owned());
        if let Some(path) = self.project_dialog(name).save_file() {
            self.save_project_to(&path);
        }
    }

    pub(crate) fn save_project_to(&mut self, path: &Path) {
        let Some(doc) = self.doc.clone() else { return };
        let loops = self.store_loops(Some(path));
        self.store_plugin_states();
        self.store_screen();
        let r = doc.borrow_mut().save_as(path);
        match r {
            Ok(()) => {
                self.path = Some(path.to_path_buf());
                self.saving.backed_up = true;
                self.remember(path);
                self.status = format!("saved as {}", path.display());
            }
            Err(e) => self.save_failed(path, e, false, path.parent().is_some_and(Path::is_dir)),
        }
        self.status += &loops;
    }

    /// Write the project to another file, keeping this one open.
    pub(crate) fn save_copy_as(&mut self) {
        if self.doc.is_none() {
            return;
        }
        if let Some(path) = self.project_dialog("Copy.mxprj".into()).save_file() {
            self.save_copy_to(&path);
        }
    }

    pub(crate) fn save_copy_to(&mut self, path: &Path) {
        let Some(doc) = self.doc.clone() else { return };
        let loops = self.store_loops(Some(path));
        self.store_plugin_states();
        let r = doc.borrow().to_bytes().and_then(|b| std::fs::write(path, b).map_err(|e| format!("{}: {e}", path.display())));
        match r {
            Ok(()) => self.status = format!("saved a copy as {}", path.display()),
            Err(e) => self.save_failed(path, e, true, path.parent().is_some_and(Path::is_dir)),
        }
        self.status += &loops;
    }
}

/// The dialog for a save that failed, while there is one.
pub(crate) fn show(app: &mut App, ctx: &egui::Context) {
    let Some(failed) = &app.saving.failed else { return };
    let copy = failed.copy;
    let (mut elsewhere, mut close) = (false, false);
    egui::Modal::new(egui::Id::new("save-failed")).show(ctx, |ui| {
        crate::layout::fit_dialog(ui, |ui| {
            crate::layout::dialog_style(ui);
            ui.set_width(420.0);
            ui.heading(if copy { "The copy wasn't saved" } else { "The project wasn't saved" });
            let name = failed.path.file_name().unwrap_or(failed.path.as_os_str()).to_string_lossy();
            ui.label(format!("DECKARD couldn't write \"{name}\". Your project is still open here, with its changes."));
            ui.add(egui::Label::new(egui::RichText::new(&failed.error).weak()).wrap());
            if failed.blocked {
                ui.label(
                    "Windows may be keeping DECKARD out of this folder. Save to another one, or allow DECKARD in Windows Security > \
                     Virus & threat protection > Ransomware protection > Allow an app through Controlled folder access.",
                );
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                elsewhere = ui.button("Save Somewhere Else…").clicked();
                close = ui.button("Close").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        })
    });
    if elsewhere || close {
        app.saving.failed = None;
    }
    match (elsewhere, copy) {
        (true, true) => app.save_copy_as(),
        (true, false) => app.save_as(),
        _ => {}
    }
}
