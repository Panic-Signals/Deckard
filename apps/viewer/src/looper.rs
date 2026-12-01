//! The Looper in the app (docs/superpowers/specs/2026-12-01-looper-design.md): what its
//! engine asks for (a tempo, the song started), and its loop kept as a WAV in the
//! project's Recordings folder, named in the plug-in's state.
//!
//! A loop's file is never removed here: a new or changed loop goes to a new file, and
//! the one before stays (the project's backup may still name it).

use crate::App;
use deckard_plugins::native::{LooperState, Request};
use deckard_plugins::{Shared, Slot};
use eframe::egui;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// How often a project with a Looper looks at it (its requests come from the audio thread).
const PACE: std::time::Duration = std::time::Duration::from_millis(50);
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
        let (mut requests, mut stored, mut wanted, mut any) = (Vec::new(), Vec::new(), Vec::new(), false);
        for (slot, p) in self.samples.plugins.instances().filter(|(_, p)| is_looper(p)) {
            any = true;
            let Ok(mut g) = p.try_lock() else { continue };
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
        ctx.request_repaint_after(PACE);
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
