//! Audio regions at play (docs/superpowers/specs/2026-12-06-arranger-tracks-design.md,
//! "Playing them"): while the song plays, each sound with regions has the one under the
//! song's position added to its input, ahead of its effects, as the interface's input is.
//!
//! A region is tied to the song at its start only. Once sounding, its read head moves on
//! at the file's own speed whatever the tempo does; it's placed afresh from the song's
//! position only when that jumps ([`replace`]). Where the head is placed, where a region
//! starts and where it ends or is cut, it fades (5 ms).

use super::{Engine, Mode, SampleCache, SoundBufs};
use crate::sample::Sample;
use deckard_model::region::{Region, resolved_path};
use deckard_model::{PPQ, Project, SampleRef, Sound};
use std::path::Path;
use std::sync::Arc;

/// How long its fades take (seconds).
const FADE_SECONDS: f64 = 0.005;

/// A region as it plays: its span on the song (ticks, from its start to its end or where
/// the next one starts, which cuts it), the file frames it plays (`start..stop`), and its
/// file (none: it didn't load, and is silent).
struct Placed {
    position: i64,
    end: i64,
    start: u64,
    stop: u64,
    sample: Option<Arc<Sample>>,
}

/// The same region, whatever its end on the song: a tempo change moves that, and the
/// head reading it plays on.
impl PartialEq for Placed {
    fn eq(&self, o: &Placed) -> bool {
        (self.position, self.start, self.stop) == (o.position, o.start, o.stop)
            && match (&self.sample, &o.sample) {
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                (a, b) => a.is_none() && b.is_none(),
            }
    }
}

/// A read head: the region it reads, where in its file (frames), its fade's gain, and
/// whether it's fading out.
#[derive(Clone, Copy)]
struct Head {
    region: usize,
    at: f64,
    gain: f32,
    out: bool,
}

/// One sound's regions at play: whether the sound is muted (they're silent, as its notes
/// are), the one sounding, one fading out (cut, or the song moved), the next to start,
/// and whether the head is where the song is (else it's placed at the next block).
pub(crate) struct RegionRt {
    pub g: usize,
    pub s: usize,
    muted: bool,
    regions: Vec<Placed>,
    head: Option<Head>,
    tail: Option<Head>,
    next: usize,
    placed: bool,
}

/// The sources for `project` (at `path`): one a sound with regions, their files decoded
/// (through `cache`). Built whatever plays: they're heard only while the song does.
pub(crate) fn regions_of(project: &Project, path: Option<&Path>, cache: &mut SampleCache) -> Vec<RegionRt> {
    let mut out = Vec::new();
    for (g, grp) in project.groups.iter().enumerate() {
        for (s, snd) in grp.sounds.iter().enumerate().filter(|(_, snd)| !snd.regions.is_empty()) {
            let mut sorted: Vec<_> = snd.regions.iter().collect();
            sorted.sort_by_key(|r| r.position);
            let regions = sorted
                .iter()
                .enumerate()
                .map(|(i, r)| {
                    let file =
                        SampleRef { kind: 0, path: resolved_path(path, &r.path).to_string_lossy().into_owned(), ..Default::default() };
                    let sample = cache.sample(&file, path);
                    let len = sample.as_ref().map_or(0, |x| x.frames.len() as u64);
                    // Cut where a later one starts.
                    let cut = sorted[i + 1..].iter().map(|n| n.position).find(|&p| p > r.position);
                    Placed {
                        position: r.position,
                        end: cut.map_or(r.end(project), |c| c.min(r.end(project))),
                        start: r.start,
                        stop: r.start.saturating_add(r.frames).min(len),
                        sample,
                    }
                })
                .collect();
            let muted = super::muting(project, g, s).muted;
            out.push(RegionRt { g, s, muted, regions, head: None, tail: None, next: 0, placed: false });
        }
    }
    out
}

/// The files `snd`'s regions play, for preloading (as stored: a relative one is looked
/// for beside the project).
pub(crate) fn sample_refs(snd: &Sound) -> impl Iterator<Item = SampleRef> + '_ {
    snd.regions.iter().map(|r| SampleRef { kind: 0, path: r.path.clone(), ..Default::default() })
}

/// Where the song's last region ends (ticks; 0 without any).
pub(crate) fn song_end(p: &Project) -> i64 {
    p.groups.iter().flat_map(|g| &g.sounds).flat_map(|s| &s.regions).map(|r| r.end(p)).max().unwrap_or(0)
}

/// Whether `a` and `b` have the same regions, ending in the same places.
pub(crate) fn same_ends(a: &Project, b: &Project) -> bool {
    each_sounds(a).eq(each_sounds(b)) && (a.tempo == b.tempo || each_sounds(a).all(Vec::is_empty))
}

fn each_sounds(p: &Project) -> impl Iterator<Item = &Vec<Region>> {
    p.groups.iter().flat_map(|g| &g.sounds).map(|s| &s.regions)
}

/// Add `frames` of each sound's region audio into its input buffer (`inp` from frame
/// `at`, `inp_on` set) for the block starting at song tick `tick` (none: the song isn't
/// playing, and only what's fading out is heard) with `spt` samples a tick, at `sr`. A
/// head is placed through the song's tempo map `tempos` (see [`seconds_between`]); none
/// (a clock sets the tempo), at the tempo now. No allocating.
pub(crate) fn feed(
    rts: &mut [RegionRt],
    bufs: &mut [Vec<Option<Box<SoundBufs>>>],
    tick: Option<f64>,
    (spt, tempos): (f64, Option<TempoMap>),
    (at, frames): (usize, usize),
    sr: f64,
) {
    let fade = (1.0 / (FADE_SECONDS * sr)) as f32;
    for rt in rts {
        let tick = if rt.muted {
            rt.release();
            None
        } else {
            tick
        };
        if let Some(t) = tick
            && !rt.placed
        {
            rt.place(t, spt, sr, tempos);
        }
        // (A region starting in this block.)
        let starts = tick.zip(rt.regions.get(rt.next)).is_some_and(|(t, r)| (r.position as f64 - t) * spt < frames as f64);
        if rt.head.is_none() && rt.tail.is_none() && !starts {
            continue;
        }
        let Some(b) = bufs.get_mut(rt.g).and_then(|r| r.get_mut(rt.s)).and_then(Option::as_mut) else { continue };
        // (Within the room it was made with: no allocating.)
        let inp = at * 2..(at + frames) * 2;
        if b.inp.len() < inp.end {
            b.inp.resize(inp.end, 0.0);
        }
        // Not taking input already this span: what's there is from before, here and in
        // the span's later blocks (an earlier, longer span's).
        if !b.inp_on {
            b.inp[inp.start..].fill(0.0);
        }
        let mut heard = false;
        let mut f = 0;
        loop {
            // Up to where the next region starts (it cuts this one), or the block's end.
            let until = match (tick, rt.regions.get(rt.next)) {
                (Some(t), Some(r)) => ((r.position as f64 - t) * spt).ceil().clamp(f as f64, frames as f64) as usize,
                _ => frames,
            };
            for h in [&mut rt.head, &mut rt.tail] {
                if let Some(x) = h {
                    heard = true;
                    if !play(x, &rt.regions[x.region], &mut b.inp[(at + f) * 2..(at + until) * 2], sr, fade) {
                        *h = None;
                    }
                }
            }
            if until >= frames {
                break;
            }
            rt.start();
            f = until;
        }
        if heard {
            b.inp_on = true;
        }
    }
}

/// The song's position jumped: each head is placed afresh at the next block (the one
/// sounding fades out).
pub(crate) fn replace(rts: &mut [RegionRt]) {
    for rt in rts {
        rt.release();
    }
}

/// A new engine's sources `fresh` take over from `now`'s (swapped: the old ones go back
/// in `fresh`). A sound whose regions are the same plays on where it was; others are
/// placed afresh. No allocating.
pub(crate) fn adopt(now: &mut Vec<RegionRt>, fresh: &mut Vec<RegionRt>) {
    std::mem::swap(now, fresh);
    for rt in now.iter_mut() {
        if let Some(old) = fresh.iter().find(|o| (o.g, o.s) == (rt.g, rt.s) && o.regions == rt.regions) {
            (rt.head, rt.tail, rt.next, rt.placed) = (old.head, old.tail, old.next, old.placed);
        }
    }
}

impl RegionRt {
    /// The one sounding fades out; the head is placed afresh when the song next plays.
    fn release(&mut self) {
        if let Some(h) = self.head.take() {
            self.tail = Some(Head { out: true, ..h });
        }
        self.placed = false;
    }

    /// The head where the song is at `tick`: in the latest-starting region covering it.
    fn place(&mut self, tick: f64, spt: f64, sr: f64, tempos: Option<TempoMap>) {
        let k = self.regions.partition_point(|r| r.position as f64 <= tick);
        (self.next, self.placed) = (k, true);
        let Some(i) = k.checked_sub(1).filter(|&i| tick < self.regions[i].end as f64) else { return };
        let r = &self.regions[i];
        let Some(smp) = &r.sample else { return };
        let seconds = match tempos {
            Some((map, song)) => seconds_between(map, song, r.position as f64, tick),
            None => (tick - r.position as f64) * spt / sr,
        };
        let at = r.start as f64 + seconds * smp.rate as f64;
        self.head = Some(Head { region: i, at, gain: 0.0, out: false });
    }

    /// The next region starts (the last of those starting on the same tick): the one
    /// sounding fades out.
    fn start(&mut self) {
        let p = self.regions[self.next].position;
        let i = self.regions.partition_point(|r| r.position <= p) - 1;
        self.release();
        (self.next, self.placed) = (i + 1, true);
        let r = &self.regions[i];
        self.head = r.sample.as_ref().map(|_| Head { region: i, at: r.start as f64, gain: 0.0, out: false });
    }
}

/// A song's tempo map: from each tick on, in order, the scene's own tempo or (none) the
/// song's, and the song's (as [`super::Timeline::tempos`] has them).
pub(crate) type TempoMap<'a> = (&'a [(i64, Option<f64>)], f64);

/// Seconds from tick `a` to tick `b` (not before it) through the tempo map `map` at
/// `song` BPM, as `deckard_model::region::seconds_between` has them on the project.
fn seconds_between(map: &[(i64, Option<f64>)], song: f64, a: f64, b: f64) -> f64 {
    let per_tick = |bpm: f64| 60.0 / (bpm * PPQ as f64);
    let k = map.partition_point(|t| t.0 as f64 <= a);
    let mut bpm = k.checked_sub(1).and_then(|i| map[i].1).unwrap_or(song);
    let (mut from, mut seconds) = (a, 0.0);
    for &(tick, tempo) in map[k..].iter().take_while(|t| (t.0 as f64) < b) {
        seconds += (tick as f64 - from) * per_tick(bpm);
        (from, bpm) = (tick as f64, tempo.unwrap_or(song));
    }
    seconds + (b - from) * per_tick(bpm)
}

/// `h` reading `r` into `out` (interleaved, added to) at the device's rate `sr`, its
/// gain moving `fade` a frame: false once it's done (its audio ran out, or it faded out).
fn play(h: &mut Head, r: &Placed, out: &mut [f32], sr: f64, fade: f32) -> bool {
    let Some(smp) = r.sample.as_deref() else { return false };
    let step = smp.rate as f64 / sr;
    let (stop, last) = (r.stop as f64, (r.stop as usize).saturating_sub(1));
    // Its end fades out over the last 5 ms of its audio.
    let ending = step / fade as f64;
    for o in out.chunks_exact_mut(2) {
        if h.at >= stop {
            return false;
        }
        let i = h.at as usize;
        let frac = (h.at - i as f64) as f32;
        let (a, b) = (smp.frames[i], smp.frames[(i + 1).min(last)]);
        let g = h.gain * ((stop - h.at) / ending).min(1.0) as f32;
        o[0] += (a[0] + (b[0] - a[0]) * frac) * g;
        o[1] += (a[1] + (b[1] - a[1]) * frac) * g;
        h.at += step;
        if h.out {
            h.gain -= fade;
            if h.gain <= 0.0 {
                return false;
            }
        } else {
            h.gain = (h.gain + fade).min(1.0);
        }
    }
    true
}

impl Engine {
    /// Each sound's region audio for the `frames` from `at` in the span (where the song
    /// is now), into its input (after [`Engine::take_input`]): only while the song plays
    /// (Arrangement); otherwise what's sounding fades out, and is placed afresh when it
    /// plays again.
    pub(crate) fn feed_regions(&mut self, at: usize, frames: usize) {
        if self.regions.is_empty() {
            return;
        }
        let playing = self.sequencing && self.mode == Mode::Arrangement;
        if !playing {
            replace(&mut self.regions);
        }
        let (tick, spt) = (playing.then(|| self.position()), self.samples_per_tick());
        // (A clock sets the tempo: the scenes' own don't count.)
        let tempos = (!self.followed).then_some((&self.timeline.tempos[..], self.song_tempo));
        feed(&mut self.regions, &mut self.bufs, tick, (spt, tempos), (at, frames), self.sr);
    }
}
