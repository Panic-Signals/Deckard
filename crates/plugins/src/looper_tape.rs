//! The Looper's tape (docs/superpowers/specs/2026-12-01-looper-design.md): a loop of
//! stereo frames with one head that reads and writes, and the motor that sets its speed.

/// How long the fades at a loop's seam, a jump and a pass's edges take.
pub(crate) const FADE_SECONDS: f64 = 0.005;

/// How a pass meets what the loop holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    /// Added to it.
    Overdub,
    /// In its place.
    Replace,
    /// Added to it, what was there fading each time round.
    Tape,
}

/// The loop. Its room is taken when it is made: nothing here allocates after that.
pub(crate) struct Tape {
    frames: Vec<[f32; 2]>,
    /// Frames of the first pass so far (not a loop until closed).
    recorded: usize,
    /// The loop's length; 0 with no loop.
    len: usize,
    /// The head, in frames from the loop's start.
    read: f64,
    /// A jump under way: where the head was (still moving), and the frames of fade left.
    from: f64,
    fading: usize,
    fade: usize,
    /// How much earlier than the head a dub is written (the latency made up for).
    offset: usize,
}

impl Tape {
    /// A tape with room for `seconds` at `sample_rate`.
    pub fn new(sample_rate: f64, seconds: f64) -> Tape {
        let room = (sample_rate * seconds).round().max(1.0) as usize;
        let fade = ((FADE_SECONDS * sample_rate) as usize).max(1);
        Tape { frames: vec![[0.0; 2]; room], recorded: 0, len: 0, read: 0.0, from: 0.0, fading: 0, fade, offset: 0 }
    }

    pub fn capacity(&self) -> usize {
        self.frames.len()
    }

    /// The loop's length in frames: 0 with none (a first pass still open is none yet).
    pub fn len(&self) -> usize {
        self.len
    }

    /// Frames the first pass has so far.
    pub fn recorded(&self) -> usize {
        self.recorded
    }

    pub fn clear(&mut self) {
        (self.recorded, self.len, self.read, self.fading) = (0, 0, 0.0, 0);
    }

    /// First pass: one more frame. False when the tape is full.
    pub fn record(&mut self, x: [f32; 2]) -> bool {
        if self.len > 0 || self.recorded >= self.frames.len() {
            return false;
        }
        self.frames[self.recorded] = x;
        self.recorded += 1;
        true
    }

    /// Close the first pass as a loop of `len` frames (silence past what was recorded),
    /// faded at its two ends so the seam doesn't click. The head goes to its start.
    pub fn close(&mut self, len: usize) {
        let len = len.min(self.frames.len());
        if len == 0 {
            return self.clear();
        }
        for f in &mut self.frames[self.recorded.min(len)..len] {
            *f = [0.0; 2];
        }
        self.len = len;
        self.recorded = 0;
        let fade = self.fade.min(len / 2);
        for i in 0..fade {
            let g = i as f32 / fade as f32;
            for f in [i, len - 1 - i] {
                self.frames[f] = self.frames[f].map(|v| v * g);
            }
        }
        (self.read, self.fading) = (0.0, 0);
    }

    /// The loop at `at` frames, read between its frames (Catmull-Rom).
    fn at(&self, at: f64) -> [f32; 2] {
        let n = self.len;
        let i = at.floor();
        let t = (at - i) as f32;
        let i = i as usize % n;
        let f = |k: usize| self.frames[(i + n + k - 1) % n];
        let (a, b, c, d) = (f(0), f(1), f(2), f(3));
        std::array::from_fn(|ch| {
            let (a, b, c, d) = (a[ch], b[ch], c[ch], d[ch]);
            b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
        })
    }

    /// One frame at the head, which then moves on by `rate` frames (round the loop).
    pub fn play(&mut self, rate: f64) -> [f32; 2] {
        if self.len == 0 {
            return [0.0; 2];
        }
        let n = self.len as f64;
        let mut y = self.at(self.read);
        if self.fading > 0 {
            let g = self.fading as f32 / self.fade as f32;
            let old = self.at(self.from);
            y = std::array::from_fn(|ch| y[ch] * (1.0 - g) + old[ch] * g);
            self.from = (self.from + rate).rem_euclid(n);
            self.fading -= 1;
        }
        self.read = (self.read + rate).rem_euclid(n);
        y
    }

    /// Write `x` over the frames the head is about to pass at `rate` (call before
    /// [`Tape::play`]), as `mode` says. `keep`: what Tape leaves of the old; `edge`: the
    /// pass's own fade in and out, 0..1.
    pub fn dub(&mut self, x: [f32; 2], mode: Mode, keep: f32, edge: f32, rate: f64) {
        if self.len == 0 {
            return;
        }
        let old = match mode {
            Mode::Overdub => 1.0,
            Mode::Replace => 1.0 - edge,
            Mode::Tape => 1.0 - edge * (1.0 - keep),
        };
        let (first, end) = (self.read.floor() as usize, (self.read + rate.max(0.0)).floor() as usize);
        for i in first..end {
            let i = (i + self.len - self.offset % self.len) % self.len;
            let f = &mut self.frames[i];
            *f = std::array::from_fn(|ch| f[ch] * old + x[ch] * edge);
        }
    }

    /// How much earlier than the head dubs are written, in frames.
    pub fn set_offset(&mut self, frames: usize) {
        self.offset = frames;
    }

    /// Move the head to `frame`, fading across from where it was.
    pub fn seek(&mut self, frame: f64) {
        if self.len == 0 {
            return;
        }
        (self.from, self.fading) = (self.read, self.fade);
        self.read = frame.rem_euclid(self.len as f64);
    }

    /// Move the head to `frame` at once (nothing sounding to fade from).
    pub fn seek_now(&mut self, frame: f64) {
        if self.len > 0 {
            (self.read, self.fading) = (frame.rem_euclid(self.len as f64), 0);
        }
    }

    /// The head, in frames from the loop's start.
    pub fn place(&self) -> f64 {
        self.read
    }

    /// The loop's lowest and highest in each of `columns` (a look at some of each
    /// column's frames: cheap enough to ask for each frame drawn).
    pub fn peaks(&self, columns: usize, out: &mut Vec<(f32, f32)>) {
        out.clear();
        if self.len == 0 {
            return;
        }
        for c in 0..columns {
            let (a, b) = (c * self.len / columns, ((c + 1) * self.len / columns).max(c * self.len / columns + 1).min(self.len));
            let step = ((b - a) / 64).max(1);
            let (mut lo, mut hi) = (0.0f32, 0.0f32);
            for f in self.frames[a..b].iter().step_by(step) {
                lo = lo.min(f[0]).min(f[1]);
                hi = hi.max(f[0]).max(f[1]);
            }
            out.push((lo, hi));
        }
    }

    /// The loop's frames from `at` into `out`; how many there were.
    pub fn copy(&self, at: usize, out: &mut [[f32; 2]]) -> usize {
        let k = self.len.saturating_sub(at).min(out.len());
        out[..k].copy_from_slice(&self.frames[at..at + k]);
        k
    }

    /// Take `frames` as the loop (as much as there is room for).
    pub fn load(&mut self, frames: &[[f32; 2]]) {
        let k = frames.len().min(self.frames.len());
        self.frames[..k].copy_from_slice(&frames[..k]);
        (self.len, self.recorded, self.read, self.fading) = (k, 0, 0.0, 0);
    }
}

/// The tape's motor: its speed comes to a new one gradually, and wavers.
pub(crate) struct Motor {
    sample_rate: f64,
    rate: Option<f64>,
    /// The wow's and the flutter's phases (turns), and how far each one's own rate is off.
    phase: [f64; 2],
    drift: [f64; 2],
    seed: u32,
}

/// The wow and the flutter: their rates in Hz and how far each moves the speed at full.
const WAVERS: [(f64, f64); 2] = [(0.5, 0.02), (6.0, 0.01)];

impl Motor {
    pub fn new(sample_rate: f64) -> Motor {
        Motor { sample_rate, rate: None, phase: [0.0, 0.25], drift: [0.0; 2], seed: 0x2F6E_2B1D }
    }

    /// The speed without its wavering.
    pub fn rate(&self) -> f64 {
        self.rate.unwrap_or(1.0)
    }

    /// Be at `rate` now.
    pub fn set(&mut self, rate: f64) {
        self.rate = Some(rate);
    }

    /// The speed for the next frame: on its way to `target`, slower the more `inertia`
    /// (0..1: about 20 ms to 2 s), wavering by up to 3 % at `warble` 1.
    pub fn next(&mut self, target: f64, inertia: f64, warble: f64) -> f64 {
        let seconds = 0.02 * 100f64.powf(inertia.clamp(0.0, 1.0));
        let rate = self.rate.get_or_insert(target);
        *rate += (target - *rate) * (1.0 - (-1.0 / (seconds * self.sample_rate)).exp());
        let rate = *rate;
        if warble <= 0.0 {
            return rate;
        }
        let mut waver = 0.0;
        for (k, (hz, depth)) in WAVERS.into_iter().enumerate() {
            // Each one's own rate wanders (a slow random walk), so it never quite repeats.
            self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (self.seed >> 8) as f64 / (1u32 << 23) as f64 - 1.0;
            self.drift[k] += (noise - self.drift[k]) * (4.0 / self.sample_rate);
            self.phase[k] = (self.phase[k] + hz * (1.0 + 8.0 * self.drift[k]).clamp(0.5, 1.5) / self.sample_rate).fract();
            waver += depth * (self.phase[k] * std::f64::consts::TAU).sin();
        }
        rate * (1.0 + warble.min(1.0) * waver)
    }
}

/// The bars (1, 2, 4, 8 or 16) and the tempo a loop `seconds` long is taken for: the
/// count whose tempo is nearest 120 (in ratio).
pub(crate) fn guess(seconds: f64, beats_per_bar: f64) -> (u32, f64) {
    let tempo = |bars: u32| f64::from(bars) * beats_per_bar * 60.0 / seconds;
    let off = |bars: &u32| (tempo(*bars) / 120.0).ln().abs();
    let bars = [1, 2, 4, 8, 16].into_iter().min_by(|a, b| off(a).total_cmp(&off(b))).unwrap_or(4);
    (bars, tempo(bars))
}
