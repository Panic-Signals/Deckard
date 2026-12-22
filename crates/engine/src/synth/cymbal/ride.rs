//! The Cymbal's Ride engine: a clean-room bronze ride cymbal synthesizer built from
//! four physical layers — wooden stick impact, a continuously excited inharmonic bronze
//! plate + bell modal bank, a stereo metallic wash / character splash, and an 8-line
//! Walsh-Hadamard FDN diffuse tail.
//!
//! Unlike single-shot modal voices, repeated strikes excite the already-vibrating plate
//! and diffuse wash additively (with fresh phase per strike), so 8th/16th-note grooves
//! build a natural shimmering bed beneath crisp stick pings instead of cutting out.

use crate::synth::modal_lite::{expmap, lin};
use crate::synth::noise;

/// Plate modes + bell modes.
const PLATE_MODES: usize = 60;
const BELL_MODES: usize = 12;
const TOTAL_MODES: usize = PLATE_MODES + BELL_MODES;

/// Control-block interval (samples) for updating mode rotations when sample rate / pitch changes.
const FDN_LINES: usize = 8;
/// Max delay line length (supports up to 192 kHz with prime delays up to ~25 ms).
const FDN_MAX_DELAY: usize = 4900;
/// Base prime delay lengths at 48 kHz (7.2 ms .. 24.0 ms: blooms smoothly after ~18-25 ms).
const FDN_BASE_DELAYS: [usize; FDN_LINES] = [347, 431, 523, 619, 733, 859, 997, 1151];

/// Choke fade time constant (seconds).
const CHOKE_TAU: f32 = 0.008;

/// State-variable filter (TPT / Cytomic-style, unconditionally stable).
#[derive(Clone, Copy, Default)]
struct Svf {
    g: f32,
    k: f32,
    s1: f32,
    s2: f32,
}

impl Svf {
    fn set(&mut self, freq: f32, q: f32, sr: f32) {
        let f = freq.clamp(20.0, sr * 0.44);
        self.g = (std::f32::consts::PI * f / sr).tan();
        self.k = 1.0 / q.max(0.1);
    }

    #[inline]
    fn tick(&mut self, x: f32) -> (f32, f32, f32) {
        let g = self.g;
        let k = self.k;
        let hp = (x - (g + k) * self.s1 - self.s2) / (1.0 + g * (g + k));
        let bp = g * hp + self.s1;
        self.s1 = g * hp + bp;
        let lp = g * bp + self.s2;
        self.s2 = g * bp + lp;
        // Return unity-gain bandpass (`bp * k`) alongside lp and hp.
        (lp, bp * k, hp)
    }

    fn reset(&mut self) {
        self.s1 = 0.0;
        self.s2 = 0.0;
    }
}

/// One-pole high-pass filter.
#[derive(Clone, Copy, Default)]
struct OnePoleHp {
    a: f32,
    x1: f32,
    y1: f32,
}

impl OnePoleHp {
    fn set(&mut self, freq: f32, sr: f32) {
        self.a = if freq <= 0.0 { 1.0 } else { (-std::f32::consts::TAU * freq / sr).exp() };
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        if self.a >= 1.0 {
            return x;
        }
        let y = self.a * (self.y1 + x - self.x1);
        self.x1 = x;
        self.y1 = y;
        y
    }

    fn reset(&mut self) {
        self.x1 = 0.0;
        self.y1 = 0.0;
    }
}

/// Wooden stick strike: tight 2 kHz bronze tip ping + bright 4-16 kHz crisp snap.
#[derive(Clone, Copy, Default)]
struct StickLayer {
    /// Three damped tip resonators (complex phasors).
    re: [f32; 3],
    im: [f32; 3],
    cos: [f32; 3],
    sin: [f32; 3],
    gain: [f32; 3],
    /// Attack ramp (0..1 over ~0.7 ms) so the ping peaks naturally at 1-2 ms without a 1-sample DC spike.
    rise: f32,
    rise_k: f32,
    /// Bright stick-tip noise burst.
    snap_env: f32,
    snap_dec: f32,
    snap_gain: f32,
    snap_hp: OnePoleHp,
    snap_bp: Svf,
    /// Mid-wood knock noise burst (~2 kHz).
    wood_env: f32,
    wood_dec: f32,
    wood_gain: f32,
    wood_bp: Svf,
}

impl StickLayer {
    fn reset(&mut self) {
        self.re = [0.0; 3];
        self.im = [0.0; 3];
        self.snap_env = 0.0;
        self.wood_env = 0.0;
        self.snap_hp.reset();
        self.snap_bp.reset();
        self.wood_bp.reset();
    }

    /// Stick impact layer.
    fn strike(&mut self, sr: f32, k: f32, impact: f32, vel_stick: f32, rng: &mut u32) {
        let imp = impact.clamp(0.0, 1.0);
        if imp <= 1e-4 || vel_stick <= 1e-6 {
            return;
        }
        // Impact scales smoothly from 0 (off) to 1 (sharp crack); default 0.7 is strong & crisp.
        let level = imp.powf(0.8) * vel_stick;
        let pk = k.powf(0.28);
        let freqs = [1960.0 * pk, 2480.0 * pk, 4100.0 * pk];
        let taus = [0.0038, 0.0024, 0.0018];
        let amps = [0.82, 0.40, 0.28];
        for i in 0..3 {
            let f = freqs[i].clamp(400.0, sr * 0.42);
            let w = std::f32::consts::TAU * f / sr;
            let damp = (-1.0 / (taus[i] * sr)).exp();
            self.cos[i] = w.cos() * damp;
            self.sin[i] = w.sin() * damp;
            let phi = rand01(rng) * std::f32::consts::TAU;
            // Additive excitation with gentle ceiling so fast rolls stay crisp.
            self.re[i] = self.re[i] * 0.30 + phi.cos();
            self.im[i] = self.im[i] * 0.30 + phi.sin();
            self.gain[i] = amps[i] * level;
        }
        self.rise = 0.0;
        self.rise_k = 1.0 - (-1.0 / (0.0005 * sr)).exp();

        // Crisp high-frequency stick tip (6-16 kHz).
        self.snap_hp.set(4200.0, sr);
        self.snap_bp.set((11_500.0 * k.powf(0.18)).min(sr * 0.42), 0.50, sr);
        self.snap_env = (self.snap_env * 0.25 + 1.0).min(1.25);
        self.snap_dec = (-1.0 / (0.0028 * sr)).exp();
        self.snap_gain = 0.72 * level;

        // Focused 2 kHz wood-on-bronze click.
        self.wood_bp.set((2050.0 * pk).min(sr * 0.42), 1.30, sr);
        self.wood_env = (self.wood_env * 0.25 + 1.0).min(1.25);
        self.wood_dec = (-1.0 / (0.0045 * sr)).exp();
        self.wood_gain = 0.88 * level;
    }

    #[inline]
    fn active(&self) -> bool {
        self.snap_env > 1e-5 || self.wood_env > 1e-5 || self.re[0] * self.re[0] + self.im[0] * self.im[0] > 1e-9
    }

    #[inline]
    fn next(&mut self, rng: &mut u32) -> f32 {
        if !self.active() {
            return 0.0;
        }
        self.rise += (1.0 - self.rise) * self.rise_k;
        let mut y = 0.0f32;
        for i in 0..3 {
            let (re, im) = (self.re[i], self.im[i]);
            let (c, s) = (self.cos[i], self.sin[i]);
            self.re[i] = re * c - im * s;
            self.im[i] = re * s + im * c;
            y += self.im[i] * self.gain[i];
        }
        let w = white(rng);
        if self.snap_env > 1e-5 {
            let (_, bp, hp) = self.snap_bp.tick(self.snap_hp.run(w));
            y += (bp * 0.75 + hp * 0.55) * self.snap_env * self.snap_gain;
            self.snap_env *= self.snap_dec;
        }
        if self.wood_env > 1e-5 {
            let (_, bp, _) = self.wood_bp.tick(w);
            y += bp * self.wood_env * self.wood_gain;
            self.wood_env *= self.wood_dec;
        }
        y * self.rise
    }
}

/// Stereo metallic noise layer (plate wash or Character splash).
#[derive(Clone, Copy, Default)]
struct WashLayer {
    bp: [Svf; 2],
    hp: [OnePoleHp; 2],
    env: f32,
    dec: f32,
    rise: f32,
    att: f32,
    gain: f32,
    width: f32,
    pos: usize,
    modal_idx: usize,
    white_mix: f32,
}

impl WashLayer {
    fn reset(&mut self) {
        self.env = 0.0;
        self.rise = 0.0;
        for b in &mut self.bp {
            b.reset();
        }
        for h in &mut self.hp {
            h.reset();
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn strike(
        &mut self,
        sr: f32,
        freq: f32,
        q: f32,
        hp: f32,
        attack: f32,
        decay: f32,
        gain: f32,
        width: f32,
        modal_idx: usize,
        white_mix: f32,
        pos: usize,
    ) {
        if gain <= 1e-6 {
            return;
        }
        for b in &mut self.bp {
            b.set(freq, q, sr);
        }
        for h in &mut self.hp {
            h.set(hp, sr);
        }
        self.att = if attack <= 0.0 { 1.0 } else { 1.0 - (-1.0 / (attack * sr)).exp() };
        self.dec = (-1.0 / (decay.max(1e-4) * sr)).exp();
        // Additive trigger: keep existing wash energy and add the new strike cleanly.
        let prev = self.env * self.gain * self.rise;
        self.gain = (prev * 0.72 + gain).min(gain * 2.2);
        self.env = 1.0;
        self.rise = if prev > gain * 0.15 { (prev * 0.72 / self.gain).clamp(0.0, 1.0) } else { 0.0 };
        self.width = width.clamp(0.0, 1.0);
        self.pos = pos;
        self.modal_idx = modal_idx.min(noise::MODAL - 1);
        self.white_mix = white_mix;
    }

    #[inline]
    fn active(&self) -> bool {
        self.gain > 1e-6 && self.env > 1e-5
    }

    #[inline]
    fn next(&mut self, rng: &mut u32) -> (f32, f32) {
        if !self.active() {
            return (0.0, 0.0);
        }
        let all = noise::modal_noises();
        let src = &all[self.modal_idx * noise::LEN..(self.modal_idx + 1) * noise::LEN];
        let off = 131 + (self.width * 3700.0) as usize;
        let ma = src[self.pos % noise::LEN];
        let mb = src[(self.pos + off) % noise::LEN];
        self.pos += 1;
        let wa = white(rng);
        let wb = if self.width > 0.01 { white(rng) } else { wa };
        let a = ma * (1.0 - self.white_mix) + wa * self.white_mix;
        let b = mb * (1.0 - self.white_mix) + wb * self.white_mix;

        self.rise += (1.0 - self.rise) * self.att;
        let g = self.gain * self.env * self.rise;
        self.env *= self.dec;

        let (_, bpa, _) = self.bp[0].tick(self.hp[0].run(a));
        let (_, bpb, _) = self.bp[1].tick(self.hp[1].run(b));
        let mid = 0.5 * (bpa + bpb);
        let side = 0.5 * (bpa - bpb) * self.width;
        ((mid + side) * g, (mid - side) * g)
    }
}

/// 8-line orthogonal Walsh-Hadamard Feedback Delay Network for the Ride's diffuse bronze wash tail.
struct DiffuseFdn {
    buf: [[f32; FDN_MAX_DELAY]; FDN_LINES],
    len: [usize; FDN_LINES],
    idx: [usize; FDN_LINES],
    lp: [f32; FDN_LINES],
    /// Feedback gain per line (set from Decay + Edge).
    fb: [f32; FDN_LINES],
    /// One-pole lowpass coefficient per line (high-frequency bronze damping).
    damp: f32,
    /// Energy tracker for clean silence detection.
    energy: f32,
    /// High-pass to keep sub-150 Hz DC/mud out of the feedback loop.
    hp: [OnePoleHp; 2],
}

impl DiffuseFdn {
    fn new(sr: f32) -> DiffuseFdn {
        let mut f = DiffuseFdn {
            buf: [[0.0; FDN_MAX_DELAY]; FDN_LINES],
            len: FDN_BASE_DELAYS,
            idx: [0; FDN_LINES],
            lp: [0.0; FDN_LINES],
            fb: [0.85; FDN_LINES],
            damp: 0.3,
            energy: 0.0,
            hp: [OnePoleHp::default(); 2],
        };
        f.set_sample_rate(sr);
        f
    }

    fn set_sample_rate(&mut self, sr: f32) {
        let scale = (sr / 48_000.0).clamp(0.5, 4.0);
        for i in 0..FDN_LINES {
            self.len[i] = ((FDN_BASE_DELAYS[i] as f32 * scale).round() as usize).clamp(32, FDN_MAX_DELAY - 1);
            self.idx[i] %= self.len[i];
        }
        for h in &mut self.hp {
            h.set(360.0, sr);
        }
    }

    fn reset(&mut self) {
        for line in &mut self.buf {
            line.fill(0.0);
        }
        self.idx = [0; FDN_LINES];
        self.lp = [0.0; FDN_LINES];
        self.energy = 0.0;
        for h in &mut self.hp {
            h.reset();
        }
    }

    /// Calibrate per-line feedback gains to match target decay time constant `tau` (seconds)
    /// and high-frequency damping `hf_damp` (0 = bright, 1 = dark).
    fn tune(&mut self, sr: f32, tau: f32, hf_damp: f32) {
        let tau = tau.clamp(0.04, 1.5);
        for i in 0..FDN_LINES {
            let dt = self.len[i] as f32 / sr;
            // Amplitude decays by exp(-dt / tau) per round trip.
            self.fb[i] = (-dt / tau).exp().min(0.985);
        }
        let fc = expmap(1.0 - hf_damp.clamp(0.0, 1.0), 3200.0, 14_000.0).min(sr * 0.42);
        self.damp = (-std::f32::consts::TAU * fc / sr).exp();
    }

    #[inline]
    fn active(&self) -> bool {
        self.energy > 1e-11
    }

    #[inline]
    fn tick(&mut self, in_l: f32, in_r: f32, width: f32) -> (f32, f32) {
        let mut x = [0.0f32; FDN_LINES];
        let mut e = 0.0f32;
        for i in 0..FDN_LINES {
            let raw = self.buf[i][self.idx[i]];
            // One-pole lowpass damping in feedback path.
            let y = raw * (1.0 - self.damp) + self.lp[i] * self.damp;
            self.lp[i] = y;
            x[i] = y;
            e += y * y;
        }
        // Fast 8-point Walsh-Hadamard transform (orthogonal, norm 1/sqrt(8)).
        let s0 = x[0] + x[1];
        let d0 = x[0] - x[1];
        let s1 = x[2] + x[3];
        let d1 = x[2] - x[3];
        let s2 = x[4] + x[5];
        let d2 = x[4] - x[5];
        let s3 = x[6] + x[7];
        let d3 = x[6] - x[7];

        let a0 = s0 + s1;
        let a1 = d0 + d1;
        let a2 = s0 - s1;
        let a3 = d0 - d1;
        let b0 = s2 + s3;
        let b1 = d2 + d3;
        let b2 = s2 - s3;
        let b3 = d2 - d3;

        const INV_SQRT8: f32 = std::f32::consts::FRAC_1_SQRT_2 * 0.5;
        let mixed = [
            (a0 + b0) * INV_SQRT8,
            (a1 + b1) * INV_SQRT8,
            (a2 + b2) * INV_SQRT8,
            (a3 + b3) * INV_SQRT8,
            (a0 - b0) * INV_SQRT8,
            (a1 - b1) * INV_SQRT8,
            (a2 - b2) * INV_SQRT8,
            (a3 - b3) * INV_SQRT8,
        ];

        // Inject stereo input across the 8 lines with alternating signs for instant diffusion.
        let inj = [in_l, in_r, -in_l, in_r, in_l, -in_r, -in_l, -in_r];
        let mut in_e = 0.0f32;
        for i in 0..FDN_LINES {
            let v = mixed[i] * self.fb[i] + inj[i] * 0.35;
            self.buf[i][self.idx[i]] = v;
            self.idx[i] += 1;
            if self.idx[i] >= self.len[i] {
                self.idx[i] = 0;
            }
            in_e += inj[i] * inj[i];
        }
        self.energy = self.energy * 0.995 + (e + in_e) * 0.005;

        // Stereo taps: decorrelated L/R with width control.
        let raw_l = (x[0] + x[2] - x[4] + x[6]) * 0.5;
        let raw_r = (x[1] - x[3] + x[5] + x[7]) * 0.5;
        let l = self.hp[0].run(raw_l);
        let r = self.hp[1].run(raw_r);
        let mid = 0.5 * (l + r);
        let side = 0.5 * (l - r) * width;
        (mid + side, mid - side)
    }
}

/// Clean-room Ride Cymbal engine.
pub(super) struct Ride {
    sr: f32,
    /// 0 tune, 1 decay, 2 edge, 3 bell, 4 impact, 5 character, 6 tail, 7 width, 8 velocity.
    p: [f32; 9],
    /// Modal bank: complex rotating phasors (continuously excited across strikes).
    re: [f32; TOTAL_MODES],
    im: [f32; TOTAL_MODES],
    cos: [f32; TOTAL_MODES],
    sin: [f32; TOTAL_MODES],
    gl: [f32; TOTAL_MODES],
    gr: [f32; TOTAL_MODES],
    /// Smooth strike-injection envelope for newly added modal energy (~1.4 ms rise so there
    /// is no click and previously ringing modes never dip on retrigger).
    add_re: [f32; TOTAL_MODES],
    add_im: [f32; TOTAL_MODES],
    add_left: u32,
    add_step: f32,
    n_modes: usize,
    /// Stick impact layer.
    stick: StickLayer,
    /// Fast-decaying initial plate-strike burst (3-35 ms bronze bloom, present even at Impact=0).
    strike_bloom: WashLayer,
    /// Metallic air wash (sustained plate shimmer).
    wash: WashLayer,
    /// Bright initial plate air burst (4-16 kHz over first 15-30 ms, present even at Impact=0).
    air_burst: WashLayer,
    /// Character splash burst (3-25 ms wide stereo sizzle).
    splash: WashLayer,
    /// Diffuse FDN tail (blooms after ~15-25 ms, controlled by `tail`).
    fdn: DiffuseFdn,
    /// Current FDN wet mix & stereo width (updated on strike and live parameter changes).
    fdn_mix: f32,
    fdn_width: f32,
    /// Output choke fade.
    fade: f32,
    fade_k: f32,
    sounding: bool,
    rng: u32,
    noise_pos: usize,
}

impl Ride {
    pub(super) fn new() -> Box<Ride> {
        noise::warm();
        Box::new(Ride {
            sr: 44_100.0,
            p: [0.3, 0.7, 0.5, 0.0, 0.7, 0.2, 1.0, 0.5, 1.0],
            re: [0.0; TOTAL_MODES],
            im: [0.0; TOTAL_MODES],
            cos: [1.0; TOTAL_MODES],
            sin: [0.0; TOTAL_MODES],
            gl: [0.0; TOTAL_MODES],
            gr: [0.0; TOTAL_MODES],
            add_re: [0.0; TOTAL_MODES],
            add_im: [0.0; TOTAL_MODES],
            add_left: 0,
            add_step: 0.0,
            n_modes: 0,
            stick: StickLayer::default(),
            strike_bloom: WashLayer::default(),
            wash: WashLayer::default(),
            air_burst: WashLayer::default(),
            splash: WashLayer::default(),
            fdn: DiffuseFdn::new(44_100.0),
            fdn_mix: 0.5,
            fdn_width: 0.6,
            fade: 1.0,
            fade_k: 1.0,
            sounding: false,
            rng: 0x51a7_9c3d,
            noise_pos: 0,
        })
    }

    pub(super) fn on_set_sample_rate(&mut self, sr: f32, _block: i32) {
        self.sr = sr.max(8_000.0);
        self.fdn.set_sample_rate(self.sr);
    }

    pub(super) fn on_reset(&mut self) {
        self.re = [0.0; TOTAL_MODES];
        self.im = [0.0; TOTAL_MODES];
        self.add_re = [0.0; TOTAL_MODES];
        self.add_im = [0.0; TOTAL_MODES];
        self.add_left = 0;
        self.n_modes = 0;
        self.stick.reset();
        self.strike_bloom.reset();
        self.wash.reset();
        self.air_burst.reset();
        self.splash.reset();
        self.fdn.reset();
        self.fade = 1.0;
        self.fade_k = 1.0;
        self.sounding = false;
    }

    pub(super) fn on_choke(&mut self) {
        if self.sounding {
            self.fade_k = (-1.0 / (CHOKE_TAU * self.sr)).exp();
        }
    }

    pub(super) fn set_parameter(&mut self, i: u32, v: f32) {
        if let Some(x) = self.p.get_mut(i as usize) {
            *x = v;
        }
        // Allow live updates of tail mix & stereo width while ringing.
        if i == 6 || i == 7 || i == 5 {
            self.update_live_mix();
        }
    }

    fn update_live_mix(&mut self) {
        let character = self.p[5].clamp(0.0, 1.0);
        let tail_p = self.p[6].clamp(0.0, 1.0);
        let width = self.p[7].clamp(0.0, 1.0);
        self.fdn_mix = lin(tail_p, 0.0, 1.72);
        self.fdn_width = (lin(width, 0.26, 0.96) + 0.40 * character).clamp(0.20, 1.30);
    }

    pub(super) fn set_note_on(&mut self, vel: f32, key: u32) {
        let [tune, decay, edge, bell, impact, character, _tail_p, width, velocity] = self.p;
        let sr = self.sr;

        // 1. Pitch: Tune and MIDI note are one control, clamped to 0..1 as in Maschine
        //    (note 36 == note 48 == tune 0; note 84 approaches tune 1).
        let tuned = (tune + (key as f32 - 60.0) * 0.025).clamp(0.0, 1.0);
        let t = tuned - 0.3;
        let k = (1.50 * t + 0.55 * t * t.abs()).exp2();

        // 2. Velocity: separate body and stick curves calibrated to Maschine's dynamics:
        //    vel 127 (+3.5 dB over 100), vel 64 (-14 dB body / -27 dB stick), vel 30 (-36 dB body / -54 dB stick).
        let v = vel.clamp(0.0, 1.0);
        let vs = velocity.clamp(-1.0, 1.0);
        let wv = if vs < 0.0 { v } else { 1.0 - v };
        let u = (1.0 - wv * vs.abs()).clamp(0.0, 1.0);
        let vel_body = if u >= 0.787 {
            let r = (u - 0.787) / 0.213;
            0.54 * db_to_lin(3.3 * r)
        } else {
            let x = (u / 0.787).max(0.0);
            0.54 * x.powf(3.2 + 0.25 * (1.0 - x))
        };
        let vel_stick = if u >= 0.787 {
            let r = (u - 0.787) / 0.213;
            0.48 * db_to_lin(3.8 * r)
        } else {
            let x = (u / 0.787).max(0.0);
            0.48 * x.powf(6.2 - 0.8 * (1.0 - x))
        };

        // 3. Decay time constant: Decay 0 -> ~0.8 s T60, 0.7 -> ~3.5 s, 1.0 -> ~4.1 s;
        //    Edge 0 (bow) shortens to ~1.25 s; higher Tune rings slightly shorter.
        let mut tau = if decay < 0.7 { expmap(decay / 0.7, 0.135, 0.56) } else { lin((decay - 0.7) / 0.3, 0.56, 0.66) };
        tau *= if edge < 0.5 { expmap(edge / 0.5, 0.42, 1.0) } else { lin((edge - 0.5) / 0.5, 1.0, 1.08) };
        tau = (tau * k.powf(-0.08)).max(0.095);

        // 4. Stereo width: Width and Character widen the cymbal image.
        let pan_w = (lin(width, 0.27, 0.80) + 0.38 * character).clamp(0.20, 1.12);
        self.update_live_mix();

        // 5. Stick impact layer (independent of Edge, Tail, Decay).
        let mut rng = self.rng;
        self.stick.strike(sr, k, impact, vel_stick, &mut rng);

        // 6. Bronze plate + bell modal bank (additive continuous excitation!).
        let keep = if self.fade < 0.99 || self.fade_k < 0.9999 { 0.0 } else { 0.72 };
        if keep == 0.0 {
            self.re = [0.0; TOTAL_MODES];
            self.im = [0.0; TOTAL_MODES];
            self.fdn.reset();
        }
        self.fade = 1.0;
        self.fade_k = 1.0;

        // Edge controls body wash level and bow-vs-edge balance.
        let edge_db = if edge < 0.5 { (edge - 0.5) * 8.5 } else { (edge - 0.5) * 5.0 };
        // Shorter decays keep strike loudness near full, as in Maschine (Decay 0 loses ~2 dB).
        let short_comp = (0.56 / tau).powf(0.20);
        // Dry plate sits ~4.5 dB below total sustain so the FDN (`Tail`) supplies the lush wash (+6 dB at Tail=1).
        let body_gain = 0.0150 * short_comp * vel_body * db_to_lin(edge_db);

        let mut ps = 29u32.wrapping_mul(2_654_435_761) | 1;
        let mut prnd = || {
            ps ^= ps << 13;
            ps ^= ps >> 17;
            ps ^= ps << 5;
            ps as f32 / u32::MAX as f32
        };

        let nyq = sr * 0.43;
        let lo = (290.0 * k.powf(0.50)).min(nyq * 0.4);
        let hi = (16_000.0 * k).min(nyq);
        let oct_span = (hi / lo).max(1.1).log2();

        // Coherently inject newly struck modal energy over ~1.4 ms (rotating with each mode!).
        let ramp_samples = (0.0014 * sr).round().max(1.0) as u32;
        self.add_left = ramp_samples;
        self.add_step = 1.0 / ramp_samples as f32;

        let mut idx = 0usize;
        for i in 0..PLATE_MODES {
            let f = if i < 20 {
                let u = (i as f32 + prnd()) / 20.0;
                (1550.0 * k) * (u * 1.15).exp2()
            } else {
                let u = ((i - 20) as f32 + prnd()) / (PLATE_MODES - 20) as f32;
                lo * (u * oct_span).exp2()
            };
            if f >= nyq {
                continue;
            }
            let f_ref = if f < 900.0 { f / k.powf(0.50) } else { f / k };
            let mut db = plate_shape(f_ref) - 5.5 * prnd();
            if f_ref < 750.0 {
                db += (0.5 - edge) * 6.0;
            }
            if f_ref > 3200.0 {
                db += (edge - 0.5) * 5.5;
            }
            if f > 12_500.0 {
                db -= ((f / 12_500.0).log2() * 10.0).min(18.0);
            }

            let o = (f_ref / 1950.0).log2();
            let short = if o > 0.0 { lin(edge, 0.55, 0.16) * o } else { lin(edge, -0.25, -0.52) * o };
            let mode_tau = (tau * (-short).exp2() * (0.75 + 0.5 * prnd())).max(0.022);

            let w = std::f32::consts::TAU * f / sr;
            let damp = (-1.0 / (mode_tau * sr)).exp();
            self.cos[idx] = w.cos() * damp;
            self.sin[idx] = w.sin() * damp;

            let pan = ((prnd() * 2.0 - 1.0) * pan_w).clamp(-1.0, 1.0);
            let ang = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
            let lvl = db_to_lin(db) * body_gain;
            self.gl[idx] = lvl * ang.cos() * std::f32::consts::SQRT_2;
            self.gr[idx] = lvl * ang.sin() * std::f32::consts::SQRT_2;

            self.re[idx] *= keep;
            self.im[idx] *= keep;
            let phi = rand01(&mut rng) * std::f32::consts::TAU;
            self.add_re[idx] = phi.cos() * self.add_step;
            self.add_im[idx] = phi.sin() * self.add_step;
            idx += 1;
        }

        // Bell modes: 12 rich bronze bell partials from 1.7 kHz to 9.2 kHz (wide stereo + shimmer).
        const BELL_PARTIALS: [(f32, f32); BELL_MODES] = [
            (1.00, 0.0),
            (1.012, -3.5),
            (1.24, -2.5),
            (1.48, -2.0),
            (1.76, -4.0),
            (2.03, -3.0),
            (2.41, -5.0),
            (2.79, -4.5),
            (3.38, -6.5),
            (4.12, -7.5),
            (4.85, -8.5),
            (5.45, -10.0),
        ];
        let bell_lvl = bell.clamp(0.0, 1.0);
        if bell_lvl > 1e-4 {
            // Bell rings strongly even when Edge is low (like Ride Amadea!).
            let bell_tau =
                (if decay < 0.7 { expmap(decay / 0.7, 0.135, 0.55) } else { lin((decay - 0.7) / 0.3, 0.55, 0.65) }) * lin(edge, 0.58, 1.04);
            let bell_gain = 0.032 * short_comp * bell_lvl * vel_body;
            for (bi, &(ratio, rel_db)) in BELL_PARTIALS.iter().enumerate() {
                if idx >= TOTAL_MODES {
                    break;
                }
                let f = 1780.0 * k * ratio;
                if f >= nyq {
                    continue;
                }
                let mut db = rel_db;
                if f > 11_500.0 {
                    db -= ((f / 11_500.0).log2() * 10.0).min(18.0);
                }
                let hi_short = (ratio.log2() * 0.20).max(0.0);
                let mode_tau = (bell_tau * 1.04 * (-hi_short).exp2()).max(0.055);
                let w = std::f32::consts::TAU * f / sr;
                let damp = (-1.0 / (mode_tau * sr)).exp();
                self.cos[idx] = w.cos() * damp;
                self.sin[idx] = w.sin() * damp;

                let sign = if bi % 2 == 0 { 1.0 } else { -1.0 };
                let pan = (sign * (0.28 + 0.42 * (bi as f32 / BELL_MODES as f32)) * pan_w).clamp(-1.0, 1.0);
                let ang = (pan + 1.0) * std::f32::consts::FRAC_PI_4;
                let lvl = db_to_lin(db) * bell_gain;
                self.gl[idx] = lvl * ang.cos() * std::f32::consts::SQRT_2;
                self.gr[idx] = lvl * ang.sin() * std::f32::consts::SQRT_2;

                self.re[idx] *= keep;
                self.im[idx] *= keep;
                let phi = rand01(&mut rng) * std::f32::consts::TAU;
                self.add_re[idx] = phi.cos() * self.add_step;
                self.add_im[idx] = phi.sin() * self.add_step;
                idx += 1;
            }
        }
        self.n_modes = idx;

        // 7a. Initial bronze strike bloom (3-35 ms across 500 Hz - 6 kHz, present even at Impact=0!).
        self.noise_pos = (self.noise_pos + 7919) % noise::LEN;
        let bloom_gain = 0.50 * short_comp * vel_body * db_to_lin(edge_db * 0.85 + bell_lvl * 5.0);
        self.strike_bloom.strike(
            sr,
            (2250.0 * k.powf(0.55)).min(sr * 0.40),
            0.38,
            380.0,
            0.0012,
            0.020 + 0.016 * edge,
            bloom_gain,
            pan_w.min(1.0),
            5,
            0.22,
            (self.noise_pos + 5_003) % noise::LEN,
        );

        // 7b. Metallic shimmer wash (sustained bronze air under the plate modes + feeds FDN for realistic flatness!).
        let wash_gain = 0.064 * short_comp * vel_body * db_to_lin(edge_db * 0.90 + bell_lvl * 3.0 + character * 1.5);
        self.wash.strike(
            sr,
            (4600.0 * k.powf(0.45)).min(sr * 0.38),
            0.52,
            1500.0,
            0.0025,
            tau * lin(edge, 0.32, 0.65),
            wash_gain,
            pan_w.min(1.0),
            20,
            0.08,
            self.noise_pos,
        );

        // 7c. Bright initial plate air burst (6-16 kHz over first 12-30 ms, present even at Impact=0).
        let air_gain = 0.24 * vel_body * db_to_lin(edge_db * 0.65 + bell_lvl * 3.0 + character * 3.0);
        self.air_burst.strike(
            sr,
            (9500.0 * k.powf(0.22)).min(sr * 0.40),
            0.52,
            4200.0,
            0.0010,
            0.013 + 0.016 * edge,
            air_gain,
            pan_w.min(1.0),
            20,
            0.40,
            (self.noise_pos + 11_113) % noise::LEN,
        );

        // 8. Character splash burst: wide stereo metallic sizzle over 2-25 ms!
        //    Maschine Character=1 boosts 3-20ms by +10 dB and widens corr from +0.89 -> +0.27.
        let ch = character.clamp(0.0, 1.0);
        let splash_gain = 2.45 * ch.powf(1.45) * vel_body * (0.65 + 0.35 * edge);
        self.splash.strike(
            sr,
            (2800.0 * k.powf(0.45)).min(sr * 0.40),
            0.42,
            750.0,
            0.0016,
            0.012 + 0.010 * ch,
            splash_gain,
            (0.92 + 0.08 * width).min(1.0),
            8,
            0.35,
            (self.noise_pos + 31_337) % noise::LEN,
        );

        // 9. Calibrate the diffuse FDN tail (driven by `Tail`, `Decay`, `Edge`).
        let hf_damp = lin(edge, 0.70, 0.20);
        self.fdn.tune(sr, tau * 1.03, hf_damp);

        self.rng = rng;
        self.sounding = true;
    }

    pub(super) fn process_control_rate(&mut self) {}
    pub(super) fn process_modulation_rate(&mut self) {}

    pub(super) fn process_audio(&mut self, l: &mut [f32], r: &mut [f32]) -> bool {
        if !self.sounding {
            return false;
        }
        let n_modes = self.n_modes;
        let fdn_mix = self.fdn_mix;
        let fdn_width = self.fdn_width;
        let mut peak = 0.0f32;

        for (lo, ro) in l.iter_mut().zip(r.iter_mut()) {
            // Smooth strike energy injection into the modal bank.
            let injecting = self.add_left > 0;
            if injecting {
                self.add_left -= 1;
            }
            let (mut ml, mut mr) = (0.0f32, 0.0f32);
            for k in 0..n_modes {
                let (c, s) = (self.cos[k], self.sin[k]);
                let mut re = self.re[k];
                let mut im = self.im[k];
                if injecting {
                    let (ar, ai) = (self.add_re[k], self.add_im[k]);
                    re += ar;
                    im += ai;
                    // Rotate excitation phasor at the mode's exact frequency so injection is
                    // 100% phase-coherent at every frequency (no cancellation!).
                    self.add_re[k] = ar * c - ai * s;
                    self.add_im[k] = ar * s + ai * c;
                }
                let nre = re * c - im * s;
                let nim = re * s + im * c;
                self.re[k] = nre;
                self.im[k] = nim;
                ml += nim * self.gl[k];
                mr += nim * self.gr[k];
            }

            let (bl, br) = self.strike_bloom.next(&mut self.rng);
            let (wl, wr) = self.wash.next(&mut self.rng);
            let (al, ar) = self.air_burst.next(&mut self.rng);
            let (sl, sr_) = self.splash.next(&mut self.rng);
            let stick = self.stick.next(&mut self.rng);

            // Feed plate + metallic wash into the diffuse FDN (NOT the stick click, so `Tail`
            // never smears the stick transient and leaves 0-20 ms identical!).
            let (fl, fr) = self.fdn.tick(ml + wl * 1.6, mr + wr * 1.6, fdn_width);

            let out_l = (stick + ml + bl + wl + al + sl + fl * fdn_mix) * self.fade;
            let out_r = (stick + mr + br + wr + ar + sr_ + fr * fdn_mix) * self.fade;
            self.fade *= self.fade_k;

            *lo = out_l;
            *ro = out_r;
            peak = peak.max(out_l.abs()).max(out_r.abs());
        }

        let modes_live = (0..n_modes).any(|k| {
            let e = self.re[k] * self.re[k] + self.im[k] * self.im[k];
            e * (self.gl[k].abs() + self.gr[k].abs()) > 1e-10
        });
        if self.fade < 1e-5
            || (self.add_left == 0
                && !modes_live
                && !self.stick.active()
                && !self.strike_bloom.active()
                && !self.wash.active()
                && !self.air_burst.active()
                && !self.splash.active()
                && !self.fdn.active()
                && peak < 1e-5)
        {
            self.sounding = false;
        }
        true
    }

    pub(super) fn has_output_signal(&self) -> bool {
        self.sounding
    }
}

/// Plate spectral envelope (dB) vs reference frequency `f / k` (at default Tune 0.3, note 60).
fn plate_shape(f: f32) -> f32 {
    const PTS: [(f32, f32); 12] = [
        (250.0, -30.0),
        (380.0, -14.0),
        (520.0, -7.5),
        (800.0, -8.5),
        (1150.0, -8.5),
        (1750.0, 0.0),
        (2350.0, -2.5),
        (3400.0, -7.5),
        (5000.0, -11.5),
        (7500.0, -16.5),
        (11_000.0, -22.0),
        (16_000.0, -29.0),
    ];
    let x = f.max(1.0).log2();
    let i = PTS.iter().position(|p| p.0.log2() > x).unwrap_or(PTS.len());
    if i == 0 {
        return PTS[0].1 - 18.0 * (PTS[0].0.log2() - x);
    }
    if i == PTS.len() {
        return PTS[i - 1].1 - 18.0 * (x - PTS[i - 1].0.log2());
    }
    let (a, b) = (PTS[i - 1], PTS[i]);
    a.1 + (b.1 - a.1) * (x - a.0.log2()) / (b.0.log2() - a.0.log2())
}

#[inline]
fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db * 0.05)
}

#[inline]
fn white(s: &mut u32) -> f32 {
    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*s as i32) as f32 * (1.0 / 2_147_483_648.0)
}

#[inline]
fn rand01(s: &mut u32) -> f32 {
    *s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    (*s >> 8) as f32 * (1.0 / 16_777_216.0)
}
