//! Tribe's Grain Shifter: it records a tempo-synced slice of the voice and plays that slice over and
//! over until it records the next. Fitted to a recording of the hardware at three Speed settings: a
//! slice lasts half the Speed's interval, the loop is cut hard with no fades (the joins are the
//! stutter), and in every run of eight slices the first and the sixth are recorded.

/// The longest slice kept, in seconds; a longer one asked for by a slow Speed or tempo is cut to this.
const LONGEST_S: f64 = 4.0;
/// Slices in one cycle, and which of them are recorded (the others repeat the last recorded one).
const CYCLE: u8 = 8;
const RECORDED: [u8; 2] = [0, 5];

/// The Speed knob (0..1) as one of 128 positions.
fn position(speed: f64) -> usize {
    (speed.clamp(0.0, 1.0) * 127.0).round() as usize
}

/// The Speed's interval in 16th-note steps (a slice is half of it): long gaps at the bottom, one step through the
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

/// The Speed's interval in seconds at this tempo. A tempo of 0 or less (or not a number) counts
/// as 120, as it does for the delay; others are held to 1..=1000.
pub(super) fn interval_seconds(speed: f64, tempo: f64) -> f64 {
    let tempo = if tempo > 0.0 { tempo.clamp(1.0, 1000.0) } else { 120.0 };
    interval_steps(speed) * 15.0 / tempo
}

/// Seconds one slice lasts at this Speed and tempo: half the interval, up to `LONGEST_S`.
pub(super) fn grain_seconds(speed: f64, tempo: f64) -> f64 {
    (interval_seconds(speed, tempo) / 2.0).min(LONGEST_S)
}

pub(super) struct GrainShifter {
    sample_rate: f64,
    /// The recorded slice.
    buf: Vec<f32>,
    /// Samples in the slice now playing.
    len: usize,
    /// Where recording or playback is in the slice.
    pos: usize,
    /// Which slice of the cycle this is.
    slice: u8,
}

impl GrainShifter {
    pub fn new(sample_rate: f64) -> GrainShifter {
        let buf = vec![0.0; (LONGEST_S * sample_rate) as usize + 1];
        GrainShifter { sample_rate, buf, len: 0, pos: 0, slice: 0 }
    }

    /// A hit: the cycle starts again, so the first slice is the start of the drum.
    pub fn hit(&mut self) {
        self.pos = 0;
        self.slice = 0;
    }

    /// One sample. `balance` runs from the plain voice (0) to slices only (1); `grain` is
    /// `grain_seconds`, taken up at the start of each slice.
    pub fn tick(&mut self, x: f32, balance: f32, grain: f64) -> f32 {
        if self.pos == 0 {
            // Never empty, never longer than the buffer (the cast takes a NaN to 0).
            self.len = ((grain * self.sample_rate).round() as usize).clamp(8, self.buf.len());
        }
        let wet = if RECORDED.contains(&self.slice) {
            // A slice being recorded is heard as it goes by.
            self.buf[self.pos] = x;
            x
        } else {
            self.buf[self.pos]
        };
        self.pos += 1;
        if self.pos >= self.len {
            self.pos = 0;
            self.slice = (self.slice + 1) % CYCLE;
        }
        x + (wet - x) * balance
    }

    pub fn reset(&mut self) {
        self.buf.fill(0.0);
        self.len = 0;
        self.pos = 0;
        self.slice = 0;
    }
}
