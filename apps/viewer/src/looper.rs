//! The Looper in the app (docs/superpowers/specs/2026-12-01-looper-design.md): what its
//! engine asks for (a tempo, the song started), and its loop kept as a WAV in the
//! project's Recordings folder, named in the plug-in's state.
//!
//! A loop's file is never removed here: a new or changed loop goes to a new file, and
//! the one before stays (the project's backup may still name it).

use crate::App;
use deckard_plugins::native::{LooperState, LooperView, Request};
use deckard_plugins::{Shared, Slot};
use deckard_surface::widget::cassette::Cassette;
use eframe::egui;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// How often a project with a Looper looks at it (its requests come from the audio thread).
const PACE: std::time::Duration = std::time::Duration::from_millis(50);
/// And while none of them is recording or playing.
const IDLE_PACE: std::time::Duration = std::time::Duration::from_millis(250);
/// The frames copied out of a loop each time its instance is held.
const SLICE: usize = 8192;
/// The folder (beside the project) the loops' files are in.
const FOLDER: &str = "Recordings";

fn is_looper(p: &Shared) -> bool {
    p.cid() == deckard_plugins::looper::CLASS.cid
}

/// The loop files that weren't found, each tried and said once: (the Looper's slot, the
/// file's name). `add` notes `key` as one; whether it was one already.
fn missing(ctx: &egui::Context, key: &(Slot, String), add: bool) -> bool {
    ctx.data_mut(|d| {
        let set = d.get_temp_mut_or_default::<HashSet<(Slot, String)>>(egui::Id::new("deckard-loops-missing"));
        if add { !set.insert(key.clone()) } else { set.contains(key) }
    })
}

/// The loop in `p` as it is at one moment (its frames, their rate and its version),
/// taken a slice at a time so the audio thread is never kept waiting for long. None
/// while there is none.
fn copy_loop(p: &Shared) -> Option<(Vec<[f32; 2]>, u32, u64)> {
    'again: loop {
        let view = p.lock().ok()?.looper()?;
        let mut frames: Vec<[f32; 2]> = Vec::new();
        loop {
            let at = frames.len();
            frames.resize(at + SLICE, [0.0; 2]);
            let g = p.lock().ok()?;
            if g.looper()?.version != view.version {
                continue 'again;
            }
            let n = g.loop_copy(at, &mut frames[at..]);
            frames.truncate(at + n);
            if n < SLICE {
                break;
            }
        }
        return (!frames.is_empty()).then_some((frames, view.sample_rate, view.version));
    }
}

/// `frames` as a 32-bit float WAV at `path`.
fn write_wav(path: &Path, frames: &[[f32; 2]], rate: u32) -> Result<(), String> {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate.max(1), bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| e.to_string())?;
    for &s in frames.iter().flatten() {
        w.write_sample(s).map_err(|e| e.to_string())?;
    }
    w.finalize().map_err(|e| e.to_string())
}

/// A name no file in `dir` has: "Loop <date>T<time>.wav", numbered when two are made at once.
fn free_name(dir: &Path) -> String {
    let stamp = crate::recorder::timestamp();
    (1..)
        .map(|n| if n == 1 { format!("Loop {stamp}.wav") } else { format!("Loop {stamp} {n}.wav") })
        .find(|name| !dir.join(name).exists())
        .unwrap_or_default()
}

impl App {
    /// Each frame: every Looper's requests are carried out (its tempo becomes the
    /// project's, the song starts), a state it changed by itself goes into the project,
    /// and one whose loop is still in its file gets it. No instance is waited for: one
    /// the audio thread holds is looked at next time.
    pub(crate) fn poll_loopers(&mut self, ctx: &egui::Context) {
        let latency = match &self.output {
            Some(Ok(out)) => (out.latency().as_secs_f64() * f64::from(out.rate)).round() as usize,
            _ => 0,
        };
        let (mut requests, mut stored, mut wanted, mut any, mut busy) = (Vec::new(), Vec::new(), Vec::new(), false, false);
        for (slot, p) in self.samples.plugins.instances().filter(|(_, p)| is_looper(p)) {
            any = true;
            let Ok(mut g) = p.try_lock() else { continue };
            busy |= g.looper().is_some_and(|v| v.rate != 0.0 || !matches!(v.state, LooperState::Empty | LooperState::Loaded));
            g.latency(latency);
            while let Some(r) = g.take_request() {
                requests.push(r);
            }
            if g.looper().is_some_and(|v| v.state == LooperState::Empty) && !g.loop_file().is_empty() {
                wanted.push((*slot, p.clone(), g.loop_file()));
            }
            if g.changed_by_itself() {
                g.take_dirty();
                let chunk = g.save_chunk();
                g.mark_saved(chunk.clone());
                stored.push((*slot, chunk));
            }
        }
        if !any {
            return;
        }
        // (Often while one records or plays; now and then otherwise, for a press that
        // came by a note.)
        ctx.request_repaint_after(if busy { PACE } else { IDLE_PACE });
        if let Some(doc) = self.doc.clone() {
            for (slot, chunk) in stored {
                // (A Looper not in the project any more has nowhere to store it.)
                let _ = crate::store_chunk(&mut doc.borrow_mut(), slot, chunk);
            }
        }
        for (slot, p, name) in wanted {
            self.fetch_loop(ctx, slot, &p, name);
        }
        for r in requests {
            match r {
                Request::Tempo(bpm) => crate::layout::apply_acts(self, vec![crate::layout::Act::SetTempo(bpm)]),
                Request::Play { from_start: true } => self.restart(),
                Request::Play { from_start: false } => self.transport_play(),
            }
        }
    }

    /// The Looper `p` (in `slot`) gets the loop its state names, from the project's
    /// Recordings folder. A file that can't be read is said in the status, once.
    fn fetch_loop(&mut self, ctx: &egui::Context, slot: Slot, p: &Shared, name: String) {
        let key = (slot, name);
        if missing(ctx, &key, false) {
            return;
        }
        match deckard_engine::sample::Sample::load(&self.sample_dir(FOLDER).join(&key.1)) {
            Ok(sample) => {
                if let Ok(mut g) = p.lock() {
                    g.loop_load(&sample.frames, sample.rate);
                }
            }
            Err(e) => {
                self.status = format!("the Looper's loop {} was not loaded: {e}", key.1);
                missing(ctx, &key, true);
            }
        }
    }

    /// Before the project is written to `project` (none: where it already is): every
    /// loop that isn't in a file as it is now is written to one in the Recordings
    /// folder beside it, and the Looper's state names it (the state goes into the
    /// project with the others, [`App::store_plugin_states`]). A project saved to
    /// another folder takes its loops' files along. What went wrong, to add to the
    /// save's status ("" when nothing did).
    pub(crate) fn store_loops(&mut self, project: Option<&Path>) -> String {
        let here = self.doc.as_ref().and_then(|d| d.borrow().path().map(Path::to_path_buf));
        let Some(dir) = project.map(Path::to_path_buf).or(here).and_then(|p| p.parent().map(|d| d.join(FOLDER))) else {
            return String::new();
        };
        let from = self.sample_dir(FOLDER);
        let loopers: Vec<Shared> = self.samples.plugins.instances().filter(|(_, p)| is_looper(p)).map(|(_, p)| p.clone()).collect();
        let mut problems = String::new();
        for p in loopers {
            if let Err(e) = store_loop(&p, &dir, &from) {
                problems += &format!("; a loop was not saved: {e}");
            }
        }
        problems
    }
}

/// [`App::store_loops`] for one Looper: its loop into `dir`, copied from `from` when it
/// is in its file there already.
fn store_loop(p: &Shared, dir: &Path, from: &Path) -> Result<(), String> {
    let (view, name) = {
        let g = p.lock().map_err(|e| e.to_string())?;
        let Some(view) = g.looper() else { return Ok(()) };
        (view, g.loop_file())
    };
    if view.filed {
        let (there, had): (PathBuf, PathBuf) = (dir.join(&name), from.join(&name));
        if there.exists() {
            return Ok(());
        }
        if had.exists() {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            return std::fs::copy(&had, &there).map(|_| ()).map_err(|e| format!("{}: {e}", there.display()));
        }
    }
    let Some((frames, rate, version)) = copy_loop(p) else { return Ok(()) };
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let name = free_name(dir);
    write_wav(&dir.join(&name), &frames, rate).map_err(|e| format!("{name}: {e}"))?;
    // (A loop changed while it was written is written again at the next save.)
    let mut g = p.lock().map_err(|e| e.to_string())?;
    if g.looper().is_some_and(|v| v.version == version) {
        g.set_loop_file(&name);
    }
    Ok(())
}

/// How long an armed Looper's light is on, and off.
const BLINK: f64 = 0.25;

thread_local! {
    /// Each Looper's view as last read: shown while the audio thread has its instance.
    static SHOWN: std::cell::RefCell<std::collections::HashMap<Slot, LooperView>> = Default::default();
    /// Each Looper's waveform as last read: the loop's version, and its columns.
    static WAVES: std::cell::RefCell<std::collections::HashMap<Slot, (u64, Vec<(f32, f32)>)>> = Default::default();
}

/// What a Looper's cassette shows of `v`, `seconds` on the app's clock (an armed
/// Looper's light blinks by it).
pub(crate) fn cassette_of(v: &LooperView, seconds: f64) -> Cassette {
    let label = match v.state {
        LooperState::Empty | LooperState::Armed if v.tempo <= 0.0 => String::new(),
        LooperState::Recording => format!("{:.1} s", v.seconds),
        _ if v.bars == 1 => format!("1 bar · {:.2}", v.tempo),
        _ if v.bars > 1 => format!("{} bars · {:.2}", v.bars, v.tempo),
        _ => format!("{:.1} s", v.seconds),
    };
    Cassette {
        loaded: v.state == LooperState::Recording || v.tempo > 0.0,
        place: v.place,
        turns: v.turns,
        lit: match v.state {
            LooperState::Recording | LooperState::Dubbing => true,
            LooperState::Armed => (seconds / BLINK) as u64 % 2 == 0,
            _ => false,
        },
        label,
    }
}

impl App {
    /// What the Looper in `slot` is doing, when one is there. Read without waiting on
    /// the audio thread: while it has the instance, the last view read stays.
    pub(crate) fn looper_shown(&self, slot: Slot) -> Option<LooperView> {
        let p = self.samples.plugins.existing(slot).filter(is_looper)?;
        if let Ok(g) = p.try_lock() {
            let v = g.looper()?;
            SHOWN.with(|s| s.borrow_mut().insert(slot, v));
            return Some(v);
        }
        SHOWN.with(|s| s.borrow().get(&slot).copied())
    }

    /// The cassette of the Looper in `slot`, when one is there.
    pub(crate) fn cassette(&self, slot: Slot) -> Option<Cassette> {
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
        self.looper_shown(slot).map(|v| cassette_of(&v, seconds))
    }

    /// The loop of the Looper in `slot` as `columns` of (lowest, highest), read again
    /// only when the loop has changed (or the width has). Empty while there is none.
    pub(crate) fn loop_wave(&self, slot: Slot, columns: usize) -> Vec<(f32, f32)> {
        let Some(view) = self.looper_shown(slot) else { return Vec::new() };
        let cached =
            WAVES.with(|w| w.borrow().get(&slot).filter(|(v, cols)| *v == view.version && cols.len() == columns).map(|(_, c)| c.clone()));
        if let Some(wave) = cached {
            return wave;
        }
        let Some(p) = self.samples.plugins.existing(slot) else { return Vec::new() };
        let Ok(g) = p.try_lock() else { return Vec::new() };
        let mut wave = Vec::with_capacity(columns);
        g.loop_peaks(columns, &mut wave);
        drop(g);
        if wave.len() == columns {
            WAVES.with(|w| w.borrow_mut().insert(slot, (view.version, wave.clone())));
        }
        wave
    }

    /// A copy of the loop of the Looper in `slot` as a new take in the project's
    /// Recordings folder (to drag to another sound): its file. A later change to the
    /// loop leaves it as it was.
    pub(crate) fn loop_take(&self, slot: Slot) -> Option<PathBuf> {
        let p = self.samples.plugins.existing(slot).filter(is_looper)?;
        let (frames, rate, _) = copy_loop(&p)?;
        let dir = self.sample_dir(FOLDER);
        std::fs::create_dir_all(&dir).ok()?;
        let path = dir.join(free_name(&dir));
        write_wav(&path, &frames, rate).ok()?;
        Some(path)
    }

    /// The focused slot's cassette, when it is a Looper (for the controller's screens).
    pub(crate) fn focused_cassette(&self) -> Option<Cassette> {
        let i = self.slot.filter(|_| !self.channel)?;
        self.cassette(self.plugin_slot_key(self.chain(), i))
    }
}
