//! The pitches of a sound held down live, as the piano roll lights their rows: the
//! controller's MK3 piano rolls light the same ones.

use crate::App;

impl App {
    /// The pitches of sound `s` in group `g` held down now: from the engine (pads, a MIDI
    /// keyboard), the software's own keys and a Mikro, each once, lowest first.
    pub(crate) fn held_pitches_of(&self, g: usize, s: usize) -> Vec<i64> {
        let mut held: Vec<i64> = self.held_pitches.get(&(g, s)).cloned().unwrap_or_default();
        held.extend(self.held.filter(|&(hg, hs, _)| (hg, hs) == (g, s)).map(|(_, _, p)| p));
        if let Some(mikro) = &self.mikro {
            held.extend(mikro.active_pitches(g, s));
        }
        held.sort_unstable();
        held.dedup();
        held
    }
}
