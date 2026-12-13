//! Procedural vinyl surface noise and restrained lo-fi coloration.

use crate::Transport;
use crate::native::{Class, Engine, Page, Param};

const HISS: u32 = 1;
const CRACKLE: u32 = 2;
const DUST: u32 = 3;
const DENSITY: u32 = 4;
const RUMBLE: u32 = 5;
const AGE: u32 = 6;
const DRIVE: u32 = 7;
const MIX: u32 = 8;
const GAIN: u32 = 9;
const PITCH: u32 = 10;

static PARAMS: [Param; 10] = [
    Param::new(HISS, "Hiss", "HISS", 0.1, 0),
    Param::new(CRACKLE, "Crackle", "CRACKLE", 0.1, 0),
    Param::new(DUST, "Dust", "DUST", 0.5, 0),
    Param::new(DENSITY, "Density", "DENSITY", 0.2, 0),
    Param::new(RUMBLE, "Rumble", "RUMBLE", 0.1, 0),
    Param::new(AGE, "Age", "AGE", 0.2, 0),
    Param::new(DRIVE, "Drive", "DRIVE", 0.1, 0),
    Param::new(MIX, "Mix", "MIX", 0.5, 0),
    Param::new(GAIN, "Gain", "GAIN", 0.5, 0),
    Param::new(PITCH, "Pitch", "PITCH", 0.5, 0).centred(),
];

static PAGES: [Page; 2] = [
    Page {
        name: "Surface",
        knobs: &[(HISS, ""), (CRACKLE, ""), (DUST, ""), (DENSITY, ""), (PITCH, ""), (RUMBLE, ""), (AGE, ""), (GAIN, "")],
    },
    Page { name: "Character", knobs: &[(DRIVE, ""), (MIX, "")] },
];

pub(crate) fn pitch_speed(normalized: f32) -> f32 {
    let normalized = if normalized.is_finite() { normalized.clamp(0.0, 1.0) } else { 0.5 };
    2.0_f32.powf((normalized * 24.0 - 12.0) / 12.0)
}

pub(crate) fn drive_curve(sample: f32, normalized: f32) -> f32 {
    let amount = if normalized.is_finite() { normalized.clamp(0.0, 1.0) } else { 0.0 };
    if amount == 0.0 {
        return sample;
    }
    let strength = 1.0 + amount * 8.0;
    let clipped = (sample * strength).tanh() / strength.tanh();
    (sample * (1.0 - amount) + clipped * amount).clamp(-1.0, 1.0)
}

pub static CLASS: Class = Class {
    cid: *b"DECKARD:VinylEmu",
    name: "Vinyl Emulation",
    instrument: false,
    live_only: false,
    params: &PARAMS,
    pages: &PAGES,
    make: |sample_rate| Box::new(VinylEmulation::new(sample_rate)),
    scope: false,
};

#[derive(Clone, Copy)]
pub(crate) struct Random {
    state: u32,
}

impl Random {
    pub(crate) const fn new(seed: u32) -> Self {
        Self { state: if seed == 0 { 1 } else { seed } }
    }

    pub(crate) fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    pub(crate) fn next_bipolar(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    fn next_unit(&mut self) -> f32 {
        self.next_u32() as f32 / u32::MAX as f32
    }
}

#[derive(Clone, Copy)]
pub(crate) struct OnePole {
    coefficient: f32,
    state: f32,
}

impl OnePole {
    pub(crate) fn low_pass(sample_rate: f32, cutoff: f32) -> Self {
        let coefficient = 1.0 - (-std::f32::consts::TAU * cutoff / sample_rate.max(1.0)).exp();
        Self { coefficient: coefficient.clamp(0.0001, 1.0), state: 0.0 }
    }

    pub(crate) fn process(&mut self, input: f32) -> f32 {
        self.state += self.coefficient * (input - self.state);
        self.state
    }

    pub(crate) fn reset(&mut self) {
        self.state = 0.0;
    }
}

pub(crate) struct ParameterRamp {
    current: f32,
    target: f32,
    remaining: u32,
    step: f32,
}

impl ParameterRamp {
    pub(crate) fn new(current: f32, target: f32, samples: u32) -> Self {
        let samples = samples.max(1);
        Self { current, target, remaining: samples, step: (target - current) / samples as f32 }
    }

    pub(crate) fn next(&mut self) -> f32 {
        if self.remaining != 0 {
            self.current = (self.current + self.step).clamp(0.0, 1.0);
            self.remaining -= 1;
            if self.remaining == 0 {
                self.current = self.target.clamp(0.0, 1.0);
            }
        }
        self.current
    }

    fn set_target(&mut self, target: f32, samples: u32) {
        self.target = target.clamp(0.0, 1.0);
        self.remaining = samples.max(1);
        self.step = (self.target - self.current) / self.remaining as f32;
    }

    fn reset_to(&mut self, value: f32) {
        self.current = value;
        self.target = value;
        self.remaining = 0;
        self.step = 0.0;
    }
}

#[derive(Clone, Copy)]
pub(crate) struct EventEnvelope {
    level: f32,
    decay: f32,
}

impl EventEnvelope {
    pub(crate) fn new(level: f32, decay: f32) -> Self {
        Self { level, decay: decay.clamp(0.0, 1.0) }
    }

    pub(crate) fn next(&mut self) -> f32 {
        let output = self.level;
        self.level *= self.decay;
        if self.level < 1.0e-6 {
            self.level = 0.0;
        }
        output
    }

    fn trigger(&mut self, level: f32) {
        self.level = (self.level + level).min(4.0);
    }
}

pub struct VinylEmulation {
    sample_rate: f32,
    params: [f32; 10],
    configured: [f32; 10],
    ramps: [ParameterRamp; 10],
    random: [Random; 4],
    hiss_filter: [OnePole; 2],
    rumble_filter: [OnePole; 2],
    age_filter: [OnePole; 2],
    crackle: [EventEnvelope; 2],
    dust: [EventEnvelope; 2],
}

impl VinylEmulation {
    pub fn new(sample_rate: f64) -> Self {
        let sr = sample_rate as f32;
        Self {
            sample_rate: sr,
            params: PARAMS.map(|param| param.default as f32),
            configured: PARAMS.map(|param| param.default as f32),
            ramps: PARAMS.map(|param| ParameterRamp::new(param.default as f32, param.default as f32, 1)),
            random: [Random::new(0x1234_5678), Random::new(0x8765_4321), Random::new(0x1357_9bdf), Random::new(0x2468_ace1)],
            hiss_filter: [OnePole::low_pass(sr, 8_000.0), OnePole::low_pass(sr, 8_000.0)],
            rumble_filter: [OnePole::low_pass(sr, 120.0), OnePole::low_pass(sr, 120.0)],
            age_filter: [OnePole::low_pass(sr, 18_000.0), OnePole::low_pass(sr, 18_000.0)],
            crackle: [EventEnvelope::new(0.0, 0.985); 2],
            dust: [EventEnvelope::new(0.0, 0.94); 2],
        }
    }

    fn reset_state(&mut self) {
        self.params = self.configured;
        for (ramp, &value) in self.ramps.iter_mut().zip(&self.configured) {
            ramp.reset_to(value);
        }
        self.random = [Random::new(0x1234_5678), Random::new(0x8765_4321), Random::new(0x1357_9bdf), Random::new(0x2468_ace1)];
        for filter in self.hiss_filter.iter_mut().chain(self.rumble_filter.iter_mut()).chain(self.age_filter.iter_mut()) {
            filter.reset();
        }
        self.crackle = [EventEnvelope::new(0.0, 0.985); 2];
        self.dust = [EventEnvelope::new(0.0, 0.94); 2];
    }
}

impl Engine for VinylEmulation {
    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(slot) = PARAMS.iter().position(|param| param.id == id) {
            let target = if value.is_finite() { value.clamp(0.0, 1.0) as f32 } else { 0.0 };
            self.configured[slot] = target;
            self.ramps[slot].set_target(target, (self.sample_rate * 0.02) as u32);
        }
    }

    fn text(&self, id: u32, value: f64) -> String {
        match id {
            GAIN => format!("{:.1} dB", (value as f32 * 24.0 - 12.0)),
            PITCH => format!("{:.1} st", (value as f32 * 24.0 - 12.0)),
            _ => format!("{:.0} %", value * 100.0),
        }
    }

    fn note_on(&mut self, _: u8, _: u8) {}
    fn note_off(&mut self, _: u8) {}
    fn reset(&mut self) {
        self.reset_state();
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: &Transport) {
        if self.ramps[7].target <= 0.0 && self.ramps[7].current <= 0.0 {
            return;
        }
        for (left_sample, right_sample) in left.iter_mut().zip(right.iter_mut()) {
            for (param, ramp) in self.params.iter_mut().zip(&mut self.ramps) {
                *param = ramp.next();
            }
            let mix = self.params[7];
            let output_gain = 10.0_f32.powf((self.params[8] * 24.0 - 12.0) / 20.0);
            let speed = pitch_speed(self.params[9]);
            let crackle_decay = 0.985_f32.powf(speed).clamp(0.0, 1.0);
            let dust_decay = 0.94_f32.powf(speed).clamp(0.0, 1.0);
            let age_cut = (18_000.0 * (1.0 - 0.8 * self.params[5])).clamp(1_000.0, 18_000.0);
            let age_coeff = 1.0 - (-std::f32::consts::TAU * age_cut / self.sample_rate.max(1.0)).exp();
            for (channel, sample) in [&mut *left_sample, &mut *right_sample].into_iter().enumerate() {
                self.age_filter[channel].coefficient = age_coeff.clamp(0.0001, 1.0);
                self.crackle[channel].decay = crackle_decay;
                self.dust[channel].decay = dust_decay;
                let dry = *sample;
                let hiss = self.hiss_filter[channel].process(self.random[0].next_bipolar()) * self.params[0] * 0.025;
                if self.random[1].next_unit() < (self.params[3] * 0.002 * speed).min(1.0) {
                    self.crackle[channel].trigger(self.random[1].next_unit() * 0.7 + 0.1);
                }
                if self.random[2].next_unit() < (self.params[3] * 0.00025 * speed).min(1.0) {
                    self.dust[channel].trigger(self.random[2].next_unit() * 1.5 + 0.3);
                }
                let rumble = self.rumble_filter[channel].process(self.random[3].next_bipolar()) * self.params[4] * 0.08;
                let texture =
                    hiss + self.crackle[channel].next() * self.params[1] * 0.3 + self.dust[channel].next() * self.params[2] * 0.2 + rumble;
                let mut wet = self.age_filter[channel].process(dry) + texture;
                wet = drive_curve(wet, self.params[6]);
                *sample = (dry * (1.0 - mix) + wet * mix) * output_gain;
            }
        }
    }
}
