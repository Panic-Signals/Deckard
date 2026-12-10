//! Tribe's two tone stages: Low Boost (a low shelf into a soft clip) and the Decimator (sample-rate and
//! bit-depth reduction).

use std::f64::consts::TAU;

/// Corner of the shelf, in Hz.
const SHELF_HZ: f64 = 120.0;
/// Shelf gain at full amount, in dB.
const SHELF_DB: f64 = 18.0;
/// Decimator sample-and-hold rate at `freq` 0 and 1, in Hz.
const RATE_TOP_HZ: f64 = 48000.0;
const RATE_BOTTOM_HZ: f64 = 500.0;

/// A low shelf followed by a tanh soft clip, both growing with `amount`.
#[allow(dead_code)] // Used by the instrument in a later Tribe task.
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

#[allow(dead_code)] // Used by the instrument in a later Tribe task.
impl LowBoost {
    pub fn new(sample_rate: f64) -> LowBoost {
        LowBoost { sample_rate, amount: 0.0, b: [1.0, 0.0, 0.0], a: [0.0; 2], z: [0.0; 2] }
    }

    /// `amount` 0..1. 0 returns `x` unchanged (bit-exact).
    pub fn tick(&mut self, x: f32, amount: f32) -> f32 {
        if amount <= 0.0 {
            return x;
        }
        if amount != self.amount {
            self.set_shelf(amount);
        }
        let xin = x as f64;
        let y = self.b[0] * xin + self.z[0];
        self.z[0] = self.b[1] * xin - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * xin - self.a[1] * y;
        let d = 1.0 + 3.0 * (amount as f64).powi(2);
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
#[allow(dead_code)] // Used by the instrument in a later Tribe task.
pub(super) struct Decimator {
    sample_rate: f64,
    /// 0..1; a new sample is taken when it reaches 1.
    phase: f64,
    held: f32,
}

#[allow(dead_code)] // Used by the instrument in a later Tribe task.
impl Decimator {
    pub fn new(sample_rate: f64) -> Decimator {
        Decimator { sample_rate, phase: 1.0, held: 0.0 }
    }

    /// `freq` and `bits` 0..1, more lo-fi to the right. 0 and 0 returns `x` unchanged (bit-exact).
    pub fn tick(&mut self, x: f32, freq: f32, bits: f32) -> f32 {
        let mut y = x;
        if freq > 0.0 {
            let hz = RATE_TOP_HZ * (RATE_BOTTOM_HZ / RATE_TOP_HZ).powf(freq as f64);
            self.phase += hz / self.sample_rate;
            if self.phase >= 1.0 {
                self.phase -= self.phase.floor();
                self.held = x;
            }
            y = self.held;
        }
        if bits > 0.0 {
            let levels = 2f64.powf(15.0 - 14.0 * bits as f64);
            y = ((y as f64 * levels).round() / levels) as f32;
        }
        y
    }

    pub fn reset(&mut self) {
        self.phase = 1.0;
        self.held = 0.0;
    }
}
