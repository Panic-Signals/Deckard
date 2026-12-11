//! Tribe's two tone stages: Low Boost (a low shelf into a soft clip) and the Decimator (sample-rate and
//! bit-depth reduction).

use std::f64::consts::TAU;

/// Corner of the shelf, in Hz.
const SHELF_HZ: f64 = 120.0;
/// Shelf gain at full amount, in dB.
const SHELF_DB: f64 = 18.0;
/// Filter state below this counts as silence.
const QUIET: f64 = 1e-20;
/// Decimator sample-and-hold rate at `freq` 0 and 1, in Hz.
const RATE_TOP_HZ: f64 = 48000.0;
const RATE_BOTTOM_HZ: f64 = 500.0;

/// The Decimator's sample-and-hold rate in Hz for `freq` 0..1 (above 0).
pub(super) fn hold_hz(freq: f32) -> f64 {
    RATE_TOP_HZ * (RATE_BOTTOM_HZ / RATE_TOP_HZ).powf(freq as f64)
}

/// The Decimator's bit depth, sign bit included, for `bits` 0..1 (above 0): 16 down to 2.
pub(super) fn bit_depth(bits: f32) -> f64 {
    16.0 - 14.0 * bits as f64
}

/// A low shelf followed by a tanh soft clip, both growing from nothing with `amount`.
pub(super) struct LowBoost {
    sample_rate: f64,
    /// The amount the coefficients were made for.
    amount: f32,
    /// Normalised biquad coefficients.
    b: [f64; 3],
    a: [f64; 2],
    /// Transposed direct form II state.
    z: [f64; 2],
}

impl LowBoost {
    pub fn new(sample_rate: f64) -> LowBoost {
        LowBoost { sample_rate, amount: 0.0, b: [1.0, 0.0, 0.0], a: [0.0; 2], z: [0.0; 2] }
    }

    /// `amount` 0..1. 0 returns `x` unchanged (bit-exact) and clears the filter, so it starts afresh
    /// when the amount rises again.
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        if amount <= 0.0 {
            self.z = [0.0; 2];
            return x;
        }
        if amount != self.amount {
            self.set_shelf(amount);
        }
        let xin = x as f64;
        let y = self.b[0] * xin + self.z[0];
        self.z[0] = self.b[1] * xin - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * xin - self.a[1] * y;
        // A ringing-out filter would otherwise creep through subnormals, which are slow to compute.
        for z in &mut self.z {
            if z.abs() < QUIET {
                *z = 0.0;
            }
        }
        // The drive fades out toward 0, so the clip vanishes as the shelf does.
        let d = 4.0 * (amount as f64).powi(2);
        if d < 1e-6 {
            return y as f32;
        }
        ((d * y).tanh() / d.tanh()) as f32
    }

    pub fn reset(&mut self) {
        self.z = [0.0; 2];
    }

    /// Low-shelf coefficients (RBJ cookbook, slope 1) for `amount`.
    fn set_shelf(&mut self, amount: f32) {
        self.amount = amount;
        let a = 10f64.powf(SHELF_DB * amount as f64 / 40.0);
        let w = TAU * SHELF_HZ / self.sample_rate;
        let (sw, cw) = w.sin_cos();
        let alpha = sw / 2.0 * 2f64.sqrt();
        let beta = 2.0 * a.sqrt() * alpha;
        let a0 = (a + 1.0) + (a - 1.0) * cw + beta;
        self.b = [
            a * ((a + 1.0) - (a - 1.0) * cw + beta) / a0,
            2.0 * a * ((a - 1.0) - (a + 1.0) * cw) / a0,
            a * ((a + 1.0) - (a - 1.0) * cw - beta) / a0,
        ];
        self.a = [-2.0 * ((a - 1.0) + (a + 1.0) * cw) / a0, ((a + 1.0) + (a - 1.0) * cw - beta) / a0];
    }
}

/// Sample-and-hold rate reduction and bit-depth reduction.
pub(super) struct Decimator {
    sample_rate: f64,
    /// 0..1; a new sample is taken when it reaches 1.
    phase: f64,
    held: f32,
}

impl Decimator {
    pub fn new(sample_rate: f64) -> Decimator {
        Decimator { sample_rate, phase: 1.0, held: 0.0 }
    }

    /// `freq` and `bits` 0..1, more lo-fi to the right. 0 and 0 returns `x` unchanged (bit-exact).
    pub fn tick(&mut self, x: f32, freq: f32, bits: f32) -> f32 {
        let mut y = x;
        if freq > 0.0 {
            self.phase += hold_hz(freq) / self.sample_rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
                self.held = x;
            }
            y = self.held;
        }
        if bits > 0.0 {
            // Steps per unit: one bit holds the sign.
            let levels = 2f64.powf(bit_depth(bits) - 1.0);
            y = ((y as f64 * levels).round() / levels) as f32;
        }
        y
    }

    pub fn reset(&mut self) {
        self.phase = 1.0;
        self.held = 0.0;
    }
}
