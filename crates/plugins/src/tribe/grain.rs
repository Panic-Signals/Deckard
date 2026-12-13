//! Tribe's Grain Shifter: it records a tempo-synced slice of the voice and plays that slice over and
//! over until it records the next. Fitted to a recording of iElectribe at 120 BPM, one hit at every
//! fourth Speed: each setting has its own slice length and its own sampling interval. Slices are
//! cut on time wherever the wave is, and each join glides from the level the last pass ended on, so it
//! doesn't click.

/// The longest slice kept, in seconds; a longer one asked for by a slow tempo is cut to this.
const LONGEST_S: f64 = 4.0;
/// Seconds a join takes to glide to the new pass, as long as the recording's take to settle. Half the
/// slice when that is shorter.
const GLIDE_S: f64 = 0.005;

/// One setting of the Speed knob. Lengths are in 16th-note steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Setting {
    pub slice: f64,
    /// Half of the recording cycle: see `GrainShifter`.
    pub interval: f64,
}

/// The first knob position (of 128) of each setting. The lengths are measured. The positions are good
/// to about 3, as every fourth one was recorded.
const SETTINGS: [(usize, Setting); 15] = [
    (0, Setting { slice: 4.0, interval: 16.0 }),
    (10, Setting { slice: 4.0, interval: 6.0 }),
    (18, Setting { slice: 2.0, interval: 8.0 }),
    (30, Setting { slice: 1.5, interval: 8.0 }),
    (40, Setting { slice: 1.0, interval: 4.0 }),
    (50, Setting { slice: 0.75, interval: 4.0 }),
    (60, Setting { slice: 0.5, interval: 2.0 }),
    (70, Setting { slice: 0.375, interval: 2.0 }),
    (80, Setting { slice: 0.3125, interval: 3.0 }),
    (90, Setting { slice: 0.25, interval: 2.0 }),
    (100, Setting { slice: 0.25, interval: 1.0 }),
    (104, Setting { slice: 1.0 / 6.0, interval: 1.0 }),
    (108, Setting { slice: 0.125, interval: 1.0 }),
    (120, Setting { slice: 0.0625, interval: 1.0 }),
    (124, Setting { slice: 0.03125, interval: 1.0 }),
];

/// The Speed knob (0..1) as one of 128 positions.
pub(super) fn position(speed: f64) -> usize {
    (speed.clamp(0.0, 1.0) * 127.0).round() as usize
}

/// The setting at this Speed (0..1).
pub(super) fn setting(speed: f64) -> Setting {
    let p = position(speed);
    SETTINGS.iter().rev().find(|(first, _)| *first <= p).unwrap_or(&SETTINGS[0]).1
}

/// Seconds in a 16th-note step. A tempo of 0 or less (or not a number) counts as 120, as it does for
/// the delay; others are held to 1..=1000.
pub(super) fn step_seconds(tempo: f64) -> f64 {
    let tempo = if tempo > 0.0 { tempo.clamp(1.0, 1000.0) } else { 120.0 };
    15.0 / tempo
}

/// A cycle lasts two intervals and records twice: at its start, and one slice after its middle. Each
/// recording is heard as it goes by, then loops until the next.
pub(super) struct GrainShifter {
    sample_rate: f64,
    /// The recorded slice.
    buf: Vec<f32>,
    /// The setting this cycle runs at.
    setting: Setting,
    /// Samples in the slice and in the interval, for this cycle.
    len: usize,
    interval: usize,
    /// Samples since the cycle started.
    clock: usize,
    /// Where recording or playback is in the slice.
    pos: usize,
    recording: bool,
    /// The last sample played, or nothing after a hit: the drum's attack is not smoothed.
    last: Option<f32>,
    /// How far the last join jumped, and how many samples its glide lasts.
    jump: f32,
    glide: usize,
}

impl GrainShifter {
    pub fn new(sample_rate: f64) -> GrainShifter {
        let buf = vec![0.0; (LONGEST_S * sample_rate) as usize + 1];
        GrainShifter {
            sample_rate,
            buf,
            setting: SETTINGS[0].1,
            len: 0,
            interval: 0,
            clock: 0,
            pos: 0,
            recording: true,
            last: None,
            jump: 0.0,
            glide: 1,
        }
    }

    /// A hit: the cycle starts again, so the first slice is the start of the drum.
    pub fn hit(&mut self) {
        self.clock = 0;
        self.last = None;
    }

    /// One sample. `balance` runs from the plain voice (0) to slices only (1); `step` is
    /// `step_seconds`. A new setting starts a new cycle at the next join of the loop; a new tempo
    /// waits for the next cycle, so a tempo ramp doesn't record all the way through.
    pub fn tick(&mut self, x: f32, balance: f32, setting: Setting, step: f64) -> f32 {
        if self.clock >= 2 * self.interval || (self.pos == 0 && setting != self.setting) {
            self.clock = 0;
        }
        if self.clock == 0 {
            // The cast takes a NaN to 0; the cap keeps the sums below from overflowing.
            let samples = |steps: f64| ((steps * step * self.sample_rate).round() as usize).min(1 << 40);
            // Never empty, never longer than the buffer, and over before the next recording.
            self.len = samples(setting.slice).clamp(8, self.buf.len());
            self.interval = samples(setting.interval).max(self.len + 1);
            self.setting = setting;
        }
        if self.clock == 0 || self.clock == self.interval + self.len {
            self.pos = 0;
            self.recording = true;
        }
        if self.recording {
            self.buf[self.pos] = x;
        }
        let mut wet = self.buf[self.pos];
        if self.pos == 0 {
            self.jump = self.last.map_or(0.0, |last| last - wet);
            self.glide = ((GLIDE_S * self.sample_rate) as usize).min(self.len / 2).max(1);
        }
        if self.pos < self.glide {
            let t = self.pos as f32 / self.glide as f32;
            wet += self.jump * (0.5 + 0.5 * (std::f32::consts::PI * t).cos());
        }
        self.last = Some(wet);
        self.clock += 1;
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
            self.recording = false;
        }
        x + (wet - x) * balance
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.clock = 0;
        self.pos = 0;
        self.recording = true;
        self.last = None;
    }
}
