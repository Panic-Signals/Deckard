//! The scale follows a sample's key: when the focused sound's sample is analysed and
//! found to be in a key (A minor, say), the scale becomes that key's Major or Minor,
//! its root the tonic nearest the root it had.

use crate::App;
use crate::layout::{self, Act};
use deckard_model::new_sampler::ZoneMeta;

/// Main's Major and Minor: (bank, scale in it).
const MAJOR: (i64, i64) = (0, 1);
const MINOR: (i64, i64) = (0, 2);

/// The scale (root, bank, scale in it) of a zone's key, its root the tonic nearest
/// `from` (the lower of two as near): none without a key, or with one only guessed.
pub(crate) fn scale_of(meta: &ZoneMeta, from: i64) -> Option<(i64, i64, i64)> {
    let (tonic, minor) = (meta.root.filter(|_| !meta.root_guess)?, meta.key_minor?);
    // The tonic's distance from the root, −6 to +5 semitones.
    let by = (i64::from(tonic) - from + 6).rem_euclid(12) - 6;
    let root = match from + by {
        r if r < 0 => r + 12,
        r if r > 127 => r - 12,
        r => r,
    };
    let (bank, kind) = if minor { MINOR } else { MAJOR };
    Some((root, bank, kind))
}

impl App {
    /// Sound `s` of group `g` has a sample analysed as `meta`: if it's the focused
    /// sound, the scale goes to its key.
    pub(crate) fn scale_to_key(&mut self, g: usize, s: usize, meta: &ZoneMeta) {
        if (g, s) != (self.group, self.sound) {
            return;
        }
        if let Some((root, bank, kind)) = scale_of(meta, self.scale.0).filter(|k| *k != self.scale) {
            layout::apply_acts(self, vec![Act::Scale(root, bank, kind)]);
        }
    }
}
