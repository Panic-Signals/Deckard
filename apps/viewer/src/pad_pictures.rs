//! The pads' pictures on the MK3's Pad mode page: for each of the focused group's
//! sounds, its sample with where it's playing, or the signal it has just made
//! (`deckard_engine::pad_scope`), and what it is. Made only while that page shows; the
//! engine watches the group only then.

use crate::App;
use deckard_engine::pad_scope::{COLUMNS, PADS};
use deckard_model::Sound;
use deckard_surface::pad_pictures::{PadKind, PadPicture};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::Arc;

/// The page that shows them.
const PAGE: &str = "pad_mode";
/// The most frames read for one column of a sample's waveform (a long sample is
/// sampled, not read whole).
const READ: usize = 4096;
/// Samples' waveforms kept before starting again.
const KEPT: usize = 256;

type Wave = Arc<Vec<(f32, f32)>>;

thread_local! {
    /// Samples' waveforms and the frames each is of, by file and the frames played.
    static WAVES: RefCell<HashMap<(String, (i64, i64)), (Wave, usize, usize)>> = RefCell::new(HashMap::new());
    /// The engine was last asked to watch a group.
    static WATCHING: Cell<bool> = const { Cell::new(false) };
    /// A picture was moving when they were last made.
    static MOVING: Cell<bool> = const { Cell::new(false) };
    /// The pictures last made, shown again while the project is being edited.
    static LAST: RefCell<Vec<PadPicture>> = const { RefCell::new(Vec::new()) };
}

/// Whether a pad's picture was moving when last made: the screens want drawing often.
pub(crate) fn moving() -> bool {
    MOVING.with(Cell::get)
}

/// What a sound is, for its picture: a sample, an instrument, an effect first in its
/// chain, or something else (the Audio plug-in, an empty chain).
pub(crate) fn kind(snd: &Sound) -> PadKind {
    match snd.slots.first() {
        Some(slot) if slot.module == "Sampler" => PadKind::Sample,
        Some(slot) if slot.module == "AudioModule" => PadKind::Other,
        Some(slot) if slot.is_instrument() => PadKind::Instrument,
        Some(_) => PadKind::Effect,
        None => PadKind::Other,
    }
}

/// `frames[from..to]` as [`COLUMNS`] columns of (low, high), the loudest reaching 1.
pub(crate) fn sample_wave(frames: &[[f32; 2]], from: usize, to: usize) -> Vec<(f32, f32)> {
    let (from, to) = (from.min(frames.len()), to.min(frames.len()));
    if to <= from {
        return Vec::new();
    }
    let n = to - from;
    let mut top = 0f32;
    let mut wave: Vec<(f32, f32)> = (0..COLUMNS)
        .map(|c| {
            let (a, b) = (from + c * n / COLUMNS, from + ((c + 1) * n / COLUMNS).max(c * n / COLUMNS + 1));
            let step = (b - a).div_ceil(READ).max(1);
            let (mut lo, mut hi) = (0f32, 0f32);
            for f in frames[a..b.min(to)].iter().step_by(step) {
                let m = (f[0] + f[1]) * 0.5;
                (lo, hi) = (lo.min(m), hi.max(m));
            }
            top = top.max(hi).max(-lo);
            (lo, hi)
        })
        .collect();
    if top > 1e-6 {
        for c in &mut wave {
            *c = (c.0 / top, c.1 / top);
        }
    }
    wave
}

/// A signal's columns as drawn: quiet ones lifted (a square root), so a soft note shows.
pub(crate) fn signal_wave(columns: &[(f32, f32)]) -> Vec<(f32, f32)> {
    let lift = |v: f32| v.signum() * v.abs().min(1.0).sqrt();
    columns.iter().map(|&(lo, hi)| (lift(lo), lift(hi))).collect()
}

/// Preferences ▸ Hardware: the switch, and what it does.
pub(crate) fn preference(ui: &mut eframe::egui::Ui, settings: &mut crate::settings::Settings) {
    use eframe::egui::{Label, RichText};
    ui.label("Pad pictures");
    ui.checkbox(&mut settings.pad_pictures, "Show sounds in Pad mode's tiles");
    ui.end_row();
    ui.label("");
    ui.add(
        Label::new(
            RichText::new(
                "On the MK3's Pad mode page, each pad shows its sample and where it's playing, or the sound it's making. \
                 Off: plain tiles, and the screens redraw less often.",
            )
            .weak(),
        )
        .wrap(),
    );
    ui.end_row();
}

impl App {
    /// The focused group's pads' pictures, while Pad mode's page shows (else none, and
    /// the engine stops watching).
    pub(crate) fn pad_pictures(&self) -> Vec<PadPicture> {
        let out = self.output.as_ref().and_then(|o| o.as_ref().ok());
        let shown = self.surface.page() == PAGE && self.settings.pad_pictures;
        // (The project in the middle of an edit: as they were, and still watched.)
        if shown && self.doc.as_ref().is_some_and(|d| d.try_borrow().is_err()) {
            return LAST.with_borrow(Clone::clone);
        }
        let doc = self.doc.as_ref().filter(|_| shown).map(|d| d.borrow());
        let Some(group) = doc.as_ref().and_then(|d| d.project().groups.get(self.group)) else {
            if WATCHING.replace(false)
                && let Some(out) = out
            {
                out.telemetry(|t| t.pad_scope.watch = None);
            }
            MOVING.set(false);
            LAST.with_borrow_mut(Vec::clear);
            return Vec::new();
        };
        // The zone of each sound's sample: the focused sound's focused zone, else its first.
        let zone = |s: usize, snd: &Sound| {
            let zones = snd.sampler.as_ref().map_or(0, |x| x.zones.len());
            if s == self.sound { self.zone.min(zones.saturating_sub(1)) } else { 0 }
        };
        let mut zones = [0; PADS];
        for (s, snd) in group.sounds.iter().enumerate().take(PADS) {
            zones[s] = zone(s, snd);
        }
        // What the engine has of the group (nothing until it has seen the request).
        let live = out.and_then(|out| {
            WATCHING.set(true);
            out.telemetry(|t| {
                t.pad_scope.watch = Some(self.group);
                t.pad_scope.zones = zones;
                (t.pad_scope.group == Some(self.group)).then(|| {
                    let waves: Vec<Vec<(f32, f32)>> = (0..PADS).map(|s| t.pad_scope.wave(s).to_vec()).collect();
                    (waves, t.pad_scope.heads)
                })
            })
        });
        let mut moving = false;
        let pictures: Vec<PadPicture> = (0..PADS)
            .map(|s| {
                let Some(snd) = group.sounds.get(s) else { return PadPicture::default() };
                let kind = kind(snd);
                let head = live.as_ref().and_then(|l| l.1[s]);
                if kind == PadKind::Sample
                    && let Some(z) = snd.sampler.as_ref().and_then(|x| x.zones.get(zones[s]))
                    && let Some((wave, from, to)) = self.sample_picture(z)
                {
                    let head = head.map(|f| ((f as f64 - from as f64) / (to - from).max(1) as f64).clamp(0.0, 1.0) as f32);
                    moving |= head.is_some();
                    return PadPicture { kind, wave, head };
                }
                let columns = live.as_ref().map_or(&[][..], |l| l.0[s].as_slice());
                moving |= columns.iter().any(|&(lo, hi)| hi - lo > 0.0);
                // (A sample not loaded: its signal, as any sound's.)
                let wave = if columns.is_empty() { vec![(0.0, 0.0); COLUMNS] } else { signal_wave(columns) };
                PadPicture { kind: if kind == PadKind::Sample { PadKind::Other } else { kind }, wave: Arc::new(wave), head: None }
            })
            .collect();
        MOVING.set(moving);
        LAST.with_borrow_mut(|last| last.clone_from(&pictures));
        pictures
    }

    /// A zone's sample as its picture: the waveform of the frames it plays, and those
    /// frames (from, to). None until the sample is loaded.
    fn sample_picture(&self, z: &deckard_model::Zone) -> Option<(Wave, usize, usize)> {
        let key = (z.sample.path.clone(), z.play_range);
        if let Some(kept) = WAVES.with_borrow(|w| w.get(&key).cloned()) {
            return Some(kept);
        }
        let path = self.samples.path_of(&z.sample, self.path.as_deref())?;
        let sample = self.samples.loaded(&path)?;
        let len = sample.frames.len();
        let (from, to) = if z.play_range.1 > z.play_range.0 {
            ((z.play_range.0 as usize).min(len), (z.play_range.1 as usize + 1).min(len))
        } else {
            (0, len)
        };
        let wave = Arc::new(sample_wave(&sample.frames, from, to));
        if wave.is_empty() {
            return None;
        }
        WAVES.with_borrow_mut(|w| {
            if w.len() >= KEPT {
                w.clear();
            }
            w.insert(key, (wave.clone(), from, to));
        });
        Some((wave, from, to))
    }
}
