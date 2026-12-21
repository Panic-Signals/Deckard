//! Taking a plug-in instance away from the audio thread, and what it costs.
//!
//! The audio thread owns each instance while it renders it, and never waits for one
//! ([`SharedPlugin::try_audio`]). Any other thread reaches the instance in one of two
//! ways, and both are timed and named:
//!
//! - [`SharedPlugin::peek`] (or [`SharedPlugin::peek_wait`]): a moment's access, to read
//!   or set a knob of one of DECKARD's own plug-ins. The audio thread, arriving meanwhile,
//!   waits for it up to 200 µs. A hosted plug-in is read through its controller instead
//!   ([`SharedPlugin::params`]), never this way.
//! - [`SharedPlugin::park`]: exclusive, for what can't run while the plug-in processes
//!   (loading a state, a library talking to it). The audio thread stands aside at once
//!   (no wait) and skips it by design until it's given back; its notes queue meanwhile
//!   ([`SharedPlugin::audio_note_on`]). [`SharedPlugin::parked`] says why.
//!
//! A hold over [`LONG_HOLD`] is kept ([`take_long_holds`]), with where it was taken, so
//! a slow one shows up even when the audio thread didn't need the instance meanwhile;
//! `audio-stress` (the app's example) prints them.

use crate::{Plugin, SharedPlugin};
use std::mem::ManuallyDrop;
use std::panic::Location;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A hold longer than this is logged.
pub const LONG_HOLD: Duration = Duration::from_millis(1);

/// A queued note-on later than this when the instrument comes free is dropped: it would
/// sound out of time. (About four blocks at 256 frames.)
pub const NOTE_LATE: Duration = Duration::from_millis(20);

/// Why an instance is parked ([`SharedPlugin::park`]), for whoever reports a skipped block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Why {
    /// Loading a state into it: a project's, a preset's, an undo's.
    LoadState = 1,
    /// Reading its state where that needs the processor (a modulated knob set back to
    /// its base first, or one of DECKARD's own).
    SaveState,
    /// A library or preset that talks to the plug-in itself (Kontakt, Reaktor, NKS).
    Library,
    /// A tool's look inside it (the probe, examples, screenshots for the manual).
    Inspect,
    /// A test holding it.
    Test,
}

impl Why {
    pub fn label(self) -> &'static str {
        match self {
            Why::LoadState => "load its state",
            Why::SaveState => "save its state",
            Why::Library => "let a library or preset at it",
            Why::Inspect => "look inside it",
            Why::Test => "a test",
        }
    }

    /// The reason a number from `as u8` stands for (0 and others: none).
    pub fn from_u8(n: u8) -> Option<Why> {
        [Why::LoadState, Why::SaveState, Why::Library, Why::Inspect, Why::Test].into_iter().find(|w| *w as u8 == n)
    }
}

/// An instance taken by [`SharedPlugin::peek`] or [`SharedPlugin::park`]; given back
/// when dropped.
pub struct Held<'a> {
    guard: ManuallyDrop<MutexGuard<'a, Plugin>>,
    owner: &'a SharedPlugin,
    since: Instant,
    at: &'static Location<'static>,
    why: Option<Why>,
}

impl<'a> Held<'a> {
    pub(crate) fn new(
        guard: MutexGuard<'a, Plugin>,
        owner: &'a SharedPlugin,
        at: &'static Location<'static>,
        why: Option<Why>,
    ) -> Held<'a> {
        Held { guard: ManuallyDrop::new(guard), owner, since: Instant::now(), at, why }
    }
}

impl std::ops::Deref for Held<'_> {
    type Target = Plugin;
    fn deref(&self) -> &Plugin {
        &self.guard
    }
}

impl std::ops::DerefMut for Held<'_> {
    fn deref_mut(&mut self) -> &mut Plugin {
        &mut self.guard
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        let held = self.since.elapsed();
        // SAFETY: dropped once, here; not used after.
        unsafe { ManuallyDrop::drop(&mut self.guard) };
        // (Given back before the audio thread is let in again.)
        if self.why.is_some() {
            self.owner.unpark();
        }
        if held > LONG_HOLD {
            record(LongHold { name: self.owner.name().into(), at: self.at, why: self.why, held });
        }
    }
}

/// A hold longer than [`LONG_HOLD`].
#[derive(Debug, Clone)]
pub struct LongHold {
    pub name: String,
    /// The code that took the instance.
    pub at: &'static Location<'static>,
    /// Why it was parked; `None` for a [`SharedPlugin::peek`].
    pub why: Option<Why>,
    pub held: Duration,
}

impl std::fmt::Display for LongHold {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let how = self.why.map_or("peeked".to_string(), |w| format!("parked to {}", w.label()));
        let file = self.at.file().replace('\\', "/");
        write!(f, "{} {how} for {:.2} ms at {file}:{}", self.name, self.held.as_secs_f64() * 1000.0, self.at.line())
    }
}

/// The long holds not yet taken (the oldest first dropped past this many).
const KEPT: usize = 64;
static LONG_HOLDS: Mutex<Vec<LongHold>> = Mutex::new(Vec::new());

/// (Only threads other than the audio thread hold instances this way.)
fn record(hold: LongHold) {
    let Ok(mut kept) = LONG_HOLDS.lock() else { return };
    if kept.len() >= KEPT {
        kept.remove(0);
    }
    kept.push(hold);
}

/// The long holds since last asked (most recent 64; not on the audio thread).
pub fn take_long_holds() -> Vec<LongHold> {
    LONG_HOLDS.lock().map(|mut kept| std::mem::take(&mut *kept)).unwrap_or_default()
}

static NOTES_DROPPED: AtomicU64 = AtomicU64::new(0);
static NOTES_LATE: AtomicU64 = AtomicU64::new(0);

pub(crate) fn note_dropped() {
    NOTES_DROPPED.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn note_late() {
    NOTES_LATE.fetch_add(1, Ordering::Relaxed);
}

/// Note-ons since the start: dropped (their instrument was busy past [`NOTE_LATE`], or its
/// queue was full), and played late (queued while it was busy, played when it came free).
/// Counted on the audio thread without waiting.
pub fn note_counts() -> (u64, u64) {
    (NOTES_DROPPED.load(Ordering::Relaxed), NOTES_LATE.load(Ordering::Relaxed))
}

/// A fingerprint of a plug-in state, to tell whether two are the same without holding
/// the instance (not for anything adversarial).
pub(crate) fn fingerprint(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64 ^ bytes.len() as u64;
    let mut words = bytes.chunks_exact(8);
    for w in &mut words {
        h = (h ^ u64::from_le_bytes(w.try_into().unwrap())).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(29);
    }
    for &b in words.remainder() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ (h >> 31)
}

/// The fingerprint of an instance not loaded from anything yet (an empty chunk).
pub(crate) fn empty_fp() -> std::sync::Arc<AtomicU64> {
    std::sync::Arc::new(AtomicU64::new(fingerprint(&[])))
}

#[cfg(test)]
#[path = "held_tests.rs"]
mod tests;
