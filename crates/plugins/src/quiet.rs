//! Whether an effect has gone silent: it's given sound and gives none back (the Native
//! Instruments effects do once their demo's 30 minutes are over). Written by the audio
//! thread, read by anyone.

use std::sync::atomic::{AtomicU64, Ordering};

/// Input above this (-50 dB) should make some sound.
const LOUD: f32 = 0.003;
/// Output under this (-120 dB) is none.
const NOTHING: f32 = 1e-6;
/// Seconds of sound in and none out, before an effect counts as silent.
const SECONDS: f64 = 5.0;

/// The frames of sound an effect has been given since it last made any.
#[derive(Default)]
pub struct Quiet(AtomicU64);

impl Quiet {
    /// A block went through: what went in, and what came out.
    pub fn heard(&self, input: (&[f32], &[f32]), output: (&[f32], &[f32])) {
        let over = |(l, r): (&[f32], &[f32]), level: f32| l.iter().chain(r).any(|x| x.abs() > level);
        if over(output, NOTHING) {
            self.0.store(0, Ordering::Relaxed);
        } else if over(input, LOUD) {
            self.0.fetch_add(input.0.len() as u64, Ordering::Relaxed);
        }
    }

    /// The frames so far, once they come to long enough at `rate` to call it silent.
    pub fn silent_for(&self, rate: f64) -> Option<u64> {
        let frames = self.0.load(Ordering::Relaxed);
        (frames as f64 >= rate * SECONDS).then_some(frames)
    }
}

#[cfg(test)]
#[path = "quiet_tests.rs"]
mod tests;
