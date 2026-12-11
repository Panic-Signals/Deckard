//! Tribe's Grain Shifter: at a tempo-synced interval it records a very short piece of the voice and
//! plays that piece over and over until the next one is recorded.

/// The longest grain, in seconds (Speed at its lowest).
const LONGEST_S: f64 = 0.1;
/// The shortest grain, in seconds (Speed at its highest).
const SHORTEST_S: f64 = 0.002;
/// Seconds of fade at each end of a grain, so the loop doesn't click.
const EDGE_S: f64 = 0.0005;

/// The Speed knob (0..1) as one of 128 positions.
fn position(speed: f64) -> usize {
    (speed.clamp(0.0, 1.0) * 127.0).round() as usize
}

/// 16th-note steps between recordings at this Speed: long gaps at the bottom, one step through the
/// middle, then fractions of a step from 9/10 down to 1/10.
pub(super) fn interval_steps(speed: f64) -> f64 {
    match position(speed) {
        0..=1 => 128.0,
        2..=5 => 32.0,
        6..=9 => 16.0,
        10..=13 => 12.0,
        14..=21 => 8.0,
        22..=25 => 6.0,
        26..=33 => 4.0,
        34..=37 => 3.0,
        38..=41 => 8.0 / 3.0,
        42..=49 => 2.0,
        50..=53 => 4.0 / 3.0,
        54..=83 => 1.0,
        s => 0.9 - 0.04 * ((s - 84) * 21 / 44) as f64,
    }
}

/// Seconds between recordings at this Speed and tempo. A tempo of 0 or less (or not a number) counts
/// as 120, as it does for the delay; others are held to 1..=1000.
pub(super) fn interval_seconds(speed: f64, tempo: f64) -> f64 {
    let tempo = if tempo > 0.0 { tempo.clamp(1.0, 1000.0) } else { 120.0 };
    interval_steps(speed) * 15.0 / tempo
}

/// Seconds of sound a grain holds: shorter as Speed rises.
pub(super) fn grain_seconds(speed: f64) -> f64 {
    LONGEST_S * (SHORTEST_S / LONGEST_S).powf(speed.clamp(0.0, 1.0))
}

pub(super) struct GrainShifter {
    sample_rate: f64,
    /// The grain, already faded at both ends.
    buf: Vec<f32>,
    /// Samples in the current grain (0 before the first recording).
    len: usize,
    /// Where recording or playback is in the grain.
    pos: usize,
    recording: bool,
    /// Samples since the last recording started.
    clock: f64,
    /// The last grain sample played.
    last: f32,
    /// A new recording cuts the old grain off mid-swing: the size of that jump, and how many samples
    /// are left of the ramp that smooths it away.
    jump: f32,
    heal: usize,
    fresh: bool,
}

impl GrainShifter {
    pub fn new(sample_rate: f64) -> GrainShifter {
        let buf = vec![0.0; (LONGEST_S * sample_rate) as usize + 1];
        GrainShifter { sample_rate, buf, len: 0, pos: 0, recording: false, clock: 0.0, last: 0.0, jump: 0.0, heal: 0, fresh: false }
    }

    /// A hit: record from here, so the grain is the start of the drum.
    pub fn hit(&mut self) {
        self.clock = f64::INFINITY;
    }

    /// One sample. `balance` runs from the plain voice (0) to grains only (1); `interval` and `grain`
    /// are `interval_seconds` and `grain_seconds`.
    pub fn tick(&mut self, x: f32, balance: f32, interval: f64, grain: f64) -> f32 {
        if self.clock >= interval * self.sample_rate {
            self.clock = 0.0;
            // No longer than the gap to the next recording, and never empty.
            let len = (grain.min(interval) * self.sample_rate) as usize;
            self.len = len.clamp(8, self.buf.len());
            self.pos = 0;
            self.recording = true;
            self.fresh = true;
        }
        self.clock += 1.0;
        if self.len == 0 {
            return x;
        }
        let edge = ((EDGE_S * self.sample_rate) as usize).clamp(1, self.len / 4);
        let fade_out = ((self.len - self.pos) as f32 / edge as f32).min(1.0);
        let mut wet = if self.recording {
            let fade_in = ((self.pos + 1) as f32 / edge as f32).min(1.0);
            self.buf[self.pos] = x * fade_in * fade_out;
            // The first pass keeps its attack.
            x * fade_out
        } else {
            self.buf[self.pos]
        };
        if self.fresh {
            self.fresh = false;
            self.jump = self.last - wet;
            self.heal = edge;
        }
        if self.heal > 0 {
            wet += self.jump * self.heal as f32 / edge as f32;
            self.heal -= 1;
        }
        self.last = wet;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
            self.recording = false;
        }
        x + (wet - x) * balance
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.len = 0;
        self.pos = 0;
        self.recording = false;
        self.clock = 0.0;
        self.last = 0.0;
        self.jump = 0.0;
        self.heal = 0;
        self.fresh = false;
    }
}
