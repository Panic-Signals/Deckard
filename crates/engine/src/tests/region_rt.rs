//! Audio regions at play ([`crate::region_rt`]).

use super::*;
use deckard_model::region::Region;
use std::path::{Path, PathBuf};

const SR: u32 = 48_000;
/// A 4/4 bar at 120 BPM, in frames.
const BAR: usize = 96_000;
/// The fade, in frames (5 ms), and some slack.
const FADE: usize = 240 + 16;

/// A WAV `name` in `dir` at `rate` of `frames` frames, frame k being `f(k)` on both sides.
fn wav(dir: &Path, name: &str, rate: u32, frames: usize, f: impl Fn(usize) -> f32) {
    let spec = hound::WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(dir.join(name), spec).unwrap();
    for k in 0..frames {
        w.write_sample(f(k)).unwrap();
        w.write_sample(f(k)).unwrap();
    }
    w.finalize().unwrap();
}

/// A region at `position` playing all of a file of `frames` frames at `rate`.
fn region(position: i64, path: &str, rate: u32, frames: u64) -> Region {
    Region { position, path: path.into(), rate, length: frames, start: 0, frames }
}

/// A 120 BPM song of `bars` bars (an empty scene) whose one sound has no instrument and
/// plays `regions` (its level, its group's and the master's at unity).
fn song(bars: i64, regions: Vec<Region>) -> Project {
    Project {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        groups: vec![Group {
            level: 0.75,
            sounds: vec![Sound { level: 0.75, regions, ..Default::default() }],
            patterns: vec![Pattern { length: 4 * PPQ, ..Default::default() }],
            ..Default::default()
        }],
        scenes: vec![Scene { patterns: vec![(0, 0)], ..Default::default() }],
        sections: vec![Section { scene: Some(0), length: bars * 4 * PPQ, auto: false }],
        ..Default::default()
    }
}

/// The project's file, in `dir` (its regions' files are beside it).
fn song_path(dir: &Path) -> PathBuf {
    dir.join("Song.mxprj")
}

fn engine_in(p: &Project, dir: &Path, mode: Mode) -> Engine {
    let mut cache = SampleCache::default();
    Engine::new(p, Some(&song_path(dir)), SR, mode, &mut cache).0
}

/// The left side of `frames` frames, in blocks of `block`, `before` called before each.
fn render_by(e: &mut Engine, frames: usize, block: usize, mut before: impl FnMut(&mut Engine)) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames);
    let mut buf = vec![0f32; block * 2];
    while out.len() < frames {
        before(e);
        e.process(&mut buf);
        out.extend(buf.chunks(2).map(|f| f[0]));
    }
    out.truncate(frames);
    out
}

fn render(e: &mut Engine, frames: usize) -> Vec<f32> {
    render_by(e, frames, 512, |_| {})
}

fn loudest(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

/// Every value of `x` is within `tol` of `want`.
fn near(x: &[f32], want: f32, tol: f32) -> bool {
    x.iter().all(|v| (v - want).abs() <= tol)
}

/// A 0.5 constant of `seconds` at 48 kHz, as `name` in `dir`.
fn constant(dir: &Path, name: &str, value: f32, seconds: f64) -> u64 {
    let frames = (48_000.0 * seconds) as usize;
    wav(dir, name, 48_000, frames, |_| value);
    frames as u64
}

#[test]
fn a_region_is_heard_at_its_position_and_nowhere_else() {
    let tmp = tempfile::tempdir().unwrap();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    let p = song(4, vec![region(4 * PPQ, "a.wav", 48_000, n)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    let out = render(&mut e, 4 * BAR);
    assert_eq!(loudest(&out[..BAR]), 0.0, "bar 1 is silent");
    assert!(near(&out[BAR + FADE..BAR + 48_000 - FADE], 0.5, 0.01), "{:?}", &out[BAR + FADE..BAR + FADE + 4]);
    assert_eq!(loudest(&out[BAR + 48_000 + 2..]), 0.0, "after its end");
    // It starts on its tick, fading in.
    assert!(out[BAR + 1] > 0.0 && out[BAR + 1] < 0.05, "{}", out[BAR + 1]);
}

#[test]
fn it_goes_through_the_sounds_mute() {
    let tmp = tempfile::tempdir().unwrap();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    let mut p = song(2, vec![region(0, "a.wav", 48_000, n)]);
    p.groups[0].sounds[0].muted = true;
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    assert_eq!(loudest(&render(&mut e, 48_000)), 0.0);
}

/// A ramp of `frames` frames at `rate`: frame k is k / frames.
fn ramp(dir: &Path, name: &str, rate: u32, frames: usize) {
    wav(dir, name, rate, frames, |k| k as f32 / frames as f32);
}

#[test]
fn a_seek_into_it_plays_from_the_right_frame() {
    let tmp = tempfile::tempdir().unwrap();
    ramp(tmp.path(), "r.wav", 48_000, 48_000);
    let p = song(4, vec![region(4 * PPQ, "r.wav", 48_000, 48_000)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    render(&mut e, 1024);
    // 0.25 s into it (480 ticks at 120 BPM).
    e.seek(4 * PPQ + 480);
    let out = render(&mut e, 4096);
    for (f, v) in out.iter().enumerate().skip(FADE) {
        let want = 0.25 + f as f32 / 48_000.0;
        assert!((v - want).abs() < 0.002, "frame {f}: {v} for {want}");
    }
}

#[test]
fn the_songs_loop_replays_it() {
    let tmp = tempfile::tempdir().unwrap();
    // 1.5 s from bar 2 of a 2-bar song: it ends half a second before the loop does.
    ramp(tmp.path(), "r.wav", 48_000, 72_000);
    let p = song(2, vec![region(4 * PPQ, "r.wav", 48_000, 72_000)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    e.looping = true;
    let out = render(&mut e, 4 * BAR);
    for pass in 0..2 {
        let at = pass * 2 * BAR;
        assert_eq!(loudest(&out[at + 2 * FADE..at + BAR]), 0.0, "pass {pass}: bar 1 silent");
        let v = out[at + BAR + 24_000];
        assert!((v - 1.0 / 3.0).abs() < 0.002, "pass {pass}: 0.5 s into it: {v}");
    }
}

#[test]
fn a_later_region_cuts_an_earlier_one() {
    let tmp = tempfile::tempdir().unwrap();
    let a = constant(tmp.path(), "a.wav", 0.2, 5.0);
    let b = constant(tmp.path(), "b.wav", 0.8, 1.0);
    let p = song(4, vec![region(0, "a.wav", 48_000, a), region(4 * PPQ, "b.wav", 48_000, b)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    let out = render(&mut e, 4 * BAR);
    assert!(near(&out[FADE..BAR], 0.2, 0.01));
    assert!(near(&out[BAR + FADE..BAR + 48_000 - FADE], 0.8, 0.01));
    // The earlier one was cut off there: it doesn't come back.
    assert_eq!(loudest(&out[BAR + 48_000 + 2..]), 0.0);
    // Crossfaded: no step larger than the fades make.
    let step = out[BAR - 8..BAR + FADE].windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
    assert!(step < 0.01, "{step}");
}

#[test]
fn a_different_tempo_moves_its_end_not_its_start() {
    let tmp = tempfile::tempdir().unwrap();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    for tempo in [120.0, 60.0] {
        let mut p = song(4, vec![region(4 * PPQ, "a.wav", 48_000, n)]);
        p.tempo = tempo;
        let start = (4 * PPQ) as usize * (BAR / (4 * PPQ) as usize) * 120 / tempo as usize;
        let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
        let out = render(&mut e, start + 2 * 48_000);
        assert_eq!(loudest(&out[..start]), 0.0, "at {tempo}: before bar 2");
        assert!(out[start + 1] > 0.0, "at {tempo}: from bar 2");
        assert!(near(&out[start + FADE..start + 48_000 - FADE], 0.5, 0.01), "at {tempo}: a second of it");
        assert_eq!(loudest(&out[start + 48_000 + 2..]), 0.0, "at {tempo}: and no more");
        let end = p.groups[0].sounds[0].regions[0].end(&p);
        assert_eq!(end, 4 * PPQ + (PPQ as f64 * tempo / 60.0) as i64, "its end on the song");
    }
}

/// Review Focus 2: the tempo moving every block (as a followed clock moves it) doesn't
/// move its read head.
#[test]
fn a_wobbling_tempo_leaves_it_unbroken() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 2 * 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let p = song(4, vec![region(0, "r.wav", 48_000, n as u64)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    let mut k = 0;
    let out = render_by(&mut e, n, 256, |e| {
        e.set_tempo(if k % 2 == 0 { 120.0 } else { 120.1 });
        k += 1;
    });
    let ramp_step = 1.0 / n as f32;
    for (f, w) in out[..n - 2 * FADE].windows(2).enumerate() {
        assert!((w[1] - w[0]).abs() <= 2.0 * ramp_step, "frame {f}: {} then {}", w[0], w[1]);
    }
    assert!((out[48_000] - 0.5).abs() < 0.002, "{}", out[48_000]);
}

/// Review Focus 4: a file at another rate plays at its own speed.
#[test]
fn a_file_at_another_rate_plays_at_its_own_speed() {
    let tmp = tempfile::tempdir().unwrap();
    ramp(tmp.path(), "r.wav", 44_100, 44_100);
    let p = song(4, vec![region(0, "r.wav", 44_100, 44_100)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    let out = render(&mut e, 2 * 48_000);
    let last = out.iter().rposition(|v| *v != 0.0).unwrap();
    assert!(last.abs_diff(48_000) <= 64, "ends at {last}");
    // Half way through the file, half way up the ramp.
    assert!((out[24_000] - 0.5).abs() < 0.002, "{}", out[24_000]);
}

/// Review Focus 3.
#[test]
fn a_missing_file_is_silent() {
    let tmp = tempfile::tempdir().unwrap();
    let p = song(2, vec![region(0, "gone.wav", 48_000, 48_000)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    assert_eq!(e.regions.len(), 1);
    assert_eq!(loudest(&render(&mut e, BAR)), 0.0);
}

#[test]
fn ideas_modes_are_silent() {
    let tmp = tempfile::tempdir().unwrap();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    let p = song(2, vec![region(0, "a.wav", 48_000, n)]);
    for mode in [Mode::Scene(0), Mode::Pattern(0, 0)] {
        let mut e = engine_in(&p, tmp.path(), mode);
        assert_eq!(loudest(&render(&mut e, 24_000)), 0.0, "{mode:?}");
        // Switched to the song without a new engine: it plays.
        e.jump(&p, Mode::Arrangement);
        let out = render(&mut e, 24_000);
        assert!(near(&out[FADE..], 0.5, 0.01), "{mode:?} then the song");
    }
}

#[test]
fn a_sound_with_only_regions_is_mixed() {
    let tmp = tempfile::tempdir().unwrap();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    let p = song(2, vec![region(0, "a.wav", 48_000, n)]);
    let snd = &p.groups[0].sounds[0];
    assert!(snd.sampler.is_none() && snd.plugin.is_none() && snd.slots.is_empty());
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    assert!(e.bufs[0][0].is_some(), "it has a channel");
    let out = render(&mut e, 24_000);
    assert!(near(&out[FADE..], 0.5, 0.01));
}

#[test]
fn a_project_without_regions_renders_as_before() {
    let p = project();
    let run = || {
        let mut e = click_engine_for(&p, SR);
        assert!(e.regions.is_empty());
        let mut out = Vec::new();
        let mut buf = vec![0f32; 1024];
        for _ in 0..100 {
            e.process(&mut buf);
            assert!(e.bufs.iter().flatten().flatten().all(|b| !b.inp_on), "no input taken");
            out.extend_from_slice(&buf);
        }
        out
    };
    let (a, b) = (run(), run());
    assert!(loudest(&a) > 0.5, "it plays");
    assert!(a.iter().zip(&b).all(|(x, y)| x.to_bits() == y.to_bits()));
}

#[test]
fn the_song_runs_to_its_last_regions_end() {
    let tmp = tempfile::tempdir().unwrap();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    // One bar, and a region from bar 2 for a second (two beats).
    let p = song(1, vec![region(4 * PPQ, "a.wav", 48_000, n)]);
    assert_eq!(timeline(&p, Mode::Arrangement).length, 6 * PPQ);
    assert_eq!(timeline(&p, Mode::Scene(0)).length, 4 * PPQ, "the Ideas view's isn't");
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    let out = render(&mut e, 2 * BAR);
    assert!(near(&out[BAR + FADE..BAR + 48_000 - FADE], 0.5, 0.01));
    assert!(!e.sequencing, "and stops there");
}

#[test]
fn a_region_sound_is_not_rendered_ahead() {
    let (tmp, mut p) = eight_project();
    let n = constant(tmp.path(), "a.wav", 0.5, 1.0);
    let path = tmp.path().join("a.wav").to_string_lossy().into_owned();
    p.groups[0].sounds[3].regions = vec![region(0, &path, 48_000, n)];
    let mut cache = SampleCache::default();
    let (mut e, _) = Engine::new(&p, None, SR, Mode::Arrangement, &mut cache);
    e.render_ahead(4096, 2, 512, true);
    assert_eq!(e.sounds_ahead(), 7, "all but the one with regions");
    assert!(e.link_ahead(0, 3).is_none());
}

/// An edit that leaves its regions alone (a new engine adopted) doesn't move or fade it.
#[test]
fn an_edit_elsewhere_leaves_it_playing() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 2 * 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let p = song(4, vec![region(0, "r.wav", 48_000, n as u64)]);
    let mut edited = p.clone();
    edited.groups[0].sounds[0].name = "Renamed".into();
    let mut cache = SampleCache::default();
    let (mut e, report) = Engine::new(&p, Some(&song_path(tmp.path())), SR, Mode::Arrangement, &mut cache);
    let mut k = 0;
    let out = render_by(&mut e, 48_000, 256, |e| {
        if k == 90 {
            let fresh = Engine::new_after(&edited, Some((&p, &report.chains)), Some(&song_path(tmp.path())), SR, e.mode(), &mut cache).0;
            drop(e.adopt(fresh, &edited));
        }
        k += 1;
    });
    let ramp_step = 1.0 / n as f32;
    for (f, w) in out.windows(2).enumerate().skip(FADE) {
        assert!((w[1] - w[0]).abs() <= 2.0 * ramp_step, "frame {f}: {} then {}", w[0], w[1]);
    }
}

/// Review Focus 2, through an edit: the tempo changed since it started, and then a new
/// engine is adopted; its head stays where it was (it isn't placed afresh from the song's
/// position, which the tempo change moved away from it).
#[test]
fn an_edit_after_a_tempo_change_leaves_it_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 3 * 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let p = song(4, vec![region(0, "r.wav", 48_000, n as u64)]);
    let mut edited = p.clone();
    edited.groups[0].sounds[0].name = "Renamed".into();
    let mut cache = SampleCache::default();
    let (mut e, report) = Engine::new(&p, Some(&song_path(tmp.path())), SR, Mode::Arrangement, &mut cache);
    let mut k = 0;
    let out = render_by(&mut e, 2 * 48_000, 256, |e| {
        // Half a second in, half the tempo; a second in, an edit.
        if k == 94 {
            e.set_tempo(60.0);
        }
        if k == 188 {
            let fresh = Engine::new_after(&edited, Some((&p, &report.chains)), Some(&song_path(tmp.path())), SR, e.mode(), &mut cache).0;
            drop(e.adopt(fresh, &edited));
        }
        k += 1;
    });
    let ramp_step = 1.0 / n as f32;
    for (f, w) in out.windows(2).enumerate().skip(FADE) {
        assert!((w[1] - w[0]).abs() <= 2.0 * ramp_step, "frame {f}: {} then {}", w[0], w[1]);
    }
}

/// The song loops one bar; a region of 3 s starts on it. Each pass it starts again on
/// the frame the loop comes round, from the file's first frame.
#[test]
fn a_region_at_the_loops_start_is_whole_on_every_pass() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 3 * 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let p = song(1, vec![region(0, "r.wav", 48_000, n as u64)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    e.looping = true;
    e.set_loop_range(0, 4 * PPQ);
    // (Blocks of 1000 frames: the loop comes round inside one.)
    let out = render_by(&mut e, 3 * BAR, 1000, |_| {});
    for pass in 0..3 {
        let at = pass * BAR;
        for f in FADE..BAR - 1 {
            let want = f as f32 / n as f32;
            assert!((out[at + f] - want).abs() < 0.002, "pass {pass}, frame {f}: {} for {want}", out[at + f]);
        }
        // Coming round: the last pass's audio fades out within the fade, and the file's
        // first frames fade in.
        if pass > 0 {
            let was = (BAR as f32) / n as f32;
            for f in 0..FADE {
                assert!(out[at + f] <= was + f as f32 / n as f32 + 0.002, "pass {pass}, frame {f}: {}", out[at + f]);
            }
        }
    }
}

/// A count-in that ends inside a block: the song, and its region at the start, begin on
/// the frame after it, from the region's first frame.
#[test]
fn a_region_at_the_songs_start_plays_from_its_first_frame_after_a_count_in() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let p = song(2, vec![region(0, "r.wav", 48_000, n as u64)]);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    e.set_metronome_volume(0.0);
    let count = 10_300;
    e.count_in(count as u64);
    let out = render_by(&mut e, count + 24_000, 512, |_| {});
    assert_eq!(loudest(&out[..count]), 0.0, "the count-in");
    for f in FADE..20_000 {
        let want = f as f32 / n as f32;
        assert!((out[count + f] - want).abs() < 0.002, "frame {f}: {} for {want}", out[count + f]);
    }
}

/// The app's tempo change by hand is a document edit: a new engine, built from the
/// project at the new tempo, is adopted while a region sounds. Its end on the song moved
/// with the tempo; its head stays where it was.
#[test]
fn a_new_engine_at_another_tempo_leaves_it_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 3 * 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let p = song(4, vec![region(0, "r.wav", 48_000, n as u64)]);
    let mut slower = p.clone();
    slower.tempo = 90.0;
    let mut cache = SampleCache::default();
    let (mut e, report) = Engine::new(&p, Some(&song_path(tmp.path())), SR, Mode::Arrangement, &mut cache);
    let mut k = 0;
    let out = render_by(&mut e, 2 * 48_000, 256, |e| {
        // Half a second in, the tempo is changed.
        if k == 94 {
            let fresh = Engine::new_after(&slower, Some((&p, &report.chains)), Some(&song_path(tmp.path())), SR, e.mode(), &mut cache).0;
            let mut timelines = Timelines::of(&slower, &[e.mode()]);
            drop(e.adopt_with(fresh, &mut timelines));
        }
        k += 1;
    });
    assert_eq!(e.tempo(), 90.0, "the new tempo plays");
    let ramp_step = 1.0 / n as f32;
    for (f, w) in out.windows(2).enumerate().skip(FADE) {
        assert!((w[1] - w[0]).abs() <= 2.0 * ramp_step, "frame {f}: {} then {}", w[0], w[1]);
    }
}

/// Section 1 (a bar) at the song's 120 BPM, section 2's scene at 60; a ramp from the
/// song's start reaches into section 2. Played from the middle of section 2, it's where a
/// play-through from the start has it there: 2 s of section 1 and 1 s of section 2 in.
#[test]
fn a_seek_past_a_scene_tempo_plays_from_the_right_frame() {
    let tmp = tempfile::tempdir().unwrap();
    let n = 6 * 48_000;
    ramp(tmp.path(), "r.wav", 48_000, n);
    let mut p = song(1, vec![region(0, "r.wav", 48_000, n as u64)]);
    p.scenes.push(Scene { patterns: vec![(0, 0)], tempo: Some(60.0), ..Default::default() });
    p.sections.push(Section { scene: Some(1), length: 8 * PPQ, auto: false });
    let through = render(&mut engine_in(&p, tmp.path(), Mode::Arrangement), 4 * 48_000);
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    render(&mut e, 1024);
    // A beat into section 2.
    e.seek(5 * PPQ);
    let out = render(&mut e, 24_000);
    assert_eq!(e.tempo(), 60.0, "section 2's tempo");
    for f in FADE..24_000 {
        let (v, want) = (out[f], through[3 * 48_000 + f]);
        assert!((v - want).abs() < 0.002, "frame {f}: {v} for {want}");
    }
}

/// Spans of 2048, 256 and 2048 frames. A region sounds through most of the first, nothing
/// in the second, and in the third a short one plays in its first part, before section 2
/// starts (where the span is split). What the first span's region left in the sound's
/// input past the second span's length isn't heard in the third span's later part.
#[test]
fn an_earlier_spans_region_audio_is_not_heard_again() {
    let tmp = tempfile::tempdir().unwrap();
    wav(tmp.path(), "a.wav", 48_000, 2000, |_| 0.5);
    wav(tmp.path(), "b.wav", 48_000, 600, |_| 0.5);
    let (a, b) = (2000, 600);
    // 25 frames a tick at 120 BPM. The first span from frame 92_672, the third from
    // 94_976: section 2 starts 1024 frames into it.
    let mut p = song(1, vec![region(3707, "a.wav", 48_000, a), region(3804, "b.wav", 48_000, b)]);
    p.sections.push(Section { scene: Some(0), length: 4 * PPQ, auto: false });
    let mut e = engine_in(&p, tmp.path(), Mode::Arrangement);
    render_by(&mut e, 92_672, 512, |_| {});
    let mut spans = Vec::new();
    for frames in [2048, 256, 2048] {
        let mut buf = vec![0f32; frames * 2];
        e.process(&mut buf);
        spans.push(buf.chunks(2).map(|f| f[0]).collect::<Vec<_>>());
    }
    assert!(loudest(&spans[0][FADE..1900]) > 0.4, "the first region plays");
    assert_eq!(loudest(&spans[1]), 0.0, "nothing in the second span");
    assert!(loudest(&spans[2][124..724]) > 0.4, "the second region plays");
    let past = &spans[2][800..];
    assert_eq!(loudest(past), 0.0, "and then nothing; heard from {:?}", past.iter().position(|v| *v != 0.0).map(|f| f + 800));
}
