//! The selection follows the play range: moving the start or the end of the zone (or
//! take) being edited selects what is between them, so nothing outside stays selected.

use super::*;

impl App {
    /// After `field` of `t` was set: when it's an end of the play range of the zone the
    /// Sampling view shows, the selection becomes that range (as when a sample comes up:
    /// not a selection made by hand).
    pub(crate) fn selection_follows_play_range(&mut self, t: Target, field: &str) {
        if !field.starts_with("play_range/") {
            return;
        }
        let Some(last) = self.sampling.len().checked_sub(1) else { return };
        let Some(doc) = self.doc.clone() else { return };
        let doc = doc.borrow();
        let Some((_, zone, shown, _)) = edited(doc.project(), (self.group, self.sound, self.zone)) else { return };
        if shown != t {
            return;
        }
        let (a, b) = shown_play(&zone, last as i64);
        let (a, b) = (a.clamp(0, last as i64) as usize, b.clamp(0, last as i64) as usize);
        self.sampling.selection = (a < b).then_some((a, b + 1));
        self.sampling.selected = false;
    }
}
