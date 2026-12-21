//! Scale Lock: with Fold to Scale on, the controller moves notes along the scale. The
//! Events and Step pages' PITCH knob, and the 4-D encoder's up and down in Keyboard
//! mode, move each note a step of the scale rather than a semitone, as dragging a note
//! a row does in the folded piano roll. An octave (SHIFT) stays twelve semitones, and a
//! chromatic scale moves by semitones.

use crate::App;
use deckard_lua_host::api::scales::in_scale;

/// `pitch` moved `steps` steps of a scale (`is_in` says which pitches it has; down,
/// negative). A pitch outside it goes first to the nearest one of it that way. It stops
/// at the last of the scale's pitches inside 0..=127.
pub(crate) fn along(is_in: impl Fn(i64) -> bool, pitch: i64, steps: i64) -> i64 {
    let dir = steps.signum();
    let mut at = pitch;
    for _ in 0..steps.abs() {
        match (1..=12).map(|k| at + dir * k).take_while(|p| (0..=127).contains(p)).find(|&p| is_in(p)) {
            Some(p) => at = p,
            None => break,
        }
    }
    at
}

impl App {
    /// How the controller moves a pitch by so much: along the scale with Fold to Scale
    /// on, unless by a whole number of octaves; otherwise by semitones.
    pub(crate) fn pitch_mover(&self) -> impl Fn(i64, i64) -> i64 + use<> {
        let (root, bank, kind) = self.scale;
        let lock = self.settings.scale_fold && (bank, kind) != (0, 0);
        move |pitch, by| {
            if lock && by % 12 != 0 { along(|p| in_scale(bank, kind, root, p), pitch, by) } else { (pitch + by).clamp(0, 127) }
        }
    }
}
