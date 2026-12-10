//! One Tribe voice: a sine, triangle, square or saw oscillator, a pitch modulator that sweeps or wobbles it, and a
//! decay. Two internal slots let a retrigger fade the old hit out while the new one starts.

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
    /// 0.1..5000.
    pub mod_hz: f64,
    /// -1..1; full depth swings the pitch by `DEPTH_HZ`.
    pub mod_depth: f64,
    /// Seconds to fall 60 dB.
    pub decay_s: f64,
}

/// Below this amplitude (-90 dB) a slot is finished.
const FLOOR: f64 = 3.162_277_660_168_379_5e-5;
/// Seconds a retriggered voice takes to fade out.
const FADE_S: f64 = 0.002;
/// Hz of pitch swing at full depth (at note 60): the modulator adds to the frequency, it doesn't
/// multiply it, so a low drum can start far above its pitch and fall. Measured on the hardware at half
/// depth (1323 Hz above a 104 Hz pitch); that the knob is linear is assumed.
const DEPTH_HZ: f64 = 2650.0;
/// The envelope's sweep, measured on the hardware at its slowest speed: it falls as
/// `(1 - t / T)^ENV_CURVE` and lands on the pitch at `T = ENV_CYCLES / speed` seconds (6.95 s at
/// 0.1 Hz). That `T` shrinks in step with the speed is assumed.
const ENV_CYCLES: f64 = 0.695;
const ENV_CURVE: f64 = 1.7;
/// New random values per second for the Noise modulator, the same at any sample rate.
const NOISE_HZ: f64 = 32_000.0;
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
    /// Modulator phase in cycles (for the envelope, total time times `mod_hz`).
    mod_phase: f64,
    /// The current random value, for sample-and-hold and for noise.
    held: f64,
    /// Noise only: progress toward the next random value, 0..1.
    noise_clock: f64,
    /// 1 while playing, falling to 0 once retriggered.
    fade: f64,
    fading: bool,
}

impl Slot {
    fn sounding(&self) -> bool {
        self.amp > FLOOR && self.fade > 0.0
    }
}

/// A drum voice.
pub(super) struct Voice {
    sample_rate: f64,
    slots: [Slot; 2],
    cur: usize,
    rng: u64,
}

impl Voice {
    pub fn new(sample_rate: f64) -> Voice {
        Voice { sample_rate, slots: [Slot::default(); 2], cur: 0, rng: 0x9E37_79B9_7F4A_7C15 }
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
        // An interrupted hit fades out; the new one starts at once, with its pop.
        let old = self.cur;
        if self.slots[old].sounding() {
            self.slots[old].fading = true;
        }
        self.cur = 1 - old;
        let held = self.random();
        self.slots[self.cur] = Slot {
            note,
            amp: gain as f64,
            // A sine or triangle starts at its peak, as measured on the hardware: the level steps
            // straight to full, which is a small pop. (The square starts high anyway; the saw
            // starts from zero.)
            phase: START_PHASE,
            mod_phase: 0.0,
            held,
            noise_clock: 0.0,
            fade: 1.0,
            fading: false,
        };
    }

    /// One mono sample. `fm` is the partner's sample scaled by Cross Mod (0 = none).
    pub fn tick(&mut self, patch: &Patch, fm: f32) -> f32 {
        let mut out = 0.0;
        for i in 0..2 {
            if self.slots[i].sounding() {
                out += self.tick_slot(i, patch, fm as f64);
            }
        }
        out as f32
    }

    fn tick_slot(&mut self, i: usize, p: &Patch, fm: f64) -> f64 {
        let sr = self.sample_rate;
        let mut s = self.slots[i];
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
            // Hiss whose amount falls away once per cycle of the speed.
            ModType::Noise => s.held * (1.0 - s.mod_phase.fract()),
            ModType::Envelope => (1.0 - s.mod_phase / ENV_CYCLES).max(0.0).powf(ENV_CURVE),
        };
        let hz = (p.hz + DEPTH_HZ * p.mod_depth * m) * 2f64.powf((s.note as f64 - 60.0) / 12.0) * (1.0 + 8.0 * fm);
        let hz = hz.abs().clamp(1.0, 0.45 * sr);
        let x = match p.wave {
            Wave::Sine => (TAU * s.phase).sin(),
            Wave::Triangle => {
                if s.phase < 0.25 {
                    4.0 * s.phase
                } else if s.phase < 0.75 {
                    2.0 - 4.0 * s.phase
                } else {
                    4.0 * s.phase - 4.0
                }
            }
            Wave::Square => {
                let dt = hz / sr;
                let half = (s.phase + 0.5).fract();
                (if s.phase < 0.5 { 1.0 } else { -1.0 }) + blep(s.phase, dt) - blep(half, dt)
            }
            // Shifted so a hit starts from zero: the saw has no peak to start on without a second jump.
            Wave::Saw => {
                let t = (s.phase + 0.25).fract();
                2.0 * t - 1.0 - blep(t, hz / sr)
            }
        };
        let out = x * s.amp * s.fade;

        s.phase = (s.phase + hz / sr).fract();
        let before = s.mod_phase;
        s.mod_phase += p.mod_hz / sr;
        match p.mod_type {
            ModType::SampleHold if s.mod_phase.floor() > before.floor() => s.held = self.random(),
            ModType::Noise => {
                s.noise_clock += (NOISE_HZ / sr).min(1.0);
                if s.noise_clock >= 1.0 {
                    s.noise_clock -= 1.0;
                    s.held = self.random();
                }
            }
            _ => {}
        }
        s.amp *= (-LN_60DB / (p.decay_s * sr)).exp();
        if s.fading {
            s.fade -= 1.0 / (FADE_S * sr);
        }
        self.slots[i] = s;
        out
    }

    pub fn reset(&mut self) {
        self.slots = [Slot::default(); 2];
    }

    #[cfg(test)]
    pub fn sounding(&self) -> bool {
        self.slots.iter().any(Slot::sounding)
    }
}
