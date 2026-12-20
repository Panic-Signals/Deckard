//! Saving under a name typed on the controller's naming page (FILE ▸ SAVE AS and SAVE
//! COPY, and SAVE for a project with no file yet): into the user folder's Projects, where
//! the browser's PROJECTS lists it. On the Maschine+ there's no window for a file dialog,
//! so how it went is told to the controller ([`deckard_surface::NamingView`]).

use crate::App;

/// The longest name kept.
const MAX: usize = 64;

/// `name` as a file name on every computer: without `/ \ : * ? " < > |` or control
/// characters, trimmed, without dots at the end, and at most [`MAX`] characters.
pub(crate) fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).take(MAX).collect();
    kept.trim().trim_end_matches(['.', ' ']).trim().to_string()
}

impl App {
    /// Save under the name the naming page sent ([`deckard_surface::Action::SaveNamed`]).
    pub(crate) fn save_typed_name(&mut self, copy: bool, replace: bool) {
        if let Some(name) = self.surface.take_name() {
            self.save_named(&name, copy, replace);
        }
    }

    /// Save the project as `name` in the user folder's Projects: as its file, renamed to
    /// it, or as a copy. A project there already is replaced only with `replace`; until
    /// then the controller asks. Saved from the unsaved-changes question, it goes on.
    pub(crate) fn save_named(&mut self, name: &str, copy: bool, replace: bool) {
        let (typed, name) = (name, clean_name(name));
        let named = &mut self.saving.named;
        named.taken.clear();
        named.error.clear();
        if name.is_empty() {
            named.error = "type a name first".into();
            return;
        }
        let Some(doc) = self.doc.clone() else {
            named.error = "no project is open".into();
            return;
        };
        let dir = self.user_dir().join("Projects");
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.saving.named.error = format!("{}: {e}", dir.display());
            return;
        }
        let path = dir.join(format!("{name}.mxprj"));
        let its_own = doc.borrow().path() == Some(path.as_path());
        if path.exists() && !replace && !its_own {
            // (As typed: the page knows it by that.)
            self.saving.named.taken = typed.to_string();
            return;
        }
        if copy {
            self.save_copy_to(&path);
        } else {
            if let Err(e) = doc.borrow_mut().rename(deckard_doc::Target::Project, &name) {
                self.status = format!("not renamed: {e}");
            }
            self.save_project_to(&path);
        }
        // (The controller tells it: there may be no window for the dialog.)
        if let Some(failed) = self.saving.failed.take() {
            self.saving.named.error = failed.error;
            return;
        }
        self.saving.named.saved += 1;
        self.browser.add_saved(&path);
        if !copy && self.confirm.is_some() {
            // Saved: what waited on the question goes on, with nothing left to lose.
            self.confirm_choice = Some(1);
        }
    }
}
