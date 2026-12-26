use super::{SamplingState, SliceMark};
use deckard_engine::sample::Sample;

impl SamplingState {
    pub(in crate::layout::sampling) fn slice_placement(&self, frame: usize, (start, end): (usize, usize)) -> Option<usize> {
        if self.empty_slices.iter().any(|gap| gap.contains(frame)) {
            return None;
        }
        let slice = match self.slice_at(frame) {
            Some(i) => self.slices[i],
            None if self.slices.is_empty() && self.empty_slices.is_empty() => SliceMark { start, end },
            None => return None,
        };
        if frame <= slice.start || frame >= slice.end {
            return None;
        }
        let (mut low, mut high) = (slice.start + 1, slice.end - 1);
        for gap in &self.empty_slices {
            if gap.end <= frame {
                low = low.max(gap.end);
            } else if gap.start > frame {
                high = high.min(gap.start - 1);
            }
        }
        for other in &self.slices {
            if other.start < frame {
                low = low.max(other.start + 1);
            } else if other.start > frame {
                high = high.min(other.start - 1);
            } else {
                return None;
            }
        }
        Some(self.snap_slice_frame(frame, low, high))
    }

    pub(crate) fn snap_slice_frame(&self, frame: usize, low: usize, high: usize) -> usize {
        let frame = frame.clamp(low, high);
        self.sample.as_deref().filter(|_| self.zero_x).map_or(frame, |sample| nearest_crossing(sample, frame, low, high))
    }

    /// Preserve the generated range, the number of slices, and explicitly kept starts.
    pub(crate) fn snap_generated_starts(&self, starts: &mut [usize], end: usize) {
        if !self.zero_x {
            return;
        }
        for i in 1..starts.len() {
            let start = starts[i];
            let low = starts[i - 1] + 1;
            let high = starts.get(i + 1).copied().unwrap_or(end).saturating_sub(1);
            if (low..=high).contains(&start) && !self.kept.contains(&start) {
                starts[i] = self.snap_slice_frame(start, low, high);
            }
        }
    }

    pub(crate) fn set_slice_zero_x(&mut self, on: bool) {
        if self.zero_x == on {
            return;
        }
        self.zero_x = on;
        if !on || self.slices.is_empty() {
            return;
        }
        let reserved: Vec<_> = self.empty_slices.iter().chain(self.disabled_slices.iter().map(|(slice, _)| slice)).collect();
        let mut edges: Vec<_> = self.slices.iter().chain(reserved.iter().copied()).flat_map(|s| [s.start, s.end]).collect();
        edges.sort_unstable();
        edges.dedup();
        let mut snapped = edges.clone();
        for i in 1..edges.len().saturating_sub(1) {
            let edge = edges[i];
            if !reserved.iter().any(|s| s.start <= edge && edge <= s.end) {
                snapped[i] = self.snap_slice_frame(edge, snapped[i - 1] + 1, edges[i + 1] - 1);
            }
        }
        if edges == snapped {
            return;
        }
        let remap = |frame| edges.binary_search(&frame).map_or(frame, |i| snapped[i]);
        self.push_slice_undo();
        self.slice_move_undo_armed = false;
        for slice in &mut self.slices {
            slice.start = remap(slice.start);
            slice.end = remap(slice.end);
        }
        for start in &mut self.kept {
            *start = remap(*start);
        }
        self.focused_slice = self.focused_slice.map(remap);
    }
}

/// Search within 5 ms in either direction. Treat the stereo midpoint as the
/// waveform, breaking ties by the total amplitude of the two channels.
fn nearest_crossing(sample: &Sample, frame: usize, low: usize, high: usize) -> usize {
    let radius = (sample.rate as usize / 200).max(1);
    let first = low.max(frame.saturating_sub(radius)).max(1);
    let last = high.min(frame.saturating_add(radius)).min(sample.frames.len().saturating_sub(1));
    (first..=last)
        .filter_map(|i| {
            let ([l0, r0], [l1, r1]) = (sample.frames[i - 1], sample.frames[i]);
            let (a, b) = (l0 + r0, l1 + r1);
            let level = l1.abs() + r1.abs();
            let crossing = level == 0.0 || a < 0.0 && b >= 0.0 || a > 0.0 && b <= 0.0;
            crossing.then_some((i, level))
        })
        .min_by(|&(a, a_level), &(b, b_level)| a.abs_diff(frame).cmp(&b.abs_diff(frame)).then_with(|| a_level.total_cmp(&b_level)))
        .map_or(frame, |(i, _)| i)
}
