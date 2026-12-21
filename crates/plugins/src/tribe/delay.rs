//! Tribe's delay: two lines that feed each other, so an echo alternates between the sides.

/// The synced times, in 16th-note steps (the ER-1's sixteen).
pub(super) const SYNC_STEPS: [f64; 16] =
    [0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0, 4.0 / 3.0, 1.5, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0];
pub(super) const MAX_SECONDS: f64 = 2.0;
/// Shortest delay time, in seconds.
const MIN_SECONDS: f64 = 0.005;
/// Time constant of the delay-time slew, in seconds.
const SLEW_SECONDS: f64 = 0.05;
/// Feedback per unit of depth.
const FEEDBACK: f32 = 0.9;

/// `SYNC_STEPS[index]` steps at `tempo` BPM in seconds, halved until it is at most `MAX_SECONDS`.
/// A tempo of 0 or less (or not a number) counts as 120; others are held to 1..=1000. `index` past the
/// table's end is its last step.
pub(super) fn synced_seconds(index: usize, tempo: f64) -> f64 {
    let tempo = if tempo > 0.0 { tempo.clamp(1.0, 1000.0) } else { 120.0 };
    let mut seconds = SYNC_STEPS[index.min(SYNC_STEPS.len() - 1)] * 60.0 / tempo / 4.0;
    while seconds > MAX_SECONDS {
        seconds *= 0.5;
    }
    seconds
}

/// Two delay lines, each fed its own input plus the other line's output.
pub(super) struct CrossDelay {
    sample_rate: f64,
    lines: [Vec<f32>; 2],
    pos: usize,
    /// The slewed delay time, in seconds; `None` until the first tick.
    time: Option<f64>,
    /// The slew's per-sample step.
    slew: f64,
}

/// Below this a value written into a line counts as silence, so a dying echo ends at exactly 0.
const FLOOR: f32 = 1e-20;

impl CrossDelay {
    pub fn new(sample_rate: f64) -> CrossDelay {
        let len = (MAX_SECONDS * sample_rate) as usize + 2;
        let slew = 1.0 - (-1.0 / (SLEW_SECONDS * sample_rate)).exp();
        CrossDelay { sample_rate, lines: [vec![0.0; len], vec![0.0; len]], pos: 0, time: None, slew }
    }

    /// The dry signal plus the delay. `depth` 0..1 sets wet level and feedback together; 0 returns the
    /// input unchanged. `seconds` 0.005..=2.0.
    pub fn tick(&mut self, l: f32, r: f32, depth: f32, seconds: f64) -> (f32, f32) {
        let target = seconds.clamp(MIN_SECONDS, MAX_SECONDS);
        let time = match self.time {
            // A new delay starts at its time; only later changes glide.
            None => target,
            Some(t) => t + (target - t) * self.slew,
        };
        self.time = Some(time);

        let len = self.lines[0].len();
        let delay = time * self.sample_rate;
        let whole = delay.floor();
        let frac = (delay - whole) as f32;
        let at = |line: &[f32], back: usize| line[(self.pos + len - back % len) % len];
        let mut out = [0.0f32; 2];
        for (o, line) in out.iter_mut().zip(&self.lines) {
            let a = at(line, whole as usize);
            let b = at(line, whole as usize + 1);
            *o = a + (b - a) * frac;
        }

        let depth = depth.clamp(0.0, 1.0);
        // The signal fed back is soft-limited so a sustained loud input cannot build up.
        let fb = FEEDBACK * depth;
        let floor = |v: f32| if v.abs() < FLOOR { 0.0 } else { v };
        self.lines[0][self.pos] = floor(l + fb * out[1].tanh());
        self.lines[1][self.pos] = floor(r + fb * out[0].tanh());
        self.pos = (self.pos + 1) % len;

        if depth == 0.0 {
            return (l, r);
        }
        (l + depth * out[0], r + depth * out[1])
    }

    #[cfg(test)]
    pub(super) fn lines(&self) -> &[Vec<f32>; 2] {
        &self.lines
    }

    pub fn reset(&mut self) {
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.pos = 0;
        self.time = None;
    }
}
