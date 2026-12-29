//! Chopping by playing, on the app: slices caught at the playhead, kept through
//! re-rolls, and one slice spread over a new sound's keys ([`crate::chop`] decides where).

use crate::{App, beat, chop};
use deckard_engine::munge::{Munge, munge};
use deckard_engine::sample::Sample;
use deckard_model::new_sampler::{BeatMap, PlayMode, ZoneMeta};

/// A munge ready to make: the sample, the range (from an eighth line on), its eighths,
/// an eighth's even length, the eighth of its bar the range starts on, the settings, the
/// zone's meta, and the beats the range runs from and to.
pub(crate) struct MungePlan {
    sample: std::sync::Arc<Sample>,
    range: (usize, usize),
    cuts: Vec<usize>,
    eighth: f64,
    phase: usize,
    settings: Munge,
    meta: ZoneMeta,
    beats: (f64, f64),
}

impl MungePlan {
    /// The munged sample, and where its munged part ends.
    pub(crate) fn make(&self) -> Result<(Sample, usize), String> {
        let out = self.of(&self.sample).ok_or("nothing would be left to play")?;
        let end = out.frames.len().saturating_sub(self.sample.frames.len() - self.range.1);
        Ok((out, end))
    }

    fn of(&self, s: &Sample) -> Option<Sample> {
        munge(s, self.range, &self.cuts, self.eighth, self.phase, &self.settings)
    }

    /// Where frame `x` of the sample (inclusive ends too) is in the result ending its
    /// munged part at `end`.
    fn moved(&self, x: i64, end: usize, delta: i64) -> i64 {
        if x >= self.range.1 as i64 { x + delta } else { x.min(end as i64 - 1) }.max(0)
    }

    /// The zone's meta for the result: its length in beats, and (a zone with warp
    /// markers) the markers before the range as they were, the range even between two
    /// of its own, those after moved with their audio.
    fn meta_after(&self, new_len: usize, end: usize) -> ZoneMeta {
        use deckard_model::new_sampler::Warp;
        let beat = self.eighth * 2.0;
        let (a, b) = self.range;
        let delta = new_len as i64 - self.sample.frames.len() as i64;
        let cut = self.beats.1 - (self.beats.0 + (end - a) as f64 / beat);
        let mut meta = self.meta.clone();
        if meta.warps.is_empty() {
            meta.beats = Some(new_len as f64 / beat);
        } else {
            let old = std::mem::take(&mut meta.warps);
            meta.warps = old.iter().filter(|w| (w.frame as usize) < a).copied().collect();
            meta.warps.push(Warp { frame: a as u64, beat: self.beats.0 });
            meta.warps.push(Warp { frame: end as u64, beat: self.beats.0 + (end - a) as f64 / beat });
            meta.warps.extend(
                old.iter()
                    .filter(|w| w.frame as usize > b)
                    .map(|w| Warp { frame: (w.frame as i64 + delta).max(0) as u64, beat: w.beat - cut }),
            );
            meta.beats = meta.beats.map(|x| (x - cut).max(0.0));
        }
        meta
    }
}

impl App {
    /// Reopen bounded slices with their own ends; start-point zones all play to the same end.
    pub(crate) fn restore_applied_slices(&mut self, starts: &[usize], indices: &[usize], end: usize) {
        use crate::layout::sampling::{SliceMark, contiguous_slices};
        let d = self.doc.as_ref().expect("applied slices have a project").borrow();
        let zones = &d.project().groups[self.group].sounds[self.sound].sampler.as_ref().expect("applied slices have zones").zones;
        let bounded: Vec<_> = starts
            .iter()
            .zip(indices)
            .filter_map(|(&start, &i)| {
                let stop = (zones[i].play_range.1 as usize + 1).min(end);
                (start < stop).then_some(SliceMark { start, end: stop })
            })
            .collect();
        let slices = if bounded.iter().all(|slice| slice.end == end) { contiguous_slices(starts, end) } else { bounded };
        let mut gaps = Vec::new();
        let mut covered_end = 0;
        for slice in &slices {
            if covered_end > 0 && slice.start > covered_end {
                gaps.push(SliceMark { start: covered_end, end: slice.start });
            }
            covered_end = covered_end.max(slice.end);
        }
        self.sampling.slices = slices;
        self.sampling.empty_slices = gaps;
    }

    /// The focused zone's own beats: a New Sampler zone with a tempo.
    fn zone_beats(&self, rate: u32) -> Option<BeatMap> {
        let d = self.doc.as_ref()?.borrow();
        let m = d.project().groups.get(self.group)?.sounds.get(self.sound)?.sampler.as_ref()?.zones.get(self.zone)?.meta.clone()?;
        BeatMap::of(&m, rate)
    }

    /// The lines Find looks along in `r` for `count` starts: the sample's bars (or beats,
    /// of a short one) when the zone has a tempo; none otherwise (it goes by the hits).
    pub(crate) fn find_lines(&self, rate: u32, r: (usize, usize), count: usize) -> Vec<usize> {
        self.zone_beats(rate).map_or(Vec::new(), |map| {
            let by = |div| beat::grid_slices(&map, r, div);
            [1, 2, 4].into_iter().map(by).find(|l| l.len() >= 2 * count).unwrap_or_else(|| by(8))
        })
    }

    /// Every place in `r` Find would weigh for `count` starts: what Random picks among.
    pub(crate) fn slice_candidates(&self, s: &Sample, r: (usize, usize), count: usize) -> Vec<usize> {
        deckard_analysis::find_samples(&s.frames, s.rate, r, &self.find_lines(s.rate, r, count), usize::MAX)
    }

    /// What MUNGE would do now: the edit range cut at the sample's eighth notes (the
    /// first at the range's start).
    pub(crate) fn munge_plan(&self) -> Result<MungePlan, String> {
        let settings = self.sampling.munge.ok_or("MUNGE isn't open")?;
        let sample = self.sampling.sample.clone().ok_or("no sample")?;
        let (a, b) = self.edit_range().ok_or("no sample")?;
        let range = (a.min(sample.frames.len()), b.min(sample.frames.len()));
        let no_tempo = "MUNGE needs the sample's tempo (ZONE: BPM)";
        let meta = {
            let d = self.doc.as_ref().ok_or("no project")?.borrow();
            let z = d
                .project()
                .groups
                .get(self.group)
                .and_then(|g| g.sounds.get(self.sound))
                .and_then(|s| s.sampler.as_ref()?.zones.get(self.zone));
            z.and_then(|z| z.meta.clone()).ok_or(no_tempo)?
        };
        let map = BeatMap::of(&meta, sample.rate).ok_or(no_tempo)?;
        let beat = f64::from(sample.rate) * 60.0 / meta.bpm.ok_or(no_tempo)?;
        // From the range's start if that is an eighth line (within a millisecond), else
        // from the next: what comes before it stays as it is.
        let at = map.beat_at(range.0 as f64) * 2.0;
        let near = (at - at.round()).abs() * beat / 2.0 <= f64::from(sample.rate) / 1000.0;
        let first = if near { at.round() } else { at.ceil() };
        let from = if near { range.0 } else { map.frame_at(first / 2.0).round().max(range.0 as f64) as usize };
        if from >= range.1 {
            return Err("the range holds no eighth note".into());
        }
        let range = (from, range.1);
        let mut cuts = vec![from];
        for k in 1..100_000 {
            let f = map.frame_at((first + f64::from(k)) / 2.0).round();
            if f >= range.1 as f64 {
                break;
            }
            if f > *cuts.last().unwrap() as f64 {
                cuts.push(f as usize);
            }
        }
        let beats = (first / 2.0, map.beat_at(range.1 as f64));
        let phase = (first as i64).rem_euclid(8) as usize;
        Ok(MungePlan { sample, range, cuts, eighth: beat / 2.0, phase, settings, meta, beats })
    }

    /// MUNGE's APPLY: the range munged, as a new file (one undo step). The zone goes on
    /// playing what it played (the munged part, or its share of it), its loop likewise.
    pub(crate) fn munge_apply(&mut self) {
        if !self.sampling.munge.is_some_and(|m| m.changes()) {
            self.status = "MUNGE: nothing to change (set SWING, or switch an eighth off)".into();
            return;
        }
        let made = self.munge_plan().and_then(|p| Ok((p.make()?, p)));
        let ((out, end), p) = match made {
            Ok(x) => x,
            Err(e) => {
                self.status = format!("can't munge: {e}");
                return;
            }
        };
        if out.frames == p.sample.frames {
            self.status = "MUNGE: nothing changes in this range".into();
            return;
        }
        let old_len = p.sample.frames.len() as i64;
        let delta = out.frames.len() as i64 - old_len;
        let zone = self.doc.as_ref().and_then(|d| {
            let d = d.borrow();
            d.project().groups.get(self.group)?.sounds.get(self.sound)?.sampler.as_ref()?.zones.get(self.zone).cloned()
        });
        let Some(zone) = zone else { return };
        let (lo, hi) = if zone.play_range.1 > zone.play_range.0 { zone.play_range } else { (0, old_len - 1) };
        let last = out.frames.len() as i64 - 1;
        let fit = |x: i64| p.moved(x, end, delta).min(last);
        let (lo, hi) = (fit(lo).min(last - 1).max(0), fit(hi));
        let (ll, lh) = (fit(zone.loop_range.0), fit(zone.loop_range.1));
        let params = [
            ("play_range/low", lo),
            ("play_range/high", hi.max(lo + 1).min(last)),
            ("loop_range/low", ll),
            ("loop_range/high", lh.max(ll)),
        ];
        let meta = p.meta_after(out.frames.len(), end);
        let lane = |l: &Sample| p.of(l).unwrap_or_else(|| l.clone());
        self.store_edit(out, "Munge", Some((&lane, (0, false))), Some((meta, params)));
        // (Open still if the file couldn't be written.)
        if self.status.starts_with("Munge:") {
            self.sampling.munge = None;
        }
    }

    /// Prehear `part` through the focused sound's mixer gain, clearing range stop tracking.
    pub(crate) fn prehear_sample(&mut self, part: Sample) {
        self.ensure_engine();
        let gain = self.doc.as_ref().map_or(1.0, |d| {
            let d = d.borrow();
            let p = d.project();
            let g = p.groups.get(self.group);
            let s = g.and_then(|g| g.sounds.get(self.sound));
            deckard_model::level_gain(p.master_level) * g.map_or(1.0, |g| g.level) * s.map_or(1.0, |s| s.level)
        });
        if let Some(Ok(out)) = &self.output {
            out.prehear(Some(std::sync::Arc::new(part)), gain as f32);
            self.prehear_from = None;
        }
    }

    /// MUNGE's HEAR: the munged range played, nothing kept.
    pub(crate) fn munge_hear(&mut self) {
        let made = self.munge_plan().and_then(|p| Ok((p.make()?, p.range.0)));
        match made {
            Ok(((out, end), from)) => {
                let part = Sample { rate: out.rate, frames: out.frames[from.min(end)..end].to_vec() };
                self.prehear_sample(part);
                self.status = "MUNGE: playing it (APPLY keeps it)".into();
            }
            Err(e) => self.status = format!("can't munge: {e}"),
        }
    }

    /// STRETCH's APPLY: time-stretch / pitch-shift the edit range, closing the stretch bar.
    pub(crate) fn stretch_apply(&mut self) {
        let (Some(s), Some(r), Some(sx)) = (self.sampling.sample.clone(), self.edit_range(), self.sampling.stretch) else { return };
        self.status = "stretching…".into();
        let (factor, tune) = (sx.factor(), sx.tune);
        let out = deckard_engine::edit::stretch(&s, r, factor, tune);
        self.sampling.stretch = None;
        let lane = move |l: &Sample| deckard_engine::edit::stretch(l, r, factor, tune);
        self.store_edit(out, "Stretch", Some((&lane, (0, true))), None);
    }

    /// STRETCH's HEAR: play the stretched range without writing or applying changes.
    pub(crate) fn stretch_hear(&mut self) {
        let (Some(s), Some(r), Some(sx)) = (self.sampling.sample.clone(), self.edit_range(), self.sampling.stretch) else { return };
        let part = deckard_engine::edit::stretch_range(&s, r, sx.factor(), sx.tune);
        if part.frames.is_empty() {
            self.status = "STRETCH: nothing selected to play".into();
            return;
        }
        self.prehear_sample(part);
        self.status = "STRETCH: playing it (APPLY keeps it)".into();
    }

    /// The focused sound's Slice Motion (a New Sampler's; one undo step).
    pub(crate) fn set_motion(&mut self, motion: deckard_model::new_sampler::Motion) {
        let Some(doc) = self.doc.clone() else { return };
        let (g, s) = (self.group, self.sound);
        let now = doc.borrow().project().groups.get(g).and_then(|x| x.sounds.get(s)).and_then(|x| x.new_sampler);
        let Some(now) = now.filter(|n| n.motion != motion) else { return };
        let settings = deckard_model::new_sampler::NewSampler { motion, ..now };
        match doc.borrow_mut().transaction("Slice Motion", |d| d.set_new_sampler(g, s, Some(&settings))) {
            Ok(()) => self.status = format!("Slice Motion: {}", motion.label()),
            Err(e) => self.status = format!("can't set Slice Motion: {e}"),
        }
    }

    /// CUE, or an empty pad: a slice where the sample is playing (Manual mode only, so
    /// no pad drops one by surprise).
    pub(crate) fn catch_slice(&mut self, free: bool) {
        if self.sampling.slice_mode != 3 {
            return;
        }
        let (Some(s), Some(at)) = (self.sampling.sample.clone(), self.sampling.playhead) else { return };
        let r = self.slice_range().unwrap_or((0, s.frames.len()));
        let map = self.zone_beats(s.rate);
        let Some(f) = chop::catch_at(at, map.as_ref(), free, r) else { return };
        self.sampling.add_slice_at(f, r);
    }

    pub(crate) fn qwerty_slicing_active(&self) -> bool {
        self.sampling_open
            && self.sampling.tab == 2
            && self.sampling.slice_mode == 3
            && self.sampling.sample.is_some()
            && !self.doc.as_ref().is_some_and(|d| crate::layers::can_layer(d.borrow().project(), self.group, self.sound))
    }

    pub(crate) fn qwerty_slice(&mut self, index: usize, can_cut: bool) -> Option<usize> {
        let st = &self.sampling;
        if let Some(slice) = st.slices.get(index).copied() {
            self.sampling.focused_slice = Some(slice.start);
            self.sampling.reveal_slice_start(slice.start);
            self.prehear_slice(slice.start, slice.end);
            return Some(slice.start);
        }
        // DELETE ALL clears the stored markers; the range start is still slice 1.
        let implicit_first = st.slices.is_empty() && st.empty_slices.is_empty();
        if implicit_first && index == 0 {
            let (start, end) = self.slice_range().unwrap_or((0, st.len()));
            self.sampling.focused_slice = (start < end).then_some(start);
            self.sampling.reveal_slice_start(start);
            self.prehear_slice(start, end);
            return (start < end).then_some(start);
        } else if can_cut
            && index == st.slices.len().max(usize::from(implicit_first))
            && st.playhead.is_some_and(|at| implicit_first || st.slice_at(at) == st.slices.len().checked_sub(1))
        {
            // Only append, so each new marker belongs to the key that requested it.
            self.catch_slice(true);
            return self.sampling.slices.get(index).map(|slice| slice.start);
        }
        None
    }

    pub(crate) fn qwerty_nudge(&mut self, right: bool, fine: bool) -> bool {
        use crate::layout::sampling::SliceMark;
        let implicit_range = (self.sampling.slices.is_empty() && self.sampling.empty_slices.is_empty())
            .then(|| self.slice_range().unwrap_or((0, self.sampling.len())));
        let Some(edit) = &mut self.keys.slice else { return false };
        let st = &mut self.sampling;
        if !st.sample.as_ref().is_some_and(|sample| std::ptr::eq(edit.sample.as_ptr(), std::sync::Arc::as_ptr(sample)))
            || st.focused_slice.is_some_and(|start| start != edit.start)
        {
            self.keys.slice = None;
            return false;
        }
        let implicit = implicit_range.filter(|&(start, end)| edit.index == 0 && start == edit.start && start < end);
        let slice = st.slices.get(edit.index).copied().or_else(|| implicit.map(|(start, end)| SliceMark { start, end }));
        let Some(slice) = slice.filter(|slice| slice.start == edit.start) else {
            self.keys.slice = None;
            return false;
        };
        let (a, b) = st.view();
        // One arrow press is one raw MK3 encoder count. Keep sub-frame turns.
        let direction = if right { 1.0 } else { -1.0 };
        let frames = edit.remainder + direction * (b - a).max(100.0) / if fine { 10_000.0 } else { 1_000.0 };
        let step = ((frames.abs() + 1e-9).floor() * frames.signum()) as isize;
        edit.remainder = frames - step as f64;
        if step == 0 {
            return true;
        }
        let previous = edit.index.checked_sub(1).and_then(|i| st.slices.get(i)).copied();
        let shared = previous.filter(|prev| prev.end == slice.start);
        let low = st.start_limit(slice).max(previous.map_or(0, |prev| if prev.end < slice.start { prev.end } else { prev.start + 1 }));
        let high = st.slices.get(edit.index + 1).map_or(slice.end, |next| next.start.min(slice.end)).saturating_sub(1);
        let high = shared.map_or(high, |prev| st.end_limit(prev, high));
        let (low, high) = if right { (low.max(slice.start + 1), high) } else { (low, high.min(slice.start.saturating_sub(1))) };
        if low > high || !right && slice.start == 0 {
            return true;
        }
        let start = st.snap_slice_frame(slice.start.saturating_add_signed(step), low, high);
        if !edit.nudging {
            st.push_slice_undo();
            st.slice_move_undo_armed = false;
            edit.nudging = true;
        }
        if shared.is_some() {
            st.slices[edit.index - 1].end = start;
        }
        let moved = SliceMark { start, ..slice };
        if implicit.is_some() {
            st.slices.push(moved);
        } else {
            st.slices[edit.index] = moved;
        }
        if let Some(kept) = st.kept.iter_mut().find(|kept| **kept == slice.start) {
            *kept = start;
        }
        st.focused_slice = Some(start);
        edit.start = start;
        st.reveal_slice_start(start);
        true
    }

    /// Slice `i` kept through re-rolls, or no longer (Find and Random).
    pub(crate) fn keep_slice(&mut self, i: usize) {
        let st = &mut self.sampling;
        let (true, Some(sl)) = (matches!(st.slice_mode, 4 | 5), st.slices.get(i).copied()) else { return };
        let f = sl.start;
        match st.kept.iter().position(|k| *k == f) {
            Some(k) => {
                st.kept.remove(k);
            }
            None => st.kept.push(f),
        }
    }

    /// Key Shift: slice `i` onto the group's next empty sound, a copy of this one whose
    /// only zone is the slice over every key from its root at C3 (a Sync zone in Keys
    /// there: its length holds whatever the key). One undo step; the focus stays.
    pub(crate) fn key_shift(&mut self, i: usize) {
        let Some(doc) = self.doc.clone() else { return };
        let len = self.sampling.len();
        let r = self.slice_range().unwrap_or((0, len));
        let end = r.1.min(len);
        let Some(sl) = (if self.sampling.slices.is_empty() && self.sampling.empty_slices.is_empty() {
            Some(crate::layout::sampling::SliceMark { start: r.0, end })
        } else {
            self.sampling.slices.get(i).copied()
        }) else {
            return;
        };
        let (a, b) = (sl.start, sl.end.min(end));
        if b < a + 2 {
            return;
        }
        let (g, snd) = (self.group, self.sound);
        // A slice that is a zone already (the sample was sliced): that zone's settings.
        let zi = self.chops().and_then(|c| c.1.iter().position(|&s| s == a).map(|k| c.2[k])).unwrap_or(self.zone);
        let p = doc.borrow().project().clone();
        let Some(group) = p.groups.get(g) else { return };
        let Some(src) = group.sounds.get(snd) else { return };
        let Some(zone) = src.sampler.as_ref().and_then(|x| x.zones.get(zi)) else { return };
        let Some(target) = group.sounds.iter().position(|x| x.slots.is_empty()) else {
            self.status = "Key Shift needs an empty sound in the group".into();
            return;
        };
        // Its tempo comes along, in Keys where it was in Sync. With none (a Sampler's zone,
        // or one not yet analysed) it plays as a sampler does: said here, or the analysis of
        // a New Sampler zone would put a loop in Sync.
        let meta = match zone.meta.clone() {
            Some(m) => ZoneMeta { mode: if m.mode == PlayMode::Sync { PlayMode::Keys } else { m.mode }, ..m },
            None => ZoneMeta { file: zone.sample.path.clone(), mode: PlayMode::Repitch, ..ZoneMeta::default() },
        };
        let settings = src.new_sampler.clone().unwrap_or_default();
        let spec = deckard_doc::ZoneSpec {
            from: deckard_doc::ZoneFrom::Zone(zi),
            file: None,
            set: vec![
                ("play_range/low", a as f64),
                ("play_range/high", (b - 1) as f64),
                ("key_range/low", 0.0),
                ("key_range/high", 127.0),
                ("root_key", 60.0),
                ("velocity_range/low", 0.0),
                ("velocity_range/high", 127.0),
                ("loop_active", 0.0),
            ],
        };
        let name = format!("{} keys", src.name);
        let label = "Key Shift";
        let done = doc.borrow_mut().transaction(label, |d| {
            let clip = d.copy_sound(g, snd)?.without_notes();
            d.paste_sounds(g, target, &[clip])?;
            d.set_zones(g, target, &[spec], label)?;
            d.set_new_sampler(g, target, Some(&settings))?;
            // (In Original it knows of its zone what a Sampler does.)
            if settings.mode != deckard_model::new_sampler::SamplerMode::Original {
                d.set_zone_meta(g, target, 0, &meta, label)?;
            }
            d.rename(deckard_doc::Target::Sound(g, target), &name)
        });
        self.status = match done {
            Ok(()) => format!("Key Shift: slice {} is on pad {} (play it in keyboard mode)", i + 1, target + 1),
            Err(e) => format!("can't key shift the slice: {e}"),
        };
    }

    /// Prehear slice `[a, b)` of the focused sound, silencing it when muted and choking any
    /// other sound in the focused sound's Send choke group.
    pub(crate) fn prehear_slice(&mut self, a: usize, b: usize) {
        let Some(part) = self.sampling_part(a, b) else { return };
        self.stop_prehear();
        self.ensure_engine();
        let (gain, chokes) = self.doc.as_ref().map_or((1.0, Vec::new()), |d| {
            let d = d.borrow();
            let p = d.project();
            let gain = slice_prehear_gain(p, self.group, self.sound);
            let chokes = if gain > 0.0 {
                let (_, mask) = deckard_engine::pads::Pads::of(p).hit(self.group, self.sound);
                deckard_engine::pads::bits(mask).collect()
            } else {
                Vec::new()
            };
            (gain, chokes)
        });
        if let Some(Ok(out)) = &self.output {
            for s in chokes {
                out.live(deckard_engine::Live::ChokeSound { group: self.group, sound: s });
            }
            out.prehear(Some(std::sync::Arc::new(part)), gain);
            self.prehear_from = Some((std::time::Instant::now(), a, b.min(self.sampling.len())));
        }
    }

    /// Stop the standalone preview without touching the song transport.
    pub(crate) fn stop_slice_prehear(&mut self) -> bool {
        if self.prehear_from.take().is_none() {
            return false;
        }
        self.stop_prehear();
        self.sampling.playhead = None;
        true
    }

    /// Stop active slice prehear if triggering `(group, sound)` hits the previewed sound
    /// itself or shares its choke group as a Send sound.
    pub(crate) fn choke_prehear_for_pad(&mut self, group: usize, sound: usize) {
        if self.prehear_from.is_none() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let cut = should_choke_prehear(doc.borrow().project(), (self.group, self.sound), (group, sound));
        if cut {
            self.prehear_from = None;
            self.stop_prehear();
        }
    }
}

/// Mix gain for slice prehear (`0.0` when either the group or sound is muted/soloed out).
pub(crate) fn slice_prehear_gain(p: &deckard_model::Project, g: usize, s: usize) -> f32 {
    let grp = p.groups.get(g);
    let snd = grp.and_then(|grp| grp.sounds.get(s));
    if grp.is_some_and(|g| g.muted) || snd.is_some_and(|s| s.muted) {
        return 0.0;
    }
    (deckard_model::level_gain(p.master_level) * grp.map_or(1.0, |g| g.level) * snd.map_or(1.0, |s| s.level)) as f32
}

/// Whether triggering `hit` `(group, sound)` chokes an active slice prehear on `active`.
pub(crate) fn should_choke_prehear(p: &deckard_model::Project, active: (usize, usize), hit: (usize, usize)) -> bool {
    if active.0 != hit.0 {
        return false;
    }
    if active.1 == hit.1 {
        return true;
    }
    let (_, chokes) = deckard_engine::pads::Pads::of(p).hit(hit.0, hit.1);
    active.1 < 32 && (chokes & (1u32 << active.1)) != 0
}

impl App {
    pub(crate) fn slice_marker_act(&mut self, act: &crate::layout::sampling::SamplingAct) -> bool {
        use crate::layout::sampling::SamplingAct as S;
        match act {
            S::SliceAt(f) => {
                let range = self.slice_range().unwrap_or((0, self.sampling.len()));
                self.sampling.add_slice_at(*f, range);
                true
            }
            S::RemoveSliceAt(f) => {
                let active = self.sampling.slice_at(*f);
                if !self.sampling.restore_disabled_slice_at(*f, active)
                    && let Some(i) = active
                {
                    self.remove_slice_region(i);
                }
                true
            }
            S::RemoveSliceDivider(right) => {
                self.sampling.merge_slice_pair(*right);
                true
            }
            S::PlaySliceAt(f) => {
                let f = *f;
                if let Some(i) = self.sampling.slice_at(f) {
                    let sl = self.sampling.slices[i];
                    self.prehear_slice(sl.start, sl.end);
                }
                true
            }
            S::MoveSliceStart(i, f) => {
                let (i, f) = (*i, *f);
                if !self.sampling.slice_move_undo_armed {
                    self.sampling.push_slice_undo();
                    self.sampling.slice_move_undo_armed = true;
                }
                let len = self.sampling.len();
                let earliest = self.sampling.slices.get(i).map_or(0, |slice| self.sampling.start_limit(*slice));
                let Some(slice) = self.sampling.slices.get(i) else { return true };
                let latest = slice.end.saturating_sub(1).min(len.saturating_sub(1));
                let f = self.sampling.snap_slice_frame(f, earliest.min(latest), latest);
                let s = &mut self.sampling.slices;
                if let Some(sl) = s.get_mut(i) {
                    let was = sl.start;
                    let max_start = sl.end.saturating_sub(1);
                    sl.start = f.max(earliest).min(max_start).min(len.saturating_sub(1));
                    self.sampling.focused_slice = Some(sl.start);
                    if let Some(k) = self.sampling.kept.iter_mut().find(|k| **k == was) {
                        *k = sl.start;
                    }
                }
                true
            }
            S::MoveSliceEnd(i, f) => {
                let (i, f) = (*i, *f);
                if !self.sampling.slice_move_undo_armed {
                    self.sampling.push_slice_undo();
                    self.sampling.slice_move_undo_armed = true;
                }
                let end = self.edit_range().map_or(self.sampling.len(), |r| r.1).max(1);
                let end = self.sampling.slices.get(i).map_or(end, |slice| self.sampling.end_limit(*slice, end));
                let Some(slice) = self.sampling.slices.get(i) else { return true };
                let f = self.sampling.snap_slice_frame(f, (slice.start + 1).min(end), end);
                let s = &mut self.sampling.slices;
                if let Some(sl) = s.get_mut(i) {
                    let min_end = (sl.start + 1).min(end);
                    sl.end = f.clamp(min_end, end);
                    self.sampling.focused_slice = Some(sl.start);
                }
                true
            }
            S::MoveSliceBoundary(i, f) => {
                let (i, f) = (*i, *f);
                if !self.sampling.slice_move_undo_armed {
                    self.sampling.push_slice_undo();
                    self.sampling.slice_move_undo_armed = true;
                }
                let end = self.edit_range().map_or(self.sampling.len(), |r| r.1).max(1);
                if i > 0
                    && self.sampling.slices.get(i).is_some_and(|slice| self.sampling.slices[i - 1].end != slice.start)
                    && !self.sampling.empty_slices.is_empty()
                {
                    let previous_end = self.sampling.slices[i - 1].end;
                    let start = self.sampling.slices[i].start;
                    let edge =
                        if start.abs_diff(f) <= previous_end.abs_diff(f) { S::MoveSliceStart(i, f) } else { S::MoveSliceEnd(i - 1, f) };
                    return self.slice_marker_act(&edge);
                }
                let s = &self.sampling.slices;
                if i > 0 && i < s.len() {
                    let lo = (s[i - 1].start + 1).max(self.sampling.start_limit(s[i]));
                    let hi = self.sampling.end_limit(s[i - 1], end.saturating_sub(1)).min(s[i].end.saturating_sub(1));
                    if lo > hi {
                        return true;
                    }
                    let f = self.sampling.snap_slice_frame(f, lo, hi);
                    let s = &mut self.sampling.slices;
                    let prev_was_shared = s[i - 1].end == s[i].start;
                    if prev_was_shared {
                        let was = s[i].start;
                        s[i - 1].end = f;
                        s[i].start = f;
                        if let Some(k) = self.sampling.kept.iter_mut().find(|k| **k == was) {
                            *k = f;
                        }
                    } else {
                        let ds = (s[i].start as i64 - f as i64).abs();
                        let de = (s[i - 1].end as i64 - f as i64).abs();
                        if ds <= de {
                            let was = s[i].start;
                            s[i].start = f;
                            if let Some(k) = self.sampling.kept.iter_mut().find(|k| **k == was) {
                                *k = f;
                            }
                        } else {
                            s[i - 1].end = f;
                        }
                    }
                    self.sampling.focused_slice = Some(s[i].start);
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn remove_slice_region(&mut self, i: usize) {
        let Some(gone) = self.sampling.slices.get(i).copied() else { return };
        let st = &mut self.sampling;
        st.push_slice_undo();
        st.slice_move_undo_armed = false;
        st.slices.remove(i);
        st.reserve_empty_slice(gone);
        st.kept.retain(|k| *k != gone.start);
        if st.focused_slice == Some(gone.start) {
            st.focused_slice = None;
        }
    }

    pub(crate) fn remove_focused_slice_key(&mut self, ctx: &eframe::egui::Context) -> bool {
        use eframe::egui;
        if !self.sampling_open || self.sampling.tab != 2 || self.sampling.slice_mode != 3 || self.renaming.is_some() {
            return false;
        }
        let Some(i) = self.sampling.focused_slice_index() else { return false };
        let panel = ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("sampling-panel-rect")));
        let wave = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("slice-wave-focus")));
        let focused = ctx.memory(|m| m.focused());
        let in_panel = ctx.input(|input| input.pointer.hover_pos()).is_some_and(|pos| panel.is_some_and(|rect| rect.contains(pos)));
        let owns_key = focused.map_or(in_panel, |id| Some(id) == wave);
        if owns_key && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)) {
            self.remove_slice_region(i);
            return true;
        }
        false
    }
}

impl App {
    pub(crate) fn undo_slice_edit(&mut self) -> bool {
        if self.sampling.undo_slices() {
            self.status = "undo slice".into();
            return true;
        }
        false
    }
    pub(crate) fn redo_slice_edit(&mut self) -> bool {
        if self.sampling.redo_slices() {
            self.status = "redo slice".into();
            return true;
        }
        false
    }

    pub(crate) fn has_slice_undo(&self) -> bool {
        self.sampling.slice_undo_len() > 0
    }
    pub(crate) fn has_slice_redo(&self) -> bool {
        self.sampling.slice_redo_len() > 0
    }
}

impl App {
    pub(crate) fn slice_sampling_edit_act(&mut self, act: &crate::layout::sampling::SamplingAct) -> bool {
        use crate::layout::sampling::SamplingAct as S;
        match *act {
            S::SliceMode(m) => {
                let fresh_manual = m == 3 && self.sampling.slice_mode != 3;
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                if fresh_manual {
                    self.sampling.slices.clear();
                    self.sampling.kept.clear();
                    self.sampling.clear_slice_gaps();
                    self.sampling.focused_slice = None;
                    self.sampling.slice_tool = true;
                    self.sampling.remove_tool = false;
                }
                self.sampling.slice_mode = m;
                self.compute_slices();
                true
            }
            S::SplitCount(i) => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.sampling.split = i;
                self.compute_slices();
                true
            }
            S::GridDiv(i) => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.sampling.grid = i;
                self.compute_slices();
                true
            }
            S::FindCount(i) => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.sampling.find = i.min(crate::layout::sampling::FIND_COUNTS.len() - 1);
                self.compute_slices();
                true
            }
            S::RandomCount(i) => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.sampling.random = i.min(crate::layout::sampling::FIND_COUNTS.len() - 1);
                self.compute_slices();
                true
            }
            S::Reroll => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.sampling.seed = self.sampling.seed.wrapping_add(1);
                self.compute_slices();
                true
            }
            S::KeepSlice(i) => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.keep_slice(i);
                true
            }
            S::Catch(free) => {
                self.catch_slice(free);
                true
            }
            S::ClearSlices => {
                self.sampling.push_slice_undo();
                self.sampling.slice_move_undo_armed = false;
                self.sampling.slices.clear();
                self.sampling.kept.clear();
                self.sampling.clear_slice_gaps();
                self.sampling.focused_slice = None;
                true
            }
            S::Sensitivity(v) => {
                self.sampling.sensitivity = v;
                self.compute_slices();
                true
            }
            S::ZeroX(on) => {
                self.sampling.set_slice_zero_x(on);
                true
            }
            S::RemoveTool(on) => {
                self.sampling.remove_tool = on;
                if on {
                    self.sampling.slice_tool = false;
                }
                true
            }
            S::SliceTool(on) => {
                self.sampling.slice_tool = on;
                if on {
                    self.sampling.remove_tool = false;
                }
                true
            }
            S::FocusSlice(start) => {
                self.sampling.focused_slice = Some(start);
                true
            }
            S::PatternMode(m) => {
                self.sampling.pattern_mode = m;
                true
            }
            S::ApplyTo(k) => {
                self.sampling.apply_to = k.min(1);
                true
            }
            S::NoteOrder(on) => {
                self.sampling.shuffle = on;
                true
            }
            S::SliceToEnd(on) => {
                self.sampling.slice_to_end = Some(on);
                true
            }
            S::FocusZone(i) => {
                self.zone = i;
                true
            }
            S::ZoneMap(on) => {
                self.sampling.zone_map = on;
                true
            }
            S::ZoneList(on) => {
                self.sampling.zone_list = on;
                true
            }
            _ => false,
        }
    }
}
