//! The Kick's modal engines (Rasper, Snappy, Bold, Maple, Push): DECKARD's own designs on
//! [`modal_lite`](crate::synth::modal_lite), fitted to Maschine's renders (not ports;
//! docs/drum-engines-own.md).
//!
//! Every one is built the same way, as the renders show them:
//!
//! - a body: a sine falling to its note (Push holds its first pitch a while before), rising in
//!   over a few milliseconds, held, then decaying;
//! - two shell modes above or below it, ringing a share of the body's time;
//! - a click, rising in over a few milliseconds: the knock;
//! - the shell's noise: a band of noise from a few hundred Hz up, under the whole first
//!   100 ms, which is most of what gives these kicks their knock;
//! - Snappy's Punch knobs act on that noise and Snap trades the click for it; Maple adds a room,
//!   a pink tail its Size stretches. Rasper's Crispness knobs do nothing in Maschine, so they do
//!   nothing here.
//!
//! Tune and the note are one pitch control. A softer strike loses the click and the noise
//! faster than the body. The numbers are in `bd_designs.rs`.

use super::bd_designs::{BOLD, MAPLE, PUSH, RASPER, SNAPPY};
use crate::synth::modal_lite::{Noise, Osc, Patch, Source, Voice, hardness};

#[derive(Clone, Copy)]
pub enum Kind {
    Jungle,
    Medio,
    SubSnappy,
    Acoustic,
    Pusher,
}

/// One engine's sound, fitted to Maschine's renders.
pub(super) struct Design {
    /// Octaves the pitch moves per 12 steps of Tune or note.
    pub(super) octaves: f32,
    /// The body: where it settles (Hz) on note 60 at the middle of Tune, where it starts (×
    /// that), the fall's time constant (s), its rise (s), hold (s) and drive.
    pub(super) f_end: f32,
    pub(super) f_start: f32,
    pub(super) fall: f32,
    /// How long the pitch stays at its start before it falls (s): Push holds its push.
    /// The body's front boost: × (1 + amount), falling with this time constant (s).
    pub(super) front: (f32, f32),
    pub(super) pitch_hold: f32,
    pub(super) attack: f32,
    pub(super) hold: f32,
    pub(super) drive: f32,
    /// The tail's time constant at the middle of Decay (s), × at Decay 0 and 1, and its log
    /// change per octave of tuning.
    pub(super) tail: f32,
    pub(super) tail0: f32,
    pub(super) tail1: f32,
    pub(super) tail_tune: f32,
    /// Shell modes: ratio to the body, dB against it, decay as a share of the tail.
    pub(super) modes: [(f32, f32, f32); 2],
    /// The modes' pitch bend at the strike (octaves).
    pub(super) bend: f32,
    /// The click: dB, band-pass Hz and Q, decay and attack (s). Maschine's knock comes a few
    /// milliseconds into the strike, not on its first sample.
    pub(super) click: (f32, f32, f32, f32, f32),
    /// The shell's noise: dB, band-pass Hz and Q, high-pass Hz, attack and decay (s).
    pub(super) shell: (f32, f32, f32, f32, f32, f32),
    /// dB on the body per octave of tuning.
    pub(super) tune_db: f32,
    /// Per unit of Impact from 0.75: dB on the body, dB on the click and noise, and the
    /// share the start pitch moves.
    pub(super) impact_body: f32,
    pub(super) impact_hi: f32,
    pub(super) impact_pitch: f32,
    /// dB on the click and noise per unit of Punch below 1.
    pub(super) punch_db: f32,
    /// How the body falls with a softer strike (dB, two terms), and how much further the click
    /// and noise fall.
    pub(super) soft: (f32, f32, f32),
    pub(super) gain: f32,
    pub(super) snappy: Option<SnappyKnobs>,
    pub(super) maple: Option<MapleKnobs>,
}

/// Snappy's own knobs, on the shell's noise.
pub(super) struct SnappyKnobs {
    /// dB on the noise at Punch Amount 0.
    pub(super) amount_db: f32,
    /// × the noise's decay at Punch Decay 1 (÷ at 0).
    pub(super) decay: f32,
    /// Punch Mode B: × its band, dB.
    pub(super) mode_b: (f32, f32),
    /// Per unit of Snap from 0.5: dB on the click, × the noise's attack (per half), dB on the noise.
    pub(super) snap_click: f32,
    pub(super) snap_attack: f32,
    pub(super) snap_noise: f32,
}

/// Maple's own knobs.
pub(super) struct MapleKnobs {
    /// Octaves Skin Tune moves the shell modes, end to end.
    pub(super) skin: f32,
    /// The room: dB against the body at Room Amount 0.75, band-pass Hz and Q, decay (s) at
    /// the middle of Size and × at its ends.
    pub(super) room_db: f32,
    pub(super) room_freq: f32,
    pub(super) room_q: f32,
    pub(super) room_decay: f32,
    pub(super) room_size: f32,
    /// Room Character B: × the band, dB, × the decay.
    pub(super) b: (f32, f32, f32),
}

fn db(x: f32) -> f32 {
    10f32.powf(x / 20.0)
}

/// One modal Kick engine.
pub struct Bd {
    kind: Kind,
    voice: Voice,
    /// The core's parameters as set (core numbering: see [`Bd::set`]).
    p: [f32; 8],
}

impl Bd {
    pub fn new(kind: Kind, sr: f32) -> Bd {
        // Defaults: tune 0.5, decay 0.5, impact 0.75, punch 1, the engine's own at
        // their stored defaults, velocity scale 1.
        let p = match kind {
            Kind::Jungle => [0.5, 0.5, 0.75, 1.0, 0.34, 0.5, 0.0, 1.0],
            Kind::Medio => [0.5, 0.5, 0.75, 0.5, 1.0, 0.5, 0.0, 1.0],
            Kind::SubSnappy | Kind::Pusher => [0.5, 0.5, 0.75, 1.0, 1.0, 0.0, 0.0, 0.0],
            Kind::Acoustic => [0.5, 0.5, 0.5, 0.75, 0.5, 0.75, 0.0, 1.0],
        };
        Bd { kind, voice: Voice::new(sr), p }
    }

    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.voice.reset();
    }

    /// `setParameter(i, v)` in the core's numbering:
    /// - Rasper: 0 tune, 1 decay, 2 impact, 3 punch, 4 crispness decay, 5 amount,
    ///   6 mode, 7 velocity;
    /// - Snappy: 0 tune, 1 decay, 2 impact, 3 snap, 4 punch amount, 5 punch decay,
    ///   6 punch mode, 7 velocity;
    /// - Bold, Push: 0 tune, 1 decay, 2 impact, 3 punch, 4 velocity;
    /// - Maple: 0 skin tune, 1 tune, 2 decay, 3 impact, 4 room size, 5 room amount,
    ///   6 room character, 7 velocity.
    pub fn set(&mut self, i: usize, v: f32) {
        if let Some(x) = self.p.get_mut(i) {
            *x = v;
        }
    }

    pub fn note_on(&mut self, vel: f32, note: u32) {
        let patch = self.patch(vel, note);
        self.voice.strike(patch);
    }

    #[allow(dead_code)]
    pub fn note_off(&mut self, _note: u32) {}

    pub fn choke(&mut self) {
        self.voice.choke();
    }

    pub fn control(&mut self) {}

    pub fn active(&self) -> bool {
        self.voice.active()
    }

    /// Renders into `l`/`r`; returns whether it sounds.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) -> bool {
        let on = self.voice.active();
        self.voice.process(l, r);
        on
    }

    /// The strike for `vel` (0..1) on `note`.
    fn patch(&self, vel: f32, note: u32) -> Patch {
        let p = &self.p;
        // Tune, decay, impact, punch, velocity setting; Snappy's and Maple's own knobs.
        let (d, tune, decay, impact, punch, velocity) = match self.kind {
            Kind::Jungle => (&RASPER, p[0], p[1], p[2], p[3], p[7]),
            Kind::Medio => (&SNAPPY, p[0], p[1], p[2], 1.0, p[7]),
            Kind::SubSnappy => (&BOLD, p[0], p[1], p[2], p[3], p[4]),
            Kind::Pusher => (&PUSH, p[0], p[1], p[2], p[3], p[4]),
            Kind::Acoustic => (&MAPLE, p[1], p[2], p[3], 1.0, p[7]),
        };
        strike(d, Knobs { tune, decay, impact, punch, velocity, own: *p }, vel, note)
    }
}

/// The knobs a strike reads.
struct Knobs {
    tune: f32,
    decay: f32,
    impact: f32,
    punch: f32,
    velocity: f32,
    /// The core's parameters, for Snappy's and Maple's own.
    own: [f32; 8],
}

fn strike(d: &Design, k: Knobs, vel: f32, note: u32) -> Patch {
    let steps = (k.tune - 0.5) * 24.0 + (note as f32 - 60.0);
    let pitch = (steps / 12.0 * d.octaves).exp2();
    let soft = 1.0 - hardness(vel, k.velocity);
    let tail = d.tail
        * if k.decay < 0.5 { d.tail0.powf(1.0 - 2.0 * k.decay) } else { d.tail1.powf(2.0 * k.decay - 1.0) }
        * (d.tail_tune * steps / 12.0).exp();
    let body = -(d.soft.0 * soft + d.soft.1 * soft * soft) + d.impact_body * (k.impact - 0.75) + d.tune_db * steps / 12.0;
    let hi = body - d.soft.2 * soft + d.impact_hi * (k.impact - 0.75) + d.punch_db * (k.punch - 1.0);
    let f_end = d.f_end * pitch;
    let (mut click_db, mut noise_db) = (d.click.0, d.shell.0);
    let (mut noise_freq, mut noise_attack, mut noise_decay) = (d.shell.1, d.shell.4, d.shell.5);
    if let Some(s) = &d.snappy {
        let [_, _, _, snap, amount, punch_decay, mode, _] = k.own;
        noise_db += s.amount_db * (1.0 - amount);
        noise_decay *= s.decay.powf(2.0 * (punch_decay - 0.5));
        if mode >= 0.5 {
            noise_freq *= s.mode_b.0;
            noise_db += s.mode_b.1;
        }
        click_db += s.snap_click * (snap - 0.5);
        noise_attack *= s.snap_attack.powf(2.0 * (snap - 0.5));
        noise_db += s.snap_noise * (snap - 0.5);
    }
    let skin = d.maple.as_ref().map_or(1.0, |m| (m.skin * (k.own[0] - 0.5)).exp2());
    let mut x = Patch::default();
    x.osc = Osc {
        level: db(body),
        f_start: f_end * d.f_start * (1.0 + d.impact_pitch * (k.impact - 0.75)).max(0.2),
        f_end,
        fall: d.fall,
        pitch_hold: d.pitch_hold,
        hold: d.hold,
        decay: tail,
        drive: d.drive,
        attack: d.attack,
        punch: d.front.0,
        punch_fall: d.front.1,
    };
    for &(ratio, level, share) in &d.modes {
        x.mode(f_end * ratio * skin, db(level + body), tail * share, 0.0);
    }
    x.bend = d.bend;
    x.bend_fall = d.fall;
    x.click = Noise {
        level: db(click_db + hi),
        source: Source::White,
        freq: d.click.1,
        q: d.click.2,
        hp: 60.0,
        attack: d.click.4,
        decay: d.click.3,
        width: 0.0,
    };
    x.noise = Noise {
        level: db(noise_db + hi),
        source: Source::White,
        freq: noise_freq,
        q: d.shell.2,
        hp: d.shell.3,
        attack: noise_attack,
        decay: noise_decay,
        width: 0.0,
    };
    if let Some(m) = &d.maple {
        let [_, _, _, _, size, amount, character, _] = k.own;
        if amount > 0.0 {
            let b = character >= 0.5;
            x.wires = Noise {
                level: db(m.room_db + body + 20.0 * (amount / 0.75).log10() + if b { m.b.1 } else { 0.0 }),
                source: Source::Pink,
                freq: m.room_freq * if b { m.b.0 } else { 1.0 },
                q: m.room_q,
                hp: 40.0,
                attack: 0.005,
                decay: m.room_decay * m.room_size.powf(2.0 * (size - 0.5)) * if b { m.b.2 } else { 1.0 },
                width: 0.0,
            };
        }
    }
    x.gain = db(d.gain);
    x
}
