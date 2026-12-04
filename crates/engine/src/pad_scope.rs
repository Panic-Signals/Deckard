//! The pads' pictures (the MK3's Pad mode page): a second or so of each sound's signal
//! in the group being watched, as columns of (low, high), and where each sound's sample
//! is playing. Nothing is kept while no group is watched.

/// Columns kept of each sound: about a second at 48 kHz.
pub const COLUMNS: usize = 96;
/// The sounds watched: a group's first sixteen, one a pad.
pub const PADS: usize = 16;
/// Frames in a column.
const FRAMES: u64 = 512;

/// What the audio thread keeps: each sound's columns as a ring (the column of frame `f`
/// at `f / FRAMES % COLUMNS`), and the column being filled.
pub(crate) struct PadScope {
    group: Option<usize>,
    ring: Vec<(f32, f32)>,
    filling: [(f32, f32); PADS],
    /// The column each sound is filling.
    column: [u64; PADS],
    /// Added to an engine's time: the pictures carry on when a new engine takes over
    /// (its time starts again).
    base: u64,
}

/// What the UI reads, in [`crate::Telemetry`]: it sets `watch` (and `zones`), and the
/// audio thread fills the rest.
#[derive(Debug, Clone)]
pub struct Shown {
    /// The group whose pads are shown, if any.
    pub watch: Option<usize>,
    /// The zone of each sound whose play position is wanted.
    pub zones: [usize; PADS],
    /// The group the rest is of (`watch`, once the audio thread has seen it).
    pub group: Option<usize>,
    /// Each sound's columns, oldest first: sound `s`'s at `s * COLUMNS`.
    waves: Vec<(f32, f32)>,
    /// Where each sound's zone is playing (sample frames).
    pub heads: [Option<usize>; PADS],
}

impl Default for Shown {
    fn default() -> Shown {
        Shown { watch: None, zones: [0; PADS], group: None, waves: vec![(0.0, 0.0); PADS * COLUMNS], heads: [None; PADS] }
    }
}

impl Shown {
    /// Sound `s`'s columns, oldest first (low, high; -1 to 1).
    pub fn wave(&self, s: usize) -> &[(f32, f32)] {
        self.waves.get(s * COLUMNS..(s + 1) * COLUMNS).unwrap_or(&[])
    }
}

impl crate::SampleCache {
    /// The sample at `path` decoded, if it already is: nothing is loaded.
    pub fn loaded(&self, path: &std::path::Path) -> Option<std::sync::Arc<crate::sample::Sample>> {
        self.by_path.get(path).cloned().flatten()
    }
}

impl crate::Engine {
    /// Carry on `old`'s pads' pictures (this engine plays in its place): they don't start
    /// again. Nothing is allocated; `old` gets this engine's empty ones.
    pub(crate) fn take_pad_scope(&mut self, old: &mut crate::Engine) {
        std::mem::swap(&mut self.pad_scope, &mut old.pad_scope);
        self.pad_scope.continue_from(old.time, self.time);
    }
}

impl PadScope {
    /// The engine whose time was `was` gives way to one whose time is `now`.
    fn continue_from(&mut self, was: u64, now: u64) {
        self.base = self.base.wrapping_add(was).wrapping_sub(now);
    }

    pub(crate) fn new() -> PadScope {
        PadScope { group: None, ring: vec![(0.0, 0.0); PADS * COLUMNS], filling: [(0.0, 0.0); PADS], column: [0; PADS], base: 0 }
    }

    /// Sound `s` of group `g` made `src` (stereo, interleaved) at output frame `time`.
    #[inline]
    pub(crate) fn feed(&mut self, g: usize, s: usize, time: u64, src: &[f32]) {
        if self.group != Some(g) || s >= PADS {
            return;
        }
        let (mut lo, mut hi) = (0f32, 0f32);
        for f in src.as_chunks::<2>().0 {
            let m = (f[0] + f[1]) * 0.5;
            lo = lo.min(m);
            hi = hi.max(m);
        }
        if !(lo.is_finite() && hi.is_finite()) {
            return;
        }
        self.reach(s, self.base.wrapping_add(time) / FRAMES);
        let now = &mut self.filling[s];
        *now = (now.0.min(lo), now.1.max(hi));
    }

    /// Sound `s` is at column `to`: the one it was filling is kept, and those between
    /// are silent.
    fn reach(&mut self, s: usize, to: u64) {
        let from = self.column[s];
        // (A time before the column being filled goes into that one: nothing is lost.)
        if to <= from {
            return;
        }
        let ring = &mut self.ring[s * COLUMNS..(s + 1) * COLUMNS];
        if to - from < COLUMNS as u64 {
            ring[(from % COLUMNS as u64) as usize] = self.filling[s];
            for c in from + 1..to {
                ring[(c % COLUMNS as u64) as usize] = (0.0, 0.0);
            }
        } else {
            // (Longer ago than the picture is long.)
            ring.fill((0.0, 0.0));
        }
        self.filling[s] = (0.0, 0.0);
        self.column[s] = to;
    }

    /// Hand the columns to `t` (after a block ending at output frame `time`), and start
    /// or stop watching as it asks. Whether a group is watched.
    pub(crate) fn publish(&mut self, t: &mut Shown, time: u64) -> bool {
        let now = self.base.wrapping_add(time) / FRAMES;
        if t.watch != self.group {
            self.group = t.watch;
            self.ring.fill((0.0, 0.0));
            self.filling = [(0.0, 0.0); PADS];
            self.column = [now; PADS];
            t.waves.fill((0.0, 0.0));
            t.heads = [None; PADS];
        }
        t.group = self.group;
        if self.group.is_none() || t.waves.len() != PADS * COLUMNS {
            return false;
        }
        for s in 0..PADS {
            self.reach(s, now);
            let ring = &self.ring[s * COLUMNS..(s + 1) * COLUMNS];
            let out = &mut t.waves[s * COLUMNS..(s + 1) * COLUMNS];
            // (The ring but the column being filled, oldest first; then that one.)
            for (i, o) in out[..COLUMNS - 1].iter_mut().enumerate() {
                *o = ring[((now + 1 + i as u64) % COLUMNS as u64) as usize];
            }
            out[COLUMNS - 1] = self.filling[s];
        }
        true
    }
}

#[cfg(test)]
#[path = "pad_scope_tests.rs"]
mod tests;
