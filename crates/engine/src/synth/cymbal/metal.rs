//! The Cymbal's Crash: DECKARD's own design on
//! [`modal_lite`](crate::synth::modal_lite), tuned against Maschine's renders (not a
//! port; docs/synth-cymbal.md §5). The Ride has its own engine in [`super::ride`].
//!
//! A struck plate: dozens of inharmonic modes scattered over the cymbal's band (the same
//! every strike), a noise wash and a stick click. Measured in Maschine at the defaults:
//! the Crash is bright (partials 4.7–7.8 kHz) and very wide, −60 dB at about 1.2 s.

use crate::synth::modal_lite::{Noise, Patch, Source, Voice, expmap, lin, metal, vel_gain};

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Kind {
    Crash,
}

pub(super) struct Metal {
    kind: Kind,
    voice: Voice,
    /// Crash: 0 tune, 1 decay, 2 density, 3 tone, 4 impact, 5 width, 6 mode, 7 velocity.
    p: [f32; 9],
}

impl Metal {
    pub(super) fn new(kind: Kind) -> Metal {
        let p = match kind {
            Kind::Crash => [0.3, 0.7, 1.0, 0.5, 0.7, 0.5, 0.0, 1.0, 0.0],
        };
        Metal { kind, voice: Voice::new(44_100.0), p }
    }
    pub(super) fn on_set_sample_rate(&mut self, sr: f32, _block: i32) {
        self.voice.set_sample_rate(sr);
    }
    pub(super) fn on_reset(&mut self) {
        self.voice.reset();
    }
    pub(super) fn on_choke(&mut self) {
        self.voice.choke();
    }
    pub(super) fn set_parameter(&mut self, i: u32, v: f32) {
        if let Some(x) = self.p.get_mut(i as usize) {
            *x = v;
        }
    }
    pub(super) fn set_note_on(&mut self, v: f32, key: u32) {
        let x = match self.kind {
            Kind::Crash => self.crash(v, key),
        };
        self.voice.strike(x);
    }
    pub(super) fn process_control_rate(&mut self) {}
    pub(super) fn process_modulation_rate(&mut self) {}
    pub(super) fn process_audio(&mut self, l: &mut [f32], r: &mut [f32]) -> bool {
        let on = self.voice.active();
        self.voice.process(l, r);
        on
    }
    pub(super) fn has_output_signal(&self) -> bool {
        self.voice.active()
    }

    fn crash(&self, vel: f32, key: u32) -> Patch {
        let [tune, decay, density, tone, impact, width, mode, velocity, _] = self.p;
        let k = ((tune - 0.3) * 1.5 + (key as f32 - 60.0) / 24.0).exp2();
        let tail = expmap(decay, 0.07, 0.34);
        let w = lin(width, 0.9, 1.0);
        let mut x = Patch::default();
        // Metallic rings longest with the most modes; Soft is mostly wash.
        let (n, ring, wash) = match mode as u32 {
            0 => (56, 1.0, 0.6),
            1 => (44, 0.75, 1.0),
            _ => (30, 0.5, 1.6),
        };
        let n = (n as f32 * lin(density, 0.4, 1.0)) as usize;
        let tilt = lin(tone, -4.0, 3.0);
        metal(&mut x, 11, n, 2500.0 * k, 13_000.0 * k, tilt, (4500.0 * k, 8000.0 * k), 6.0, tail * ring, 0.3, w);
        x.noise = Noise {
            level: 0.12 * wash,
            source: Source::Modal(20),
            freq: 6000.0 * k * lin(tone, 0.7, 1.3),
            q: 0.5,
            hp: 1800.0,
            attack: 0.002,
            decay: tail * 0.8,
            width: w,
        };
        x.click = Noise {
            level: lin(impact, 0.1, 0.6),
            source: Source::White,
            freq: 7000.0,
            q: 0.6,
            hp: 1500.0,
            attack: 0.0,
            decay: 0.003,
            width: 0.0,
        };
        x.scatter = true;
        x.gain = 0.045 * vel_gain(vel, velocity) * lin(impact, 0.7, 1.15);
        x
    }
}
