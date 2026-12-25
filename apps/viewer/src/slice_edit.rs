//! The slices edited by hand on the Sampling page's SLICE tab: the one selected, and
//! undo. They are the page's own (the project has none until APPLY), so the document's
//! undo doesn't know them: each edit is a step here, which undo takes back before the
//! document's steps when it is the latest thing done.

use crate::App;
use crate::layout::sampling::{SamplingAct as S, SamplingState};
use std::time::{Duration, Instant};

/// A drag of one slice (many moves) is one step: moves this close together.
const MERGE_WINDOW: Duration = Duration::from_millis(1500);

/// The slices and which of them are kept.
type Cut = (Vec<usize>, Vec<usize>);

struct Step {
    before: Cut,
    after: Cut,
    /// The document's undo steps when it was made: more since are undone first.
    doc: usize,
    /// The slice moved, by a move.
    moved: Option<usize>,
    at: Instant,
    /// What the Edit menu calls it.
    label: &'static str,
}

/// The slice edits that can be undone and redone, latest last.
#[derive(Default)]
pub struct SliceHistory {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

impl SliceHistory {
    fn record(&mut self, before: Cut, after: Cut, doc: usize, moved: Option<usize>, label: &'static str) {
        self.redo.clear();
        let now = Instant::now();
        match self.undo.last_mut() {
            Some(last) if moved.is_some() && last.moved == moved && last.after == before && now - last.at < MERGE_WINDOW => {
                last.after = after;
                last.at = now;
            }
            _ => self.undo.push(Step { before, after, doc, moved, at: now, label }),
        }
    }
}

impl SamplingState {
    /// The slice selected (Manual; never the first, which is where the slices start).
    pub fn picked(&self) -> Option<usize> {
        let f = self.picked_slice.filter(|_| self.slice_mode == 3)?;
        self.slices.iter().position(|&s| s == f).filter(|&i| i > 0)
    }

    /// What a click on the waveform at frame `f` does, on the line of slice `near` if on
    /// one. Manual: REMOVE joins that slice (or the one under the click) to the one
    /// before; else a click on a line selects its slice, and elsewhere SLICE cuts. With
    /// ALT, neither tool on or out of Manual it plays the slice under it.
    pub fn click_act(&self, f: usize, near: Option<usize>, alt: bool) -> S {
        let near = near.filter(|&i| i > 0 && self.slice_mode == 3 && !alt).and_then(|i| self.slices.get(i).copied());
        match (self.click_tool(alt), near) {
            (Some(true), at) => S::RemoveSliceAt(at.unwrap_or(f)),
            (_, Some(at)) => S::PickSlice(Some(at)),
            (Some(false), None) => S::SliceAt(f),
            (None, None) => S::PlaySliceAt(f),
        }
    }
}

impl App {
    fn cut(&self) -> Cut {
        (self.sampling.slices.clone(), self.sampling.kept.clone())
    }

    fn doc_steps(&self) -> usize {
        self.doc.as_ref().map_or(0, |d| d.borrow().undo_labels().len())
    }

    /// A slice added, removed, moved or caught by hand, or all of them cleared: done,
    /// and one undo step.
    pub(crate) fn edit_slices(&mut self, a: S) {
        let before = self.cut();
        let mut moved = None;
        let label = match a {
            S::RemoveSliceAt(_) => "Remove Slice",
            S::MoveSlice(..) => "Move Slice",
            S::ClearSlices => "Delete All Slices",
            _ => "Add Slice",
        };
        match a {
            S::SliceAt(f) => {
                if self.sampling.slice_mode == 3 && !self.sampling.slices.contains(&f) {
                    self.sampling.slices.push(f);
                    self.sampling.slices.sort_unstable();
                }
            }
            S::RemoveSliceAt(f) => {
                // The slice containing `f` joins the previous one.
                if let Some(i) = self.sampling.slices.iter().rposition(|&s| s <= f).filter(|&i| i > 0) {
                    let gone = self.sampling.slices.remove(i);
                    self.sampling.kept.retain(|k| *k != gone);
                }
            }
            S::MoveSlice(i, f) => {
                moved = Some(i);
                let s = &mut self.sampling.slices;
                if i > 0 && i < s.len() {
                    let lo = s[i - 1] + 1;
                    let hi = s.get(i + 1).map_or(usize::MAX, |n| n - 1);
                    let was = std::mem::replace(&mut s[i], f.clamp(lo, hi));
                    // (Kept, it stays kept where it goes.)
                    let now = s[i];
                    self.sampling.picked_slice = Some(now);
                    if let Some(k) = self.sampling.kept.iter_mut().find(|k| **k == was) {
                        *k = now;
                    }
                }
            }
            S::ClearSlices => {
                self.sampling.slices.clear();
                self.sampling.kept.clear();
            }
            S::Catch(free) => self.catch_slice(free),
            S::PickSlice(f) => self.sampling.picked_slice = f,
            _ => {}
        }
        self.slices_edited(before, moved, label);
    }

    /// The slices were `before`: an undo step, if they changed.
    fn slices_edited(&mut self, before: Cut, moved: Option<usize>, label: &'static str) {
        let after = self.cut();
        if after != before {
            let doc = self.doc_steps();
            self.sampling.slice_history.record(before, after, doc, moved, label);
        }
    }

    /// A controller's SPLIT: slice `i` cut in half. Splitting or removing a slice by
    /// hand makes the slicing manual.
    pub(crate) fn split_slice(&mut self, i: usize) {
        let before = self.cut();
        let len = self.sampling.len();
        let s = &mut self.sampling.slices;
        let (Some(&a), end) = (s.get(i), s.get(i + 1).copied().unwrap_or(len)) else { return };
        if end > a + 1 {
            s.insert(i + 1, (a + end) / 2);
            self.sampling.slice_mode = 3;
            self.sampling.kept.clear();
        }
        self.slices_edited(before, None, "Split Slice");
    }

    /// A controller's REMOVE: slice `i` joins the one before it.
    pub(crate) fn remove_slice(&mut self, i: usize) {
        let before = self.cut();
        if i > 0 && i < self.sampling.slices.len() {
            self.sampling.slices.remove(i);
            self.sampling.slice_mode = 3;
            self.sampling.kept.clear();
        }
        self.slices_edited(before, None, "Remove Slice");
    }

    /// Undo, asked for by the user (the Edit menu and its key): the last slice edit if
    /// that is the latest thing done, else the project's last step.
    pub(crate) fn undo_asked(&mut self) {
        if !self.undo_slice() {
            self.undo();
        }
    }

    pub(crate) fn redo_asked(&mut self) {
        if !self.redo_slice() {
            self.redo();
        }
    }

    /// The slice edits Undo takes back next, latest first, for the Edit menu (which only
    /// offers Undo when there is something to undo).
    pub(crate) fn slice_undo_labels(&self) -> Vec<&'static str> {
        let (now, doc) = (self.cut(), self.doc_steps());
        let steps = &self.sampling.slice_history.undo;
        if !self.sampling_open || steps.last().is_none_or(|s| s.after != now) {
            return Vec::new();
        }
        steps.iter().rev().take_while(|s| s.doc == doc).map(|s| s.label).collect()
    }

    /// The slice edits Redo makes again next, next first.
    pub(crate) fn slice_redo_labels(&self) -> Vec<&'static str> {
        let (now, doc) = (self.cut(), self.doc_steps());
        let steps = &self.sampling.slice_history.redo;
        if !self.sampling_open || steps.last().is_none_or(|s| s.before != now) {
            return Vec::new();
        }
        steps.iter().rev().take_while(|s| s.doc == doc).map(|s| s.label).collect()
    }

    /// Undo the last slice edit, if that is the latest thing done: the Sampling page is
    /// open, the slices are as the edit left them, and the document has no step since.
    pub(crate) fn undo_slice(&mut self) -> bool {
        let (now, doc, open) = (self.cut(), self.doc_steps(), self.sampling_open);
        let h = &mut self.sampling.slice_history;
        let Some(last) = h.undo.last() else { return false };
        if last.after != now {
            // (The slices were set anew since: Find, another sample.)
            h.undo.clear();
            h.redo.clear();
            return false;
        }
        if !open || last.doc != doc {
            return false;
        }
        let step = h.undo.pop().expect("there is a last step");
        (self.sampling.slices, self.sampling.kept) = step.before.clone();
        self.status = format!("undo: {}", step.label);
        self.sampling.slice_history.redo.push(step);
        true
    }

    /// Redo the slice edit last undone, with the slices and the document as that left them.
    pub(crate) fn redo_slice(&mut self) -> bool {
        let (now, doc, open) = (self.cut(), self.doc_steps(), self.sampling_open);
        let h = &mut self.sampling.slice_history;
        let Some(next) = h.redo.last() else { return false };
        if next.before != now {
            h.redo.clear();
            return false;
        }
        if !open || next.doc != doc {
            return false;
        }
        let mut step = h.redo.pop().expect("there is a next step");
        // (Not merged into: a move after a redo is its own step.)
        step.at = Instant::now() - MERGE_WINDOW;
        (self.sampling.slices, self.sampling.kept) = step.after.clone();
        self.status = format!("redo: {}", step.label);
        self.sampling.slice_history.undo.push(step);
        true
    }
}
