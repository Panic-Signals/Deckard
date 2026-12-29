use super::{SamplingState, SliceMark};

mod snapping;

pub(super) fn paint_slicehead(painter: &eframe::egui::Painter, wave: eframe::egui::Rect, x: f32, colour: eframe::egui::Color32) {
    use eframe::egui::{Shape, Stroke, pos2};
    if !(wave.left()..=wave.right()).contains(&x) {
        return;
    }
    let painter = painter.with_clip_rect(wave);
    let top = wave.top();
    painter.vline(x, wave.y_range(), Stroke::new(1.0, colour));
    painter.add(Shape::convex_polygon(vec![pos2(x - 4.0, top), pos2(x + 4.0, top), pos2(x, top + 5.0)], colour, Stroke::NONE));
}

#[derive(Clone)]
pub(super) struct SliceSnapshot {
    slices: Vec<SliceMark>,
    kept: Vec<usize>,
    empty: Vec<SliceMark>,
    disabled: Vec<(SliceMark, bool)>,
}

impl SamplingState {
    pub(crate) fn reveal_slice_start(&mut self, frame: usize) {
        let (left, right) = self.view();
        let frame = frame as f64;
        if (left..=right).contains(&frame) {
            return;
        }
        let span = right - left;
        // Leave a quarter of the viewport before the marker to see its lead-in.
        let start = (frame - span * 0.25).clamp(0.0, (self.len() as f64 - span).max(0.0));
        self.view = Some((start, start + span));
    }

    pub(crate) fn zoom_slice_waveform(&mut self, zoom_in: bool) {
        // One zoom step on the MK3 Sampling page scales the span by 1.06.
        const ZOOM: f64 = 1.06;
        let len = self.len() as f64;
        let (left, right) = self.view();
        let span = right - left;
        let next = (if zoom_in { span / ZOOM } else { span * ZOOM }).clamp(super::MIN_VIEW.min(len), len);
        let anchor = self.focused_slice.map_or(f64::midpoint(left, right), |frame| frame as f64);
        let fraction = if (left..=right).contains(&anchor) { (anchor - left) / span } else { 0.5 };
        let start = (anchor - next * fraction).clamp(0.0, len - next);
        self.view = (next < len).then_some((start, start + next));
    }

    fn slice_snapshot(&self) -> SliceSnapshot {
        SliceSnapshot {
            slices: self.slices.clone(),
            kept: self.kept.clone(),
            empty: self.empty_slices.clone(),
            disabled: self.disabled_slices.clone(),
        }
    }

    pub(super) fn restore_slice_snapshot(&mut self, snapshot: SliceSnapshot) {
        self.slices = snapshot.slices;
        self.kept = snapshot.kept;
        self.empty_slices = snapshot.empty;
        self.disabled_slices = snapshot.disabled;
        self.focused_slice = None;
    }

    pub(super) fn cache_slices(&mut self, key: (usize, usize, usize, String)) {
        if self.slices.is_empty() && self.kept.is_empty() && self.empty_slices.is_empty() && self.disabled_slices.is_empty() {
            self.slices_by_key.remove(&key);
        } else {
            self.slices_by_key.insert(key, self.slice_snapshot());
        }
    }

    pub(crate) fn focused_slice_index(&self) -> Option<usize> {
        let start = self.focused_slice?;
        self.slices.iter().position(|slice| slice.start == start)
    }

    pub(crate) fn slice_at(&self, frame: usize) -> Option<usize> {
        self.slices.iter().enumerate().filter(|(_, slice)| slice.contains(frame)).max_by_key(|(i, slice)| (slice.start, *i)).map(|(i, _)| i)
    }

    /// A start divider joins its slice to the previous one; an end divider joins
    /// it to the next. Both edges of a shared divider identify the same pair.
    pub(super) fn slice_divider_at(&self, x: f32, screen_x: impl Fn(usize) -> f32) -> Option<usize> {
        self.slices
            .iter()
            .enumerate()
            .flat_map(|(i, slice)| [(i, slice.start), (i + 1, slice.end)])
            .map(|(right, frame)| (right, (screen_x(frame) - x).abs()))
            .filter(|&(_, distance)| distance < 6.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(right, _)| right)
    }

    pub(crate) fn merge_slice_pair(&mut self, right: usize) {
        if right == 0 || right >= self.slices.len() {
            return;
        }
        let left = self.slices[right - 1];
        let next = self.slices[right];
        let end = left.end.max(next.end);
        // A region disabled with REMOVE still has to be restored by clicking it.
        if next.start <= left.start || self.empty_slices.iter().any(|gap| left.start < gap.end && gap.start < end) {
            return;
        }
        self.push_slice_undo();
        self.slice_move_undo_armed = false;
        self.slices[right - 1].end = end;
        self.slices.remove(right);
        self.kept.retain(|&start| start != next.start);
        self.focused_slice = Some(left.start);
    }

    pub(crate) fn add_slice_at(&mut self, frame: usize, (start, end): (usize, usize)) {
        let seed = self.slices.is_empty() && self.empty_slices.is_empty() && start < end;
        let Some(position) = self.slice_placement(frame, (start, end)) else { return };
        let index = self.slice_at(frame).filter(|&i| self.slices[i].start < frame);
        self.push_slice_undo();
        self.slice_move_undo_armed = false;
        if seed {
            self.slices.push(SliceMark { start, end });
        }
        let i = index.unwrap_or(0);
        let end = self.slices[i].end;
        self.slices[i].end = position;
        self.slices.insert(i + 1, SliceMark { start: position, end });
        self.focused_slice = Some(position);
    }

    pub(crate) fn reserve_empty_slice(&mut self, removed: SliceMark) {
        self.disabled_slices.push((removed, self.kept.contains(&removed.start)));
        // S/E handles can create overlapping slices. Keep any part still covered by
        // another slice playable, and reserve only the parts that are now empty.
        let mut covered = self.slices.clone();
        covered.sort_by_key(|slice| slice.start);
        let mut start = removed.start;
        for slice in covered {
            let end = slice.start.min(removed.end);
            if start < end {
                self.merge_empty_slice(SliceMark { start, end });
            }
            start = start.max(slice.end);
        }
        if start < removed.end {
            self.merge_empty_slice(SliceMark { start, end: removed.end });
        }
    }

    pub(crate) fn clear_slice_gaps(&mut self) {
        self.empty_slices.clear();
        self.disabled_slices.clear();
    }

    pub(crate) fn restore_disabled_slice_at(&mut self, frame: usize, active: Option<usize>) -> bool {
        let priority = |slice: SliceMark| std::cmp::Reverse(slice.start);
        let Some((index, &(slice, kept))) = self
            .disabled_slices
            .iter()
            .enumerate()
            .filter(|(_, (slice, _))| slice.contains(frame))
            .min_by_key(|(_, (slice, _))| priority(*slice))
        else {
            return false;
        };
        if active.is_some_and(|i| priority(self.slices[i]) <= priority(slice)) {
            return false;
        }
        self.push_slice_undo();
        self.slice_move_undo_armed = false;
        self.disabled_slices.remove(index);
        let index = self.slices.iter().position(|active| active.start > slice.start).unwrap_or(self.slices.len());
        self.slices.insert(index, slice);
        self.focused_slice = Some(slice.start);
        if kept && !self.kept.contains(&slice.start) {
            self.kept.push(slice.start);
        }
        // Subtract just this slice from the merged gaps; its neighbors stay disabled.
        self.empty_slices = self
            .empty_slices
            .iter()
            .flat_map(|gap| {
                let left = SliceMark { start: gap.start, end: gap.end.min(slice.start) };
                let right = SliceMark { start: gap.start.max(slice.end), end: gap.end };
                [left, right].into_iter().filter(|piece| piece.start < piece.end)
            })
            .collect();
        true
    }

    fn merge_empty_slice(&mut self, mut removed: SliceMark) {
        self.empty_slices.retain(|gap| {
            if gap.end < removed.start || gap.start > removed.end {
                return true;
            }
            removed.start = removed.start.min(gap.start);
            removed.end = removed.end.max(gap.end);
            false
        });
        self.empty_slices.push(removed);
        self.empty_slices.sort_by_key(|gap| gap.start);
    }

    pub(crate) fn start_limit(&self, slice: SliceMark) -> usize {
        self.empty_slices.iter().map(|gap| gap.end).filter(|&end| end <= slice.start).max().unwrap_or(0)
    }

    pub(crate) fn end_limit(&self, slice: SliceMark, end: usize) -> usize {
        self.empty_slices.iter().map(|gap| gap.start).filter(|&start| start >= slice.end).min().map_or(end, |start| start.min(end))
    }

    pub(crate) fn applied_slice_end(&self, start: usize, end: usize) -> usize {
        self.empty_slices.iter().find(|gap| gap.start >= start).map_or(end, |gap| end.min(gap.start))
    }

    pub(crate) fn push_slice_undo(&mut self) {
        self.slice_undo.push(self.slice_snapshot());
        if self.slice_undo.len() > 128 {
            let drop = self.slice_undo.len() - 128;
            self.slice_undo.drain(0..drop);
        }
        self.slice_redo.clear();
    }

    pub(crate) fn clear_slice_undo(&mut self) {
        self.slice_undo.clear();
        self.slice_redo.clear();
    }

    pub(crate) fn slice_undo_len(&self) -> usize {
        self.slice_undo.len()
    }

    pub(crate) fn slice_redo_len(&self) -> usize {
        self.slice_redo.len()
    }

    pub fn undo_slices(&mut self) -> bool {
        let Some(prev) = self.slice_undo.pop() else { return false };
        self.slice_redo.push(self.slice_snapshot());
        self.restore_slice_snapshot(prev);
        true
    }

    pub fn redo_slices(&mut self) -> bool {
        let Some(next) = self.slice_redo.pop() else { return false };
        self.slice_undo.push(self.slice_snapshot());
        self.restore_slice_snapshot(next);
        true
    }
}
