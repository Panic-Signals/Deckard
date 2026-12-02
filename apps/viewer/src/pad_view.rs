//! The pattern editor's Audition (the speaker over the sound list) and Pad view: what
//! their buttons and the Pad view's settings do. Drawn in `layout/pad_view.rs`; the
//! switches are the app's settings (`Settings::audition`, `pad_view`, `focus_pinned`).

use crate::App;

/// What the Audition and Pad View buttons and the Pad view's settings ask for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PadAct {
    /// Audition on or off.
    Audition(bool),
    /// The Pad view in place of the sound list, or the list.
    Open(bool),
    /// On Focus: Pinned, or On Trigger.
    FocusPinned(bool),
    /// A setting (`base_key`, `choke_group`, `choke_mode`, `link_group`, `link_mode`) of
    /// every selected sound.
    Setting(&'static str, i64),
    /// Every selected sound's base key moved by so many semitones.
    KeyBy(i64),
}

impl App {
    pub(crate) fn pad_act(&mut self, a: PadAct) {
        match a {
            PadAct::Audition(on) => self.settings.audition = on,
            PadAct::Open(on) => self.settings.pad_view = on,
            PadAct::FocusPinned(on) => self.settings.focus_pinned = on,
            // (Task 4.)
            PadAct::Setting(..) | PadAct::KeyBy(..) => return,
        }
        // (Tests don't write to the user's own settings.)
        if !cfg!(test) {
            self.settings.save();
        }
    }
}
