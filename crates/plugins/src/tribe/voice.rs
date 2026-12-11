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
/// Hz of pitch swing at full depth (at note 60): the modulator adds to the frequency, it doesn't
/// multiply it, so a low drum can start far above its pitch and fall. The knob follows a steep curve,
/// `depth^DEPTH_CURVE`. Fitted to recordings of the hardware, whose depth runs to 63: a swing of
/// 168 Hz at 17, 1367 Hz at 35 and 7623 Hz at 63.
const DEPTH_HZ: f64 = 7600.0;
const DEPTH_CURVE: f64 = 2.9;
/// The lowest the modulator can push the pitch. A downward swing larger than the pitch doesn't pass
/// through zero: the hardware's oscillator idles at 17.6 Hz until the swing lets go.
const FLOOR_HZ: f64 = 17.6;

/// The pitch swing in Hz for a depth of -1..1.
pub(super) fn swing_hz(depth: f64) -> f64 {
    DEPTH_HZ * depth.signum() * depth.abs().powf(DEPTH_CURVE)
}

/// The envelope's sweep: it falls as `(1 - t / T)^ENV_CURVE` (close to a parabola) and lands on the
/// pitch after `T` seconds.
const ENV_CURVE: f64 = 1.9;

/// How fast the envelope runs, as `1 / T` per second, for the Speed knob at `v` (0..1). The envelope
/// keeps its own time and not the modulator's Hz. Fitted to recordings of the hardware, whose speed
/// runs 0 to 127: `T` was 7.5 s at 0, 5.8 s at 11, 2.3 s at 37, 0.40 s at 65, 62 ms at 94 and 13 ms
/// at 119. Above the low end each step is 6.6% faster; the bottom levels off.
pub(super) fn env_rate(v: f64) -> f64 {
    const BLEND: f64 = 1.4;
    let fast = 0.039 * (8.128 * v).exp();
    (0.1153f64.powf(BLEND) + fast.powf(BLEND)).powf(1.0 / BLEND)
}

/// The modulator's rate in Hz for the Speed knob at `v` (0..1). Fitted to recordings of the hardware,
/// whose speed runs 0 to 127: sample-and-hold stepped 1.4 times a second at 37 and 27 times at 65,
/// and the noise pulsed twice a cycle at rates that give 0.085 Hz at 11, 1.25 Hz at 37, 26.5 Hz at 65
/// and 558 Hz at 94. Each step is 11% faster. Nothing above 94 is measured, and the fit would pass
/// 5 kHz at 114, so it is held there.
pub(super) fn lfo_hz(v: f64) -> f64 {
    (0.0271 * 10f64.powf(5.842 * v)).min(5000.0)
}

/// Where sample-and-hold's random values fall, as a share of the swing: recorded steps ran from below
/// the pitch (a third of them down at the floor) to above the full swing (a fifth held at it).
const HOLD_RANGE: (f64, f64) = (-0.9, 1.4);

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
            ModType::Saw => 1.0 - s.mod_phase.fract(),
            ModType::Square => {
                if s.mod_phase.fract() < 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            ModType::Triangle => 1.0 - (2.0 * s.mod_phase.fract() - 1.0).abs(),
            ModType::SampleHold => s.held,
            // Noise doesn't move the pitch: see `jitter` below.
            ModType::Noise => 0.0,
            ModType::Envelope => (1.0 - s.env).max(0.0).powf(ENV_CURVE),
        };
        let swing = swing_hz(p.mod_depth) * m;
        // Sample-and-hold, as recorded: the sign of the depth makes no difference, and a step never
        // goes above the full swing.
        let swept = match p.mod_type {
            ModType::SampleHold => {
                let share = HOLD_RANGE.0 + (HOLD_RANGE.1 - HOLD_RANGE.0) * (s.held + 1.0) / 2.0;
                (p.hz + swing_hz(p.mod_depth).abs() * share.min(1.0)).max(FLOOR_HZ.min(p.hz))
            }
            _ => (p.hz + swing).max(FLOOR_HZ.min(p.hz)),
        };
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
