//! Renaming on the controller: its Pattern and Scene pages and Pad mode, with SHIFT,
//! type a new name for the focused pattern, scene, group or sound on the naming page,
//! and the app renames it as the window's Rename does (one undo step).

use crate::App;
use crate::layout::{self, Act};
use deckard_doc::Target;
use deckard_surface::ColorOf;

impl App {
    /// The name the controller typed ([`deckard_surface::Action::Rename`]).
    pub(crate) fn rename_from_controller(&mut self, of: ColorOf) {
        let name = self.surface.take_rename().unwrap_or_default();
        self.rename_focused(of, name);
    }

    /// Rename the focused pattern, scene, group or sound `name` (trimmed; empty, none).
    pub(crate) fn rename_focused(&mut self, of: ColorOf, name: String) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let g = self.group;
        let target = match of {
            ColorOf::Pattern => Target::Pattern(g, self.pattern),
            ColorOf::Scene => Target::Scene(self.scene),
            ColorOf::Group => Target::Group(g),
            ColorOf::Sound => Target::Sound(g, self.sound),
        };
        layout::apply_acts(self, vec![Act::Rename(target, name.to_string())]);
    }
}
