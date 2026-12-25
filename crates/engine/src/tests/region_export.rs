//! Audio regions in an export ([`crate::export`]).

use super::*;
use crate::export::{Format, Range, Rendered, Stem, exportable_sounds, playing, render, sound_is_empty, stem_project};
use deckard_model::region::Region;
use std::sync::atomic::AtomicBool;

/// A bar at 120 BPM and 48 kHz.
const BAR: usize = 96_000;

/// A ramp file (frame k is k / 300000) of two bars at 48 kHz, and a three-bar song of
/// empty sections whose one sound plays it from bar 2 (on to the end of bar 3).
fn song() -> (tempfile::TempDir, Project) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ramp.wav");
    let spec = hound::WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for k in 0..2 * BAR {
        let v = k as f32 / 300_000.0;
        w.write_sample(v).unwrap();
        w.write_sample(v).unwrap();
    }
    w.finalize().unwrap();
    let frames = 2 * BAR as u64;
    let region = Region { position: 4 * PPQ, path: path.to_string_lossy().into_owned(), rate: 48_000, length: frames, start: 0, frames };
    let p = Project {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        groups: vec![Group {
            level: 0.75,
            sounds: vec![Sound { level: 0.75, regions: vec![region], ..Default::default() }],
            patterns: vec![Pattern { length: 4 * PPQ, ..Default::default() }],
            ..Default::default()
        }],
        scenes: vec![Scene { patterns: vec![(0, 0)], ..Default::default() }],
        sections: vec![Section { scene: Some(0), length: 4 * PPQ, auto: false }; 3],
        ..Default::default()
    };
    (dir, p)
}

fn go(p: &Project, range: Range) -> Rendered {
    let f = Format { loop_optimize: false, ..Format::default() };
    let (q, mode, offset) = playing(&stem_project(p, Stem::Master), range);
    render(&q, None, mode, offset, &Format { rate: 48_000, ..f }, &mut SampleCache::default(), &AtomicBool::new(false), &mut |_| {})
        .unwrap()
}

fn left(r: &Rendered) -> Vec<f32> {
    r.audio.chunks(2).map(|f| f[0]).collect()
}

#[test]
fn a_range_export_has_the_regions_in_it() {
    let (_dir, p) = song();
    let song = left(&go(&p, Range::Song));
    assert!(song[BAR + 40_000] > 0.05, "the song plays the region");

    // Section 2: the region from its own start.
    let two = go(&p, Range::Sections(1, 1));
    assert_eq!(two.range_frames, BAR);
    let two = left(&two);
    assert!(two[..200].iter().all(|v| v.abs() < 0.01), "starts at the file's start");
    for i in 1000..BAR - 1000 {
        assert!((two[i] - song[BAR + i]).abs() < 1e-4, "section 2, frame {i}");
    }

    // Section 3: the region a bar in, over one bar.
    let three = go(&p, Range::Sections(2, 2));
    assert_eq!(three.range_frames, BAR);
    let three = left(&three);
    assert!(three[5000] > 0.1, "starts a bar into the file: {}", three[5000]);
    for i in 1000..BAR - 1000 {
        assert!((three[i] - song[2 * BAR + i]).abs() < 1e-4, "section 3, frame {i}");
    }
}

#[test]
fn a_region_is_cut_where_the_range_ends() {
    let (_dir, p) = song();
    // Section 1 alone has none of it; sections 2 alone stop at the bar line.
    assert!(left(&go(&p, Range::Sections(0, 0))).iter().all(|v| v.abs() < 1e-6));
    let two = go(&p, Range::Sections(1, 1));
    assert_eq!(two.frames(), BAR, "no tail past the range");
}

#[test]
fn a_sound_with_only_regions_is_exportable() {
    let (_dir, p) = song();
    assert!(!sound_is_empty(&p.groups[0].sounds[0]));
    assert_eq!(exportable_sounds(&p, 0), vec![0]);
}
