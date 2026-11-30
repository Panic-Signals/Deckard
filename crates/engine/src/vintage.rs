//! The Sampler's vintage engines (docs/sampler-dsp.md §7): MP60 (mode 1) and S1200
//! (modes 2..6: plain, then its channels L, LM, HM, H).
//!
//! Both take the sample from the Standard resampler at a fixed rate of their own, filter
//! it, convert it with few bits, pitch it by an octave down to a fifth up themselves
//! (what's past that is left to the Standard resampler before them), and filter what
//! comes out. Each channel goes through alone; the clocks are shared.

use crate::sampler_tables as t;

/// The widest the engines pitch themselves: a fifth up, an octave down.
const PITCH_MAX: f64 = 1.49831;
const PITCH_MIN: f64 = 0.5;
/// MP60's converter runs at this rate, its input filter at twice it.
const MP60_RATE: f32 = 44_100.0;
/// S1200's filters run at this rate, its converter at a quarter of it.
const S1200_RATE: f32 = 104_000.0;
/// The engines' delay lines.
const RING: usize = 16;

/// The rate an engine works at inside: the Standard resampler brings the sample there.
pub fn internal_rate(mode: usize) -> f64 {
    if mode == 1 { f64::from(MP60_RATE) * 2.0 } else { f64::from(S1200_RATE) }
}

/// A pitch factor as (what the engine does itself, what is left to the Standard
/// resampler before it).
pub fn pitch_split(p: f64) -> (f32, f64) {
    let p = if p.is_finite() && p > 0.0 { p } else { 1.0 };
    let mut own = p.clamp(PITCH_MIN, PITCH_MAX);
    if (own - 1.0).abs() < 1e-4 {
        own = 1.0;
    }
    (own as f32, p / own)
}

/// The engines' "floor": down for a fraction, and one further for a negative whole.
fn floor_t(x: f32) -> i32 {
    if x < 0.0 { (x - 1.0) as i32 } else { x as i32 }
}

/// Four points a step apart (`p0` first), read `f` of the way from `p1` to `p2`.
fn hermite(p0: f32, p1: f32, p2: f32, p3: f32, f: f32) -> f32 {
    let f2 = f * f;
    let f3 = f2 * f;
    let h = 2.0 * f3 - 3.0 * f2;
    p2 * -h + p1 * (h + 1.0) + (f + f3 - 2.0 * f2) * 0.5 * (p2 - p0) + (f3 - f2) * 0.5 * (p3 - p1)
}

/// A place in a ring, `back` entries from `at`.
fn at(index: i32, back: i32) -> usize {
    (index.wrapping_add(back) & (RING as i32 - 1)) as usize
}

/// A filter section as the engines have them: `y = x + b1·x1 + b2·x2 + a1·y1 + a2·y2`
/// (the feedback added).
#[derive(Clone, Copy, Default)]
struct Section {
    x: [f32; 2],
    y: [f32; 2],
}

impl Section {
    fn tick(&mut self, x: f32, [b1, b2, a1, a2]: [f32; 4]) -> f32 {
        let y = x + b1 * self.x[0] + b2 * self.x[1] + a1 * self.y[0] + a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// Section `k` of MP60's input filter.
fn mp60_in(k: usize) -> [f32; 4] {
    [t::MPC60_AA_B[k], t::MPC60_AA_B[k + 6], t::MPC60_AA_A[k], t::MPC60_AA_A[k + 6]]
}

/// Section `k` of MP60's output filter (its second numerators start a place later than
/// the input filter's; the seventh section is a numerator alone).
fn mp60_out(k: usize) -> [f32; 4] {
    let b2 = t::MPC60_OUT_B.get(k + 7).copied().unwrap_or(0.0);
    match k {
        6 => [t::MPC60_OUT_B[6], 0.0, 0.0, 0.0],
        _ => [t::MPC60_OUT_B[k], b2, t::MPC60_OUT_A[k], t::MPC60_OUT_A[k + 6]],
    }
}

/// S1200's channel filter `which` (0 L .. 3 H): two sections and a first-order one.
fn s1200_out(which: usize, k: usize) -> [f32; 4] {
    let (a, b) = match which {
        0 => (&t::SP1200_CH3_OUT_A, &t::SP1200_CH3_OUT_B),
        1 => (&t::SP1200_CH4_OUT_A, &t::SP1200_CH4_OUT_B),
        2 => (&t::SP1200_CH5_OUT_A, &t::SP1200_CH5_OUT_B),
        _ => (&t::SP1200_CH6_OUT_A, &t::SP1200_CH6_OUT_B),
    };
    if k == 2 { [b[2], 0.0, a[2], 0.0] } else { [b[k], b[k + 3], a[k], a[k + 3]] }
}

/// MP60: the sample at 88.2 kHz through a filter that lifts its highs, read at twice
/// the pitch into a 44.1 kHz converter of 12 bits, and a filter that takes the lift off
/// again (and the converter's noise up there with it).
#[derive(Clone, Copy, Default)]
struct Mp60 {
    /// Where the newest frame is in each ring (they fill downwards).
    w_in: i32,
    w_out: i32,
    /// Where this host frame's input goes, and how much of it has come.
    from: i32,
    fed: i32,
    /// How far into its frame each clock is: the 88.2 kHz input, the 44.1 kHz converter.
    ph_in: f32,
    ph_out: f32,
    filtered: [[f32; 2]; RING],
    converted: [[f32; 2]; RING],
    input: [[Section; 6]; 2],
    output: [[Section; 7]; 2],
}

impl Mp60 {
    /// 1. How many input frames this host frame takes.
    fn begin(&mut self, host: f32, pc: f32) -> usize {
        let a = self.ph_in + MP60_RATE / host * pc * 2.0;
        let n = floor_t(a);
        self.ph_in = a - n as f32;
        (self.from, self.fed) = (self.w_in, 0);
        self.w_in = self.from.wrapping_sub(n);
        n.max(0) as usize
    }

    /// One of them, filtered.
    fn feed(&mut self, x: [f32; 2]) {
        let mut y = [0.0; 2];
        for ch in 0..2 {
            let mut v = x[ch];
            for (i, s) in self.input[ch].iter_mut().enumerate() {
                v = s.tick(v, mp60_in(i));
            }
            y[ch] = v * t::MPC60_AA_GAIN;
        }
        self.filtered[at(self.from, -1 - self.fed)] = y;
        self.fed += 1;
    }

    fn finish(&mut self, host: f32, pc: f32) -> [f32; 2] {
        // Converter frames a host frame.
        let r = MP60_RATE / host;
        // 2. The converter's next frames: read from the input by a cubic, rounded to 12
        // bits, and filtered.
        self.ph_out += r;
        let m = self.ph_out.floor() as i32;
        let to = self.w_out;
        self.w_out = to.wrapping_sub(m);
        for j in 0..m {
            let d = 2.0 * pc * self.ph_out - self.ph_in;
            let k = d.floor();
            let (f, k) = (d - k, k as i32);
            let mut y = [0.0; 2];
            for ch in 0..2 {
                let p = |i: i32| self.filtered[at(self.w_in, k + i)][ch];
                let v = ((hermite(p(0), p(1), p(2), p(3), f) * 2048.0).round()) * (1.0 / 2048.0);
                let mut v = v;
                for (i, s) in self.output[ch].iter_mut().enumerate() {
                    v = s.tick(v, mp60_out(i));
                }
                y[ch] = v * t::MPC60_OUT_GAIN;
            }
            self.converted[at(to, -1 - j)] = y;
            self.ph_out -= 1.0;
        }
        // 3. Out: the converter's own frame at 44.1 kHz, a cubic of them at another rate.
        let mut out = [0.0; 2];
        if host == MP60_RATE {
            out = self.converted[at(self.w_out, 2 - self.ph_out.round() as i32)];
        } else {
            let c = (-self.ph_out).ceil();
            let f = self.ph_out + c;
            let b = self.w_out.wrapping_add(c as i32);
            for (ch, o) in out.iter_mut().enumerate() {
                let p = |i: i32| self.converted[at(b, -i)][ch];
                *o = t::MPC60_RESAMPLED_GAIN * hermite(p(1), p(2), p(3), p(4), f);
            }
        }
        out
    }
}

/// S1200's last filter before the host's rate: sixth order, direct form.
#[derive(Clone, Copy, Default)]
struct Smooth {
    x: [f32; 6],
    y: [f32; 6],
}

impl Smooth {
    fn tick(&mut self, x: f32) -> f32 {
        let mut y = t::SP1200_AA_B[0] * x;
        for k in 0..6 {
            y += t::SP1200_AA_B[k + 1] * self.x[k] - t::SP1200_AA_A[k] * self.y[k];
        }
        self.x.copy_within(0..5, 1);
        self.x[0] = x;
        self.y.copy_within(0..5, 1);
        self.y[0] = y;
        y
    }
}

/// S1200: the sample at 104 kHz through a steep filter, every fourth frame kept and
/// rounded to ten and a half bits (its 26 kHz converter), those read at the pitch with
/// no smoothing (a frame repeated or dropped), each held for four frames back at
/// 104 kHz, and filtered: once for all, and once more by the channel it plays on.
#[derive(Clone, Copy, Default)]
struct S1200 {
    /// The channel filter: 0 none, 1..4 L, LM, HM, H.
    channel: usize,
    w_in: i32,
    w_kept: i32,
    w_read: i32,
    w_out: i32,
    /// Where this host frame's input goes, and how much of it has come.
    from: i32,
    fed: i32,
    /// How far into its frame each clock is: the 104 kHz input, the frames kept, the
    /// 26 kHz output.
    ph_in: f32,
    ph_kept: f32,
    ph_out: f32,
    /// Input frames since one was last kept.
    since: i32,
    filtered: [[f32; 2]; RING],
    kept: [[f32; 2]; RING],
    read: [[f32; 2]; RING],
    held: [[f32; 2]; RING],
    input: [[Section; 4]; 2],
    smooth: [Smooth; 2],
    output: [[Section; 3]; 2],
}

impl S1200 {
    /// 1. How many input frames this host frame takes.
    fn begin(&mut self, host: f32, pc: f32) -> usize {
        let a = self.ph_in + S1200_RATE / host * pc;
        let n = floor_t(a);
        self.ph_in = a - n as f32;
        (self.from, self.fed) = (self.w_in, 0);
        self.w_in = self.from.wrapping_sub(n);
        n.max(0) as usize
    }

    /// One of them, filtered.
    fn feed(&mut self, x: [f32; 2]) {
        let mut y = [0.0; 2];
        for ch in 0..2 {
            let mut v = x[ch];
            for (s, c) in self.input[ch].iter_mut().zip(t::SP1200_IN) {
                v = s.tick(v, c);
            }
            y[ch] = v * t::SP1200_IN_GAIN;
        }
        self.filtered[at(self.from, -1 - self.fed)] = y;
        self.fed += 1;
    }

    fn finish(&mut self, host: f32, pc: f32) -> [f32; 2] {
        // 104 kHz frames a host frame.
        let k = S1200_RATE / host;
        let n = self.fed;
        // 2. Every fourth is kept, rounded to the converter's steps.
        self.ph_kept += 0.25 * k * pc;
        self.since += n;
        let ran = self.since >= 4;
        if ran {
            let d = self.since / 4;
            self.since %= 4;
            self.w_kept = self.w_kept.wrapping_sub(d);
            for j in 0..d {
                let x = self.filtered[at(self.w_in, self.since + 4 * j)];
                let q = |v: f32| (v * t::SP1200_SCALE).round() * (1.0 / t::SP1200_SCALE);
                self.kept[at(self.w_kept, j)] = [q(x[0]), q(x[1])];
            }
            self.ph_kept -= d as f32;
        }
        // 3. The 26 kHz output reads the kept frames at the pitch (the nearest one, no
        // smoothing), and each is held for four frames at 104 kHz.
        self.ph_out += 0.25 * k;
        if ran {
            let m = floor_t(self.ph_out);
            let to = self.w_read;
            self.w_read = to.wrapping_sub(m);
            self.w_out = self.w_out.wrapping_sub(4 * m);
            if m > 0 {
                let part = self.ph_out - m as f32;
                for j in (1..=m).rev() {
                    let delay = (part + j as f32) * pc - self.ph_kept;
                    self.read[at(to, -1 - (m - j))] = self.kept[at(self.w_kept, delay.round() as i32)];
                }
                self.ph_out -= m as f32;
                for q in 0..m {
                    let v = self.read[at(to, -1 - q)];
                    for i in 0..4 {
                        self.held[at(self.w_out, 4 * m - 4 - 4 * q + i)] = v;
                    }
                }
                // 4. The filters at 104 kHz, over the new frames from the oldest.
                for i in (0..4 * m).rev() {
                    let frame = &mut self.held[at(self.w_out, i)];
                    for ch in 0..2 {
                        let mut v = frame[ch];
                        if host < S1200_RATE {
                            v = self.smooth[ch].tick(v);
                        }
                        if self.channel > 0 {
                            for (i, s) in self.output[ch].iter_mut().enumerate() {
                                v = s.tick(v, s1200_out(self.channel - 1, i));
                            }
                            v *= t::SP1200_OUT_GAIN[self.channel - 1];
                        }
                        frame[ch] = v;
                    }
                }
            }
        }
        // 5. Out: a cubic of the held frames at the host's rate.
        let s = -4.0 * self.ph_out;
        let c = if s < 0.0 { s.trunc() } else { (s + 1.0).trunc() };
        let f = c - s;
        let b = self.w_out.wrapping_add(c as i32);
        let mut out = [0.0; 2];
        for (ch, o) in out.iter_mut().enumerate() {
            let p = |i: i32| self.held[at(b, -i)][ch];
            *o = hermite(p(1), p(2), p(3), p(4), f);
        }
        out
    }
}

#[derive(Clone, Copy, Default)]
enum Engine {
    #[default]
    Standard,
    Mp60(Mp60),
    S1200(S1200),
}

/// One voice's engine.
#[derive(Clone, Copy, Default)]
pub struct Vintage {
    mode: usize,
    host: f32,
    /// (Standard: the frame handed on as it came.)
    last: [f32; 2],
    engine: Engine,
}

impl Vintage {
    /// A voice starts in engine mode `mode` (0 Standard, 1 MP60, 2..6 S1200 and its
    /// channels) at host rate `host`: from rest.
    pub fn start(&mut self, mode: usize, host: f64) {
        self.mode = mode;
        self.host = host as f32;
        self.engine = match mode {
            0 => Engine::Standard,
            1 => Engine::Mp60(Mp60::default()),
            _ => Engine::S1200(S1200 { channel: mode.clamp(2, 6) - 2, ..S1200::default() }),
        };
    }

    /// Whether there is an engine to run (Standard has none).
    pub fn on(&self) -> bool {
        !matches!(self.engine, Engine::Standard)
    }

    pub fn mode(&self) -> usize {
        self.mode
    }

    /// A host frame begins, at the engine's own pitch factor `pc` ([`pitch_split`]):
    /// how many of the sample's frames, at the engine's [`internal_rate`], it takes
    /// ([`Vintage::feed`] each, then [`Vintage::finish`]).
    pub fn begin(&mut self, pc: f32) -> usize {
        let host = self.host;
        match &mut self.engine {
            Engine::Standard => 1,
            Engine::Mp60(e) => e.begin(host, pc),
            Engine::S1200(e) => e.begin(host, pc),
        }
    }

    pub fn feed(&mut self, x: [f32; 2]) {
        match &mut self.engine {
            Engine::Standard => self.last = x,
            Engine::Mp60(e) => e.feed(x),
            Engine::S1200(e) => e.feed(x),
        }
    }

    /// The host frame begun, out.
    pub fn finish(&mut self, pc: f32) -> [f32; 2] {
        let host = self.host;
        match &mut self.engine {
            Engine::Standard => self.last,
            Engine::Mp60(e) => e.finish(host, pc),
            Engine::S1200(e) => e.finish(host, pc),
        }
    }

    /// A whole host frame: `pull` hands over the sample's frames as they are taken.
    pub fn tick(&mut self, pc: f32, pull: &mut dyn FnMut() -> [f32; 2]) -> [f32; 2] {
        for _ in 0..self.begin(pc) {
            self.feed(pull());
        }
        self.finish(pc)
    }
}
