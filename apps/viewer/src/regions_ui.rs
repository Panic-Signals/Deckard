//! Audio regions in the app (docs/superpowers/specs, "Arranger tracks"): dropping an
//! audio file on a sound adds a region of it, and the Song view selects, moves, trims,
//! splits, duplicates and deletes them. The document's side is `deckard_doc`'s regions.
//! What's selected, which Groups are open in the Song view and the regions' waveforms
//! are kept here, not on the `App`, and let go of when a project is opened.

use crate::App;
use deckard_engine::sample::Sample;
use deckard_model::Project;
use deckard_model::region::{Region, resolved_path, seconds_between, stored_path, tick_after};
use eframe::egui;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

#[derive(Debug, Clone, PartialEq)]
pub enum RegionAct {
    Select,
    /// To sound (group, sound) at this tick.
    Move((usize, usize), i64),
    /// The start edge to this tick: `position` and `start` move together.
    TrimStart(i64),
    /// The end edge to this tick.
    TrimEnd(i64),
    Split(i64),
    Duplicate,
    Delete,
}

/// A region's waveform: the low and high of each of its columns.
#[derive(Clone)]
pub(crate) enum Peaks {
    /// Being worked out.
    Pending,
    Ready(Arc<Vec<(f32, f32)>>),
    /// The file isn't found (or doesn't read).
    Missing,
}

/// Which waveform: the file, and the frames of it the region plays.
type PeaksKey = (PathBuf, u64, u64);

/// How many columns a region's waveform has.
const COLUMNS: usize = 1024;

#[derive(Default)]
struct State {
    /// The selected region: its Sound (group, sound) and itself, found there afresh
    /// each time (its index moves with edits and undos).
    selected: Option<(usize, usize, Region)>,
    /// Groups opened to show their sounds' tracks.
    open: HashSet<usize>,
    peaks: HashMap<PeaksKey, Peaks>,
    /// Where the workers send the waveforms they've worked out.
    done: Option<(Sender<(PeaksKey, Peaks)>, Receiver<(PeaksKey, Peaks)>)>,
}

impl State {
    /// Take in the waveforms the workers have finished.
    fn collect(&mut self) {
        if let Some((_, rx)) = &self.done {
            for (key, peaks) in rx.try_iter() {
                self.peaks.insert(key, peaks);
            }
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Forget the selection and the open Groups (a project was opened).
pub(crate) fn forget() {
    STATE.with(|s| *s.borrow_mut() = State::default());
}

/// Whether any region's waveform is still being worked out.
#[cfg(test)]
pub(crate) fn peaks_pending() -> bool {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.collect();
        s.peaks.values().any(|p| matches!(p, Peaks::Pending))
    })
}

/// The waveform of frames `start..start + frames` of `file`. The first ask starts a
/// worker on it (`Pending` till it's done, and `ctx` repaints then); a file that isn't
/// there is `Missing` straight away.
pub(crate) fn peaks(ctx: &egui::Context, file: &Path, start: u64, frames: u64) -> Peaks {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        s.collect();
        let key = (file.to_path_buf(), start, frames);
        if let Some(p) = s.peaks.get(&key) {
            return p.clone();
        }
        let p = if file.is_file() { Peaks::Pending } else { Peaks::Missing };
        s.peaks.insert(key.clone(), p.clone());
        if matches!(p, Peaks::Pending) {
            let tx = s.done.get_or_insert_with(channel).0.clone();
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let peaks = Sample::load(&key.0).map_or(Peaks::Missing, |smp| Peaks::Ready(Arc::new(columns(&smp, start, frames))));
                if tx.send((key, peaks)).is_ok() {
                    ctx.request_repaint();
                }
            });
        }
        p
    })
}

/// The low and high (of the channels' mix) in each of [`COLUMNS`] columns of frames
/// `start..start + frames` of `smp`.
fn columns(smp: &Sample, start: u64, frames: u64) -> Vec<(f32, f32)> {
    let len = smp.frames.len();
    let a = (start as usize).min(len);
    let b = (start.saturating_add(frames) as usize).min(len);
    let n = b - a;
    if n == 0 {
        return Vec::new();
    }
    let cols = COLUMNS.min(n);
    (0..cols)
        .map(|c| {
            let (f0, f1) = (a + n * c / cols, (a + n * (c + 1) / cols).max(a + n * c / cols + 1));
            smp.frames[f0..f1.min(b)].iter().fold((0f32, 0f32), |(lo, hi), f| {
                let v = (f[0] + f[1]) * 0.5;
                (lo.min(v), hi.max(v))
            })
        })
        .collect()
}

/// Nothing selected: something else (a pattern clip, notes, the Pattern Editor) is the
/// user's selection now, and takes the keys.
pub(crate) fn deselect() {
    select(None);
}

fn select(at: Option<(usize, usize, Region)>) {
    STATE.with(|s| s.borrow_mut().selected = at);
}

/// Frames of a file at `rate` between two ticks (`a <= b`).
fn frames_between(p: &Project, a: i64, b: i64, rate: u32) -> i64 {
    (seconds_between(p, a, b) * rate as f64).round() as i64
}

/// The tick where playing `frames` frames from `tick` ends.
fn tick_of(p: &Project, tick: i64, frames: i64, rate: u32) -> i64 {
    tick_after(p, tick, frames as f64 / rate.max(1) as f64)
}

/// `r` with its start edge at `tick`, the audio staying where it is: the edge stops at
/// the song's start, at the file's start, and a frame short of the end.
fn trimmed_start(p: &Project, r: &Region, tick: i64) -> Region {
    let tick = tick.max(0);
    let rate = r.rate;
    let delta = if tick >= r.position { frames_between(p, r.position, tick, rate) } else { -frames_between(p, tick, r.position, rate) };
    let delta = delta.clamp(-(r.start as i64), r.frames as i64 - 1);
    let position = if delta >= 0 {
        tick_of(p, r.position, delta, rate)
    } else {
        // The earliest tick no further back than the file allows (and not before 0).
        let (mut lo, mut hi) = (tick.min(r.position), r.position);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if frames_between(p, mid, r.position, rate) <= -delta { hi = mid } else { lo = mid + 1 }
        }
        lo
    };
    Region { position, start: (r.start as i64 + delta) as u64, frames: (r.frames as i64 - delta) as u64, ..r.clone() }
}

/// `r` with its end at `tick`: at least a frame, at most the file's end.
fn trimmed_end(p: &Project, r: &Region, tick: i64) -> Region {
    let frames = if tick <= r.position { 1 } else { frames_between(p, r.position, tick, r.rate) };
    let most = r.length.saturating_sub(r.start).max(1) as i64;
    Region { frames: frames.clamp(1, most) as u64, ..r.clone() }
}

impl App {
    /// The selected region (group, sound, index): `None` once it's no longer on its
    /// Sound (an undo, an edit, or its Group or Sound gone or shifted).
    pub(crate) fn selected_region(&self) -> Option<(usize, usize, usize)> {
        let (g, s, r) = STATE.with(|s| s.borrow().selected.clone())?;
        let doc = self.doc.as_ref()?.try_borrow().ok()?;
        let i = doc.project().groups.get(g)?.sounds.get(s)?.regions.iter().position(|x| *x == r)?;
        Some((g, s, i))
    }

    /// The status line names how many regions' files aren't found (the project was just
    /// opened).
    pub(crate) fn say_missing_regions(&mut self) {
        let Some(doc) = self.doc.clone() else { return };
        let d = doc.borrow();
        let n = d
            .project()
            .groups
            .iter()
            .flat_map(|g| &g.sounds)
            .flat_map(|s| &s.regions)
            .filter(|r| !resolved_path(d.path(), &r.path).is_file())
            .count();
        match n {
            0 => {}
            1 => self.status = "1 audio clip's file is missing".into(),
            n => self.status = format!("{n} audio clips' files are missing"),
        }
    }

    /// Whether Group `g` is open in the Song view.
    pub(crate) fn group_open(&self, g: usize) -> bool {
        STATE.with(|s| s.borrow().open.contains(&g))
    }

    pub(crate) fn toggle_group_open(&mut self, g: usize) {
        STATE.with(|s| {
            let open = &mut s.borrow_mut().open;
            if !open.remove(&g) {
                open.insert(g);
            }
        });
    }

    /// Sound (g, s) given `regions`, one undo step; `pick` is the region to select after.
    fn commit_regions(&mut self, g: usize, s: usize, regions: Vec<Region>, label: &str, pick: Option<&Region>) {
        let Some(doc) = self.doc.clone() else { return };
        if let Err(e) = doc.borrow_mut().set_regions(g, s, regions, label) {
            self.status = format!("can't edit the audio clip: {e}");
            return;
        }
        let there = pick.filter(|p| doc.borrow().project().groups[g].sounds[s].regions.contains(p));
        select(there.map(|p| (g, s, p.clone())));
    }

    /// Add a region of `file` on sound `s` of group `g`, whole, at `tick`.
    pub(crate) fn drop_audio(&mut self, g: usize, s: usize, tick: i64, file: PathBuf) {
        // Dropped from the desktop onto the Song view's row: the drop is the row's, so
        // the app doesn't also load the files onto the focused sound. Only the first of
        // several becomes a region: said.
        let mut several = None;
        if self.dropped_samples.contains(&file) {
            several = Some(self.dropped_samples.len()).filter(|&n| n > 1);
            self.dropped_samples.clear();
        }
        let Some(doc) = self.doc.clone() else { return };
        let name = file.file_name().map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
        let (rate, length) = match Sample::load(&file) {
            Ok(sample) if !sample.frames.is_empty() => (sample.rate, sample.frames.len() as u64),
            Ok(_) => return self.status = format!("{name}: no audio in it"),
            Err(e) => return self.status = format!("{name}: {e}"),
        };
        let region = {
            let d = doc.borrow();
            Region { position: tick.max(0), path: stored_path(d.path(), &file), rate, length, start: 0, frames: length }
        };
        let Some(mut all) = doc.borrow().project().groups.get(g).and_then(|x| x.sounds.get(s)).map(|x| x.regions.clone()) else { return };
        all.push(region.clone());
        if let Some(n) = several {
            self.status = format!("Placed the first of {n} files");
        }
        self.commit_regions(g, s, all, "Add Audio Clip", Some(&region));
    }

    pub(crate) fn region_act(&mut self, g: usize, s: usize, i: usize, act: RegionAct) {
        let Some(doc) = self.doc.clone() else { return };
        let all = doc.borrow().project().groups.get(g).and_then(|x| x.sounds.get(s)).map(|x| x.regions.clone());
        let Some(all) = all else { return };
        let Some(r) = all.get(i).cloned() else { return };
        let with = |new: Region| {
            let mut v = all.clone();
            v[i] = new;
            v
        };
        match act {
            RegionAct::Select => {
                // One selection at a time: the region takes the keys from a pattern
                // clip and from the Pattern Editor's notes.
                select(Some((g, s, r)));
                self.clip = None;
                self.selected.clear();
                self.lane_span = None;
                self.key_focus = crate::layout::KeyFocus::Events;
            }
            RegionAct::Move(to, tick) => match {
                let moved = doc.borrow_mut().move_region((g, s, i), to, tick.max(0));
                moved
            } {
                Ok(()) => {
                    let moved = Region { position: tick.max(0), ..r };
                    let there = doc.borrow().project().groups[to.0].sounds[to.1].regions.contains(&moved);
                    select(there.then_some((to.0, to.1, moved)));
                }
                Err(e) => self.status = format!("can't move the audio clip: {e}"),
            },
            RegionAct::TrimStart(tick) => {
                let new = trimmed_start(doc.borrow().project(), &r, tick);
                self.commit_regions(g, s, with(new.clone()), "Trim Audio Clip", Some(&new));
            }
            RegionAct::TrimEnd(tick) => {
                let new = trimmed_end(doc.borrow().project(), &r, tick);
                self.commit_regions(g, s, with(new.clone()), "Trim Audio Clip", Some(&new));
            }
            RegionAct::Split(tick) => {
                let (end, first) = {
                    let d = doc.borrow();
                    let p = d.project();
                    (r.end(p), frames_between(p, r.position, tick.max(r.position), r.rate))
                };
                if tick <= r.position || tick >= end || r.frames < 2 {
                    return;
                }
                let first = first.clamp(1, r.frames as i64 - 1) as u64;
                let left = Region { frames: first, ..r.clone() };
                let right = Region { position: tick, start: r.start + first, frames: r.frames - first, ..r.clone() };
                let mut v = with(left);
                v.push(right.clone());
                self.commit_regions(g, s, v, "Split Audio Clip", Some(&right));
            }
            RegionAct::Duplicate => {
                let copy = Region { position: r.end(doc.borrow().project()), ..r };
                let mut v = all.clone();
                v.push(copy.clone());
                self.commit_regions(g, s, v, "Duplicate Audio Clip", Some(&copy));
            }
            RegionAct::Delete => {
                let mut v = all.clone();
                v.remove(i);
                self.commit_regions(g, s, v, "Delete Audio Clip", None);
            }
        }
    }
}
