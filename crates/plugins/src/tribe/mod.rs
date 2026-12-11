//! Tribe: a drum-synth voice with a side-chain partner.
//!
//! One voice (sine, triangle, square or saw, a pitch modulator, a decay) that a partner on the side-chain can
//! ring-modulate and frequency-modulate, then Low Boost, the Decimator, level and pan, and a delay whose
//! two sides feed each other. Accent sets how far apart accented hits (velocity 110 and up) and the rest
//! sit, as the drum part of an ER-1 does (its manual's levels: 127 and 30 at full Accent).

mod delay;
#[cfg(test)]
mod delay_tests;
mod grain;
#[cfg(test)]
mod grain_tests;
#[cfg(test)]
mod tests;
mod tone;
#[cfg(test)]
mod tone_tests;
mod voice;
#[cfg(test)]
mod voice_tests;

use crate::Transport;
use crate::native::{Class, Engine, Page, Param};
use crate::replicant::{step, time_text};
use delay::{CrossDelay, SYNC_STEPS, synced_seconds};
use grain::{GrainShifter, grain_seconds, interval_seconds, interval_steps};
use tone::{Decimator, LowBoost, bit_depth, hold_hz};
use voice::{ModType, Patch, Voice, Wave};

pub static CLASS: Class = Class {
    cid: *b"DECKARD:Tribe001",
    name: "Tribe",
    instrument: true,
    params: PARAMS,
    pages: PAGES,
    make: |sr| Box::new(Tribe::new(sr)),
    scope: false,
};

// Parameter ids (saved in projects: never renumber).
pub(crate) const WAVE: u32 = 1;
pub(crate) const PITCH: u32 = 2;
pub(crate) const MOD_TYPE: u32 = 3;
pub(crate) const MOD_SPEED: u32 = 4;
pub(crate) const MOD_DEPTH: u32 = 5;
pub(crate) const DECAY: u32 = 6;
pub(crate) const LEVEL: u32 = 7;
pub(crate) const PAN: u32 = 8;
pub(crate) const ACCENT: u32 = 9;
pub(crate) const RING: u32 = 20;
pub(crate) const CROSS: u32 = 21;
pub(crate) const LOW_BOOST: u32 = 30;
pub(crate) const DECIM_FREQ: u32 = 31;
pub(crate) const DECIM_BITS: u32 = 32;
pub(crate) const GRAIN_SPEED: u32 = 50;
pub(crate) const GRAIN_BALANCE: u32 = 51;
pub(crate) const DELAY_DEPTH: u32 = 40;
pub(crate) const DELAY_TIME: u32 = 41;
pub(crate) const DELAY_SYNC: u32 = 42;

const fn p(id: u32, name: &'static str, short: &'static str, default: f64, steps: i32) -> Param {
    Param { id, name, short, default, steps, centred: false }
}

static PARAMS: &[Param] = &[
    p(WAVE, "Wave", "WAVE", 0.0, 3),
    p(PITCH, "Pitch", "PITCH", 0.2516, 0),
    p(MOD_TYPE, "Mod Type", "TYPE", 1.0, 5),
    p(MOD_SPEED, "Mod Speed", "SPEED", 0.74, 0),
    Param { centred: true, ..p(MOD_DEPTH, "Mod Depth", "DEPTH", 0.65, 0) },
    p(DECAY, "Decay", "DECAY", 0.5, 0),
    p(LEVEL, "Level", "LEVEL", 0.8, 0),
    Param { centred: true, ..p(PAN, "Pan", "PAN", 0.5, 0) },
    p(ACCENT, "Accent", "ACCENT", 0.5, 0),
    p(RING, "Ring Mod", "RING", 0.0, 0),
    p(CROSS, "Cross Mod", "CROSS", 0.0, 0),
    p(LOW_BOOST, "Low Boost", "LOW BOOST", 0.0, 0),
    p(DECIM_FREQ, "Decimator Freq", "DECIM FRQ", 0.0, 0),
    p(DECIM_BITS, "Decimator Bits", "DECIM BIT", 0.0, 0),
    p(DELAY_DEPTH, "Delay Depth", "DEPTH", 0.0, 0),
    p(DELAY_TIME, "Delay Time", "TIME", 0.6529, 0),
    p(DELAY_SYNC, "Delay Sync", "SYNC", 0.0, 1),
    p(GRAIN_SPEED, "Grain Speed", "SPEED", 0.5, 0),
    p(GRAIN_BALANCE, "Grain Balance", "BALANCE", 0.0, 0),
];

static PAGES: &[Page] = &[
    Page {
        name: "Voice",
        knobs: &[
            (WAVE, "Oscillator"),
            (PITCH, ""),
            (MOD_TYPE, "Modulation"),
            (MOD_SPEED, ""),
            (MOD_DEPTH, ""),
            (DECAY, "Amp"),
            (LEVEL, ""),
            (PAN, ""),
        ],
    },
    Page {
        name: "Partner",
        knobs: &[(RING, "Partner"), (CROSS, ""), (LOW_BOOST, "Tone"), (DECIM_FREQ, ""), (DECIM_BITS, ""), (ACCENT, "Amp")],
    },
    Page {
        name: "Delay",
        knobs: &[(DELAY_DEPTH, "Delay"), (DELAY_TIME, ""), (DELAY_SYNC, ""), (GRAIN_SPEED, "Grain"), (GRAIN_BALANCE, "")],
    },
];

const WAVES: [(Wave, &str); 4] = [(Wave::Sine, "Sine"), (Wave::Triangle, "Triangle"), (Wave::Square, "Square"), (Wave::Saw, "Saw")];
const MOD_TYPES: [(ModType, &str); 6] = [
    (ModType::Saw, "Saw"),
    (ModType::Square, "Square"),
    (ModType::Triangle, "Triangle"),
    (ModType::SampleHold, "S&H"),
    (ModType::Noise, "Noise"),
    (ModType::Envelope, "Envelope"),
];
/// How each of `SYNC_STEPS` reads, in 16th notes.
const SYNC_TEXTS: [&str; 16] = ["1/4", "1/3", "1/2", "2/3", "3/4", "1", "1.33", "1.5", "2", "2.5", "3", "4", "5", "6", "7", "8"];
/// Velocities from this up are accented (DECKARD's default step velocity is 100).
const ACCENTED: u8 = 110;
/// Time constant of the glide on Level, Pan, Ring, Cross and Grain Balance, in seconds.
const SMOOTH_SECONDS: f64 = 0.005;

fn pitch_hz(v: f64) -> f64 {
    20.0 * 600f64.powf(v)
}

/// 10 ms to 8.6 s. The top is measured: the hardware at full Decay falls 7 dB a second.
fn decay_seconds(v: f64) -> f64 {
    0.01 * 860f64.powf(v)
}

fn free_seconds(v: f64) -> f64 {
    0.005 * 400f64.powf(v)
}

/// Hz with two decimals under 10, none under 1000, then kHz to three figures.
fn hz_text(hz: f64) -> String {
    if hz >= 9995.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else if hz >= 999.5 {
        format!("{:.2} kHz", hz / 1000.0)
    } else if hz >= 9.995 {
        format!("{hz:.0} Hz")
    } else {
        format!("{hz:.2} Hz")
    }
}

/// A count of 16th-note steps: whole numbers plain, fractions to two decimals.
fn steps_text(steps: f64) -> String {
    if steps.fract() == 0.0 { format!("{steps:.0}") } else { format!("{steps:.2}") }
}

/// A value gliding toward its target, one sample at a time.
#[derive(Clone, Copy, Default)]
struct Glide {
    now: f32,
    target: f32,
}

impl Glide {
    fn next(&mut self, k: f32) -> f32 {
        self.now += (self.target - self.now) * k;
        // Land on the target rather than creep toward it in subnormals.
        if (self.target - self.now).abs() < 1e-6 {
            self.now = self.target;
        }
        self.now
    }
}

pub struct Tribe {
    patch: Patch,
    level: f64,
    pan: f64,
    accent: f32,
    low_boost: f32,
    decim_freq: f32,
    decim_bits: f32,
    delay_depth: f32,
    delay_time: f64,
    sync: bool,
    grain_speed: f64,
    /// Left and right gain (from Level and Pan), Ring and Cross.
    gains: [Glide; 2],
    ring: Glide,
    cross: Glide,
    grain_balance: Glide,
    /// The glides' per-sample step.
    smooth: f32,
    /// Until the first block (and after a reset), knob changes land at once.
    started: bool,
    voice: Voice,
    boost: LowBoost,
    decimator: Decimator,
    grain: GrainShifter,
    delay: CrossDelay,
}

impl Tribe {
    pub fn new(sr: f64) -> Tribe {
        let mut t = Tribe {
            patch: Patch {
                wave: Wave::Sine,
                hz: 100.0,
                mod_type: ModType::Envelope,
                mod_hz: 10.0,
                env_rate: 1.0,
                mod_depth: 0.0,
                decay_s: 0.2,
            },
            level: 0.0,
            pan: 0.5,
            accent: 0.5,
            low_boost: 0.0,
            decim_freq: 0.0,
            decim_bits: 0.0,
            delay_depth: 0.0,
            delay_time: 0.0,
            sync: false,
            grain_speed: 0.5,
            gains: [Glide::default(); 2],
            ring: Glide::default(),
            cross: Glide::default(),
            grain_balance: Glide::default(),
            smooth: (1.0 - (-1.0 / (SMOOTH_SECONDS * sr)).exp()) as f32,
            started: false,
            voice: Voice::new(sr),
            boost: LowBoost::new(sr),
            decimator: Decimator::new(sr),
            grain: GrainShifter::new(sr),
            delay: CrossDelay::new(sr),
        };
        for p in PARAMS {
            t.set_param(p.id, p.default);
        }
        t
    }

    /// The gains' targets from Level and Pan (equal-power pan).
    fn set_gains(&mut self) {
        let a = self.pan * std::f64::consts::FRAC_PI_2;
        let g = self.level * self.level;
        self.gains[0].target = (g * a.cos()) as f32;
        self.gains[1].target = (g * a.sin()) as f32;
    }

    fn snap(&mut self) {
        for g in self.gains.iter_mut().chain([&mut self.ring, &mut self.cross, &mut self.grain_balance]) {
            g.now = g.target;
        }
    }
}

impl Engine for Tribe {
    fn set_param(&mut self, id: u32, value: f64) {
        if !value.is_finite() {
            return;
        }
        let v = value.clamp(0.0, 1.0);
        match id {
            WAVE => self.patch.wave = WAVES[step(v, 3)].0,
            PITCH => self.patch.hz = pitch_hz(v),
            MOD_TYPE => self.patch.mod_type = MOD_TYPES[step(v, 5)].0,
            MOD_SPEED => (self.patch.mod_hz, self.patch.env_rate) = (voice::lfo_hz(v), voice::env_rate(v)),
            MOD_DEPTH => self.patch.mod_depth = (v - 0.5) * 2.0,
            DECAY => self.patch.decay_s = decay_seconds(v),
            LEVEL => {
                self.level = v;
                self.set_gains();
            }
            PAN => {
                self.pan = v;
                self.set_gains();
            }
            ACCENT => self.accent = v as f32,
            RING => self.ring.target = v as f32,
            CROSS => self.cross.target = v as f32,
            LOW_BOOST => self.low_boost = v as f32,
            DECIM_FREQ => self.decim_freq = v as f32,
            DECIM_BITS => self.decim_bits = v as f32,
            DELAY_DEPTH => self.delay_depth = v as f32,
            DELAY_TIME => self.delay_time = v,
            DELAY_SYNC => self.sync = step(v, 1) == 1,
            GRAIN_SPEED => self.grain_speed = v,
            GRAIN_BALANCE => self.grain_balance.target = v as f32,
            _ => {}
        }
        if !self.started {
            self.snap();
        }
    }

    fn text(&self, id: u32, v: f64) -> String {
        let v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 0.0 };
        match id {
            WAVE => WAVES[step(v, 3)].1.into(),
            PITCH => hz_text(pitch_hz(v)),
            MOD_TYPE => MOD_TYPES[step(v, 5)].1.into(),
            // The envelope keeps its own time: show how long its sweep takes.
            MOD_SPEED if self.patch.mod_type == ModType::Envelope => time_text(1.0 / voice::env_rate(v)),
            MOD_SPEED => hz_text(voice::lfo_hz(v)),
            MOD_DEPTH => match ((v - 0.5) * 200.0).round() as i64 {
                0 => "0".into(),
                d => format!("{d:+}"),
            },
            DECAY => time_text(decay_seconds(v)),
            PAN => match ((v - 0.5) * 200.0).round() as i64 {
                0 => "C".into(),
                d if d < 0 => format!("{}L", -d),
                d => format!("{d}R"),
            },
            DECIM_FREQ if v <= 0.0 => "Off".into(),
            DECIM_FREQ => hz_text(hold_hz(v as f32)),
            DECIM_BITS if v <= 0.0 => "Off".into(),
            DECIM_BITS => format!("{:.1} bit", bit_depth(v as f32)),
            DELAY_TIME if self.sync => SYNC_TEXTS[step(v, SYNC_STEPS.len() - 1)].into(),
            DELAY_TIME => time_text(free_seconds(v)),
            DELAY_SYNC => ["Off", "On"][step(v, 1)].into(),
            GRAIN_SPEED => steps_text(interval_steps(v)),
            GRAIN_BALANCE if v <= 0.0 => "Off".into(),
            _ => format!("{:.0} %", v * 100.0),
        }
    }

    fn note_on(&mut self, pitch: u8, velocity: u8) {
        let a = self.accent;
        let gain = if velocity >= ACCENTED { (100.0 + 27.0 * a) / 127.0 } else { (100.0 - 70.0 * a) / 127.0 };
        self.voice.trigger(pitch, gain);
        self.grain.hit();
    }

    fn note_off(&mut self, _pitch: u8) {}

    fn reset(&mut self) {
        self.voice.reset();
        self.boost.reset();
        self.decimator.reset();
        self.grain.reset();
        self.delay.reset();
        self.snap();
        self.started = false;
    }

    fn has_sidechain(&self) -> bool {
        true
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], transport: &Transport) {
        self.process_sc(left, right, None, transport);
    }

    fn process_sc(&mut self, left: &mut [f32], right: &mut [f32], sidechain: Option<(&[f32], &[f32])>, transport: &Transport) {
        self.started = true;
        let seconds = if self.sync {
            synced_seconds(step(self.delay_time, SYNC_STEPS.len() - 1), transport.tempo)
        } else {
            free_seconds(self.delay_time)
        };
        let grain_every = interval_seconds(self.grain_speed, transport.tempo);
        let grain_len = grain_seconds(self.grain_speed);
        let k = self.smooth;
        for (n, (out_l, out_r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
            // The partner, in mono; a broken sample counts as silence.
            let partner = sidechain.map(|(l, r)| {
                let p = 0.5 * (l.get(n).copied().unwrap_or(0.0) + r.get(n).copied().unwrap_or(0.0));
                if p.is_finite() { p } else { 0.0 }
            });
            let (ring, cross) = (self.ring.next(k), self.cross.next(k));
            let mut x = self.voice.tick(&self.patch, partner.map_or(0.0, |p| cross * p));
            if let Some(p) = partner {
                x *= (1.0 - ring) + ring * p;
            }
            x = self.boost.tick(x, self.low_boost);
            x = self.decimator.tick(x, self.decim_freq, self.decim_bits);
            x = self.grain.tick(x, self.grain_balance.next(k), grain_every, grain_len);
            let (l, r) = (x * self.gains[0].next(k), x * self.gains[1].next(k));
            (*out_l, *out_r) = self.delay.tick(l, r, self.delay_depth, seconds);
        }
    }
}
