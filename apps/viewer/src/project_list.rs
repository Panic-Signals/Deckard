//! The Projects folders, looked at again when the browser opens on projects (FILE ▸
//! PROJECTS on the controller): one copied in while DECKARD runs is listed without a
//! restart.

use crate::App;
use crate::browser::BrowseAct;

impl App {
    /// Before `act`: if it shows the projects, those copied in are listed too.
    pub(crate) fn look_for_projects(&mut self, act: &BrowseAct) {
        if !matches!(act, BrowseAct::Kind(deckard_library::Kind::Project)) {
            return;
        }
        // (Tests without a folder of their own must never list the real user's projects.)
        if cfg!(test) && self.user_dir_override.is_none() {
            return;
        }
        let user = self.user_dir();
        let m2 = user.parent().map(|p| p.join("Maschine 2"));
        self.browser.look_for_projects([Some(user), m2].into_iter().flatten().map(|d| d.join("Projects")).collect());
    }
}
