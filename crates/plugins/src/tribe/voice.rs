//! One Tribe voice: a sine, triangle, square or saw oscillator, a pitch modulator that sweeps or wobbles it, and a
//! decay. A new hit replaces the one before it at once.

use std::f64::consts::TAU;

/// The oscillator's wave.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Wave {
    Sine,
    Triangle,
    Square,
    Saw,
}

/// What shapes the pitch modulation.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum ModType {
    Saw,
    Square,
    Triangle,
    SampleHold,
    Noise,
    Envelope,
}

/// The knob settings a voice plays with, in real units.
#[derive(Clone, Copy)]
pub(super) struct Patch {
    pub wave: Wave,
    /// 20..12000, at note 60.
    pub hz: f64,
    pub mod_type: ModType,
    /// The modulator's rate, 0.05..5000 Hz ([`lfo_hz`] of the Speed knob).
    pub mod_hz: f64,
    /// The envelope's rate ([`env_rate`] of the Speed knob).
    pub env_rate: f64,
    /// -1..1.
    pub mod_depth: f64,
    /// Seconds to fall 60 dB.
    pub decay_s: f64,
}

/// Below this amplitude (-90 dB) a slot is finished.
const FLOOR: f64 = 3.162_277_660_168_379_5e-5;
/// The hardware works on the square root of the frequency: both the Pitch knob and the modulator add
/// to it, and the frequency is the square of the sum. Every recorded sweep fits that to within a few
/// Hz, at pitches from 33 Hz to 8.8 kHz.
///
/// The pitch in Hz (at note 60) for the Pitch knob at `v` (0..1): `(5.59 + 88.05 v^2)^2`, 31 Hz to
/// 8.77 kHz. Recorded on the hardware's 0..127: 32.79 Hz at 5, 76.29 at 24, 261.09 at 44, 1945.5 at
/// 84, 3243.5 at 97, 6247.9 at 116 and 8767.6 at 127, all within 0.2% of the curve.
pub(super) fn pitch_hz(v: f64) -> f64 {
    (5.59 + 88.05 * v * v).powi(2)
}

/// How far a depth of -1..1 moves the square root of the frequency: the knob squared, with its sign.
/// Recorded on the hardware, whose depth runs to 63: 6.87 at 17 and 29.2 at 35, at every pitch.
pub(super) fn depth_root(depth: f64) -> f64 {
    94.3 * depth * depth.abs()
}

/// The lowest the modulator can push the pitch, as the square root of 17.6 Hz. A downward swing
/// larger than the pitch doesn't pass through zero: the hardware's oscillator idles there until the
/// swing lets go.
const FLOOR_ROOT: f64 = 4.195;

/// The frequency in Hz of a `hz` pitch with the modulator at `m` of the depth's swing.
pub(super) fn swept_hz(hz: f64, depth: f64, m: f64) -> f64 {
    let root = hz.max(0.0).sqrt();
    (root + depth_root(depth) * m).max(FLOOR_ROOT.min(root)).powi(2)
}

/// How fast the envelope runs, as `1 / T` per second, for the Speed knob at `v` (0..1): it is a
/// straight ramp (of the square root of the frequency) that lands on the pitch after `T` seconds. The
/// envelope keeps its own time and not the modulator's Hz. Recorded on the hardware, whose speed runs
/// 0 to 127: `T` was 6.35 s at 0, 5.1 s at 11, 2.0 s at 37, 0.35 s at 65, 117 ms at 82, 53 ms at 94
/// and about 9 ms at 119. Above the low end each step is 6.6% faster; the bottom levels off.
pub(super) fn env_rate(v: f64) -> f64 {
    (0.0531 + (0.04464 * (8.128 * v).exp()).powf(1.5)).powf(2.0 / 3.0)
}

/// The modulator's rate in Hz for the Speed knob at `v` (0..1). Fitted to recordings of the hardware,
/// whose speed runs 0 to 127: the triangle took 0.70 s a cycle at 37 and 36.5 ms at 65, and ran at
/// 0.10 Hz at 11; the noise's pulsing gives 558 Hz at 94. Each step is 11% faster. Nothing above 94
/// is measured, and the fit would pass 5 kHz at 115, so it is held there.
pub(super) fn lfo_hz(v: f64) -> f64 {
    (0.0321 * 10f64.powf(5.728 * v)).min(5000.0)
}

/// How far past the swing sample-and-hold's random values reach, either way, before they are held at
/// it: on the recordings about a fifth of the steps sit at the full swing.
const HOLD_REACH: f64 = 1.5;

/// How far the Noise modulator throws the oscillator's phase, in radians rms, for a depth of -1..1.
/// Fitted to recordings of the hardware, whose depth runs to 63: the hiss was 13 dB under the tone at
/// 17, level with it at 35, and had replaced it at 62.
pub(super) fn hiss_radians(depth: f64) -> f64 {
    1.79 * depth.abs().powf(1.6)
}
/// Where in its cycle the oscillator starts: a quarter in, the top of a sine or triangle.
const START_PHASE: f64 = 0.25;
/// ln(1000): a 60 dB fall.
const LN_60DB: f64 = 6.908;

/// The correction that rounds off a step at phase 0, so a square or saw aliases less. `t` is the
/// phase (0..1) and `dt` the phase step per sample.
fn blep(t: f64, dt: f64) -> f64 {
    if t < dt {
        let x = t / dt;
        2.0 * x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}

/// One hit in flight.
#[derive(Clone, Copy, Default)]
struct Slot {
    note: u8,
    /// Current level: the hit's gain times the decay so far.
    amp: f64,
    /// Oscillator phase, 0..1.
    phase: f64,
    /// Modulator phase in cycles.
    mod_phase: f64,
    /// How far through its sweep the envelope is: 0 at the hit, 1 when it lands.
    env: f64,
    /// The current random value, for sample-and-hold.
    held: f64,
}

impl Slot {
    fn sounding(&self) -> bool {
        self.amp > FLOOR
    }
}

/// A drum voice.
pub(super) struct Voice {
    sample_rate: f64,
    slot: Slot,
    rng: u64,
}

impl Voice {
    pub fn new(sample_rate: f64) -> Voice {
        Voice { sample_rate, slot: Slot::default(), rng: 0x9E37_79B9_7F4A_7C15 }
    }

    /// A random value in -1..1 from the voice's xorshift.
    fn random(&mut self) -> f64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        (self.rng >> 11) as f64 / (1u64 << 53) as f64 * 2.0 - 1.0
    }

    /// Start (or restart) at `note`; `gain` is the hit's level (accent).
    pub fn trigger(&mut self, note: u8, gain: f32) {
        // A hit that is still ringing stops dead, as on the hardware: the new one's pop covers the join.
        let held = self.random();
        self.slot = Slot {
            note,
            amp: gain as f64,
            // A sine or triangle starts at its peak, as measured on the hardware: the level steps
            // straight to full, which is a small pop. (The square starts high anyway; the saw
            // starts from zero.)
            phase: START_PHASE,
            mod_phase: 0.0,
            env: 0.0,
            held,
        };
    }

    /// One mono sample. `fm` is the partner's sample scaled by Cross Mod (0 = none).
    pub fn tick(&mut self, patch: &Patch, fm: f32) -> f32 {
        if !self.slot.sounding() {
            return 0.0;
        }
        self.tick_slot(patch, fm as f64) as f32
    }

    fn tick_slot(&mut self, p: &Patch, fm: f64) -> f64 {
        let sr = self.sample_rate;
        let mut s = self.slot;
        let m = match p.mod_type {
            // The repeating shapes swing both ways about the pitch and start at the top. The triangle
            // is as recorded on the hardware; the saw and square are assumed to match it.
            ModType::Saw => 1.0 - 2.0 * s.mod_phase.fract(),
            ModType::Square => {
                if s.mod_phase.fract() < 0.5 {
                    1.0
                } else {
                    -1.0
                }
            }
            ModType::Triangle => 4.0 * (s.mod_phase.fract() - 0.5).abs() - 1.0,
            // Noise doesn't move the pitch: see `jitter` below.
            ModType::Noise => 0.0,
            ModType::Envelope => (1.0 - s.env).max(0.0),
            ModType::SampleHold => (HOLD_REACH * s.held).clamp(-1.0, 1.0),
        };
        let swept = swept_hz(p.hz, p.mod_depth, m);
        let hz = swept * 2f64.powf((s.note as f64 - 60.0) / 12.0) * (1.0 + 8.0 * fm);
        let hz = hz.abs().clamp(1.0, 0.45 * sr);
        // Noise, as measured on the hardware: the pitch stays put and the oscillator is read a random
        // distance off its phase, new every sample, so the tone keeps its pitch under a layer of hiss.
        // The distance swells and fades as a triangle twice in each cycle of the speed, full at the
        // hit; the sum of two random values gives the recorded spread (0.816 is its rms).
        let jitter = if p.mod_type == ModType::Noise && p.mod_depth != 0.0 {
            let swell = (1.0 - 2.0 * (2.0 * s.mod_phase).fract()).abs();
            hiss_radians(p.mod_depth) * swell * (self.random() + self.random()) / 0.816 / TAU
        } else {
            0.0
        };
        let at = (s.phase + jitter).rem_euclid(1.0);
        let x = match p.wave {
            Wave::Sine => (TAU * at).sin(),
            Wave::Triangle => {
                if at < 0.25 {
                    4.0 * at
                } else if at < 0.75 {
                    2.0 - 4.0 * at
                } else {
                    4.0 * at - 4.0
                }
            }
            Wave::Square => {
                let dt = hz / sr;
                let half = (at + 0.5).fract();
                (if at < 0.5 { 1.0 } else { -1.0 }) + blep(at, dt) - blep(half, dt)
            }
            // Shifted so a hit starts from zero: the saw has no peak to start on without a second jump.
            Wave::Saw => {
                let t = (at + 0.25).fract();
                2.0 * t - 1.0 - blep(t, hz / sr)
            }
        };
        let out = x * s.amp;

        s.phase = (s.phase + hz / sr).fract();
        let before = s.mod_phase;
        s.mod_phase += p.mod_hz / sr;
        if p.mod_type == ModType::Envelope && s.env < 1.0 {
            s.env += p.env_rate / sr;
        }
        if p.mod_type == ModType::SampleHold && s.mod_phase.floor() > before.floor() {
            s.held = self.random();
        }
        s.amp *= (-LN_60DB / (p.decay_s * sr)).exp();
        self.slot = s;
        out
    }

    pub fn reset(&mut self) {
        self.slot = Slot::default();
    }

    #[cfg(test)]
    pub fn sounding(&self) -> bool {
        self.slot.sounding()
    }
}
