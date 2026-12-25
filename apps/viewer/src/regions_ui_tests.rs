//! Audio regions in the app: dropping a file, moving, trimming, splitting, duplicating
//! and deleting them, each one undo step.

use crate::regions_ui::{RegionAct as R, forget};
use deckard_model::region::Region;
use std::path::{Path, PathBuf};

const RATE: u32 = 48_000;

/// A new project (120 BPM) and a folder for its files.
fn app() -> (crate::App, tempfile::TempDir) {
    let mut app = crate::App::default();
    app.new_project();
    (app, tempfile::tempdir().unwrap())
}

/// A silent mono WAV of `frames` frames at 48 kHz.
fn wav(dir: &Path, name: &str, frames: u32) -> PathBuf {
    let path = dir.join(name);
    let spec = hound::WavSpec { channels: 1, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for _ in 0..frames {
        w.write_sample(0i16).unwrap();
    }
    w.finalize().unwrap();
    path
}

fn regions(app: &crate::App, g: usize, s: usize) -> Vec<Region> {
    app.doc.as_ref().unwrap().borrow().project().groups[g].sounds[s].regions.clone()
}

fn undo_label(app: &crate::App) -> Option<String> {
    app.doc.as_ref().unwrap().borrow().undo_label().map(str::to_string)
}

/// A region of a two-second file at tick `position`, dropped on sound 0 of group 0.
fn dropped(app: &mut crate::App, dir: &Path, position: i64) -> Region {
    app.drop_audio(0, 0, position, wav(dir, "a.wav", 2 * RATE));
    regions(app, 0, 0).into_iter().find(|r| r.position == position).unwrap()
}

#[test]
fn dropping_a_file_makes_a_region_of_the_whole_file() {
    let (mut app, dir) = app();
    app.doc.as_ref().unwrap().borrow_mut().save_as(&dir.path().join("song.mxprj")).unwrap();
    let r = dropped(&mut app, dir.path(), 1920);
    assert_eq!((r.position, r.rate, r.length, r.start, r.frames), (1920, RATE, 2 * RATE as u64, 0, 2 * RATE as u64));
    assert_eq!(r.path, "a.wav", "relative to the project");
    assert_eq!(undo_label(&app).as_deref(), Some("Add Audio Clip"));
    assert_eq!(app.selected_region(), Some((0, 0, 0)));
}

#[test]
fn move_to_another_sound_and_undo() {
    let (mut app, dir) = app();
    let r = dropped(&mut app, dir.path(), 0);
    app.region_act(0, 0, 0, R::Move((0, 1), 960));
    assert!(regions(&app, 0, 0).is_empty());
    assert_eq!(regions(&app, 0, 1), vec![Region { position: 960, ..r.clone() }]);
    assert_eq!(undo_label(&app).as_deref(), Some("Move Audio Clip"));
    assert_eq!(app.selected_region(), Some((0, 1, 0)));
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    assert_eq!(regions(&app, 0, 0), vec![r]);
    assert!(regions(&app, 0, 1).is_empty());
}

#[test]
fn trimming_the_start_keeps_the_audio_in_place() {
    let (mut app, dir) = app();
    let r = dropped(&mut app, dir.path(), 960);
    app.region_act(0, 0, 0, R::TrimStart(960 + 480));
    let t = &regions(&app, 0, 0)[0];
    assert_eq!((t.position, t.start, t.frames), (r.position + 480, 12_000, r.frames - 12_000));
    assert_eq!(undo_label(&app).as_deref(), Some("Trim Audio Clip"));
    // And back out again to where the file begins.
    app.region_act(0, 0, 0, R::TrimStart(0));
    let t = &regions(&app, 0, 0)[0];
    assert_eq!((t.position, t.start, t.frames), (960, 0, r.frames));
}

#[test]
fn trims_are_clamped() {
    let (mut app, dir) = app();
    let r = dropped(&mut app, dir.path(), 0);
    // The start past the end leaves a frame.
    app.region_act(0, 0, 0, R::TrimStart(100_000));
    assert_eq!(regions(&app, 0, 0)[0].frames, 1);
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    // Before the song's start, nothing changes (and no step).
    app.region_act(0, 0, 0, R::TrimStart(-960));
    assert_eq!(regions(&app, 0, 0), vec![r.clone()]);
    assert_eq!(undo_label(&app).as_deref(), Some("Add Audio Clip"));
    // The end before the start leaves a frame.
    app.region_act(0, 0, 0, R::TrimEnd(-960));
    assert_eq!(regions(&app, 0, 0)[0].frames, 1);
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    // Past the file's end stops at it.
    app.region_act(0, 0, 0, R::TrimEnd(960));
    assert_eq!(regions(&app, 0, 0)[0].frames, 48_000 / 2, "half a second: 960 ticks");
    app.region_act(0, 0, 0, R::TrimEnd(1_000_000));
    assert_eq!(regions(&app, 0, 0)[0].frames, r.length);
}

#[test]
fn split_makes_two_that_meet() {
    let (mut app, dir) = app();
    let r = dropped(&mut app, dir.path(), 0);
    app.region_act(0, 0, 0, R::Split(960));
    let v = regions(&app, 0, 0);
    assert_eq!(v.len(), 2);
    assert_eq!((v[0].position, v[1].position), (0, 960));
    assert_eq!(v[0].frames + v[1].frames, r.frames);
    assert_eq!(v[1].start, v[0].start + v[0].frames);
    assert_eq!((&v[0].path, &v[1].path), (&r.path, &r.path));
    assert_eq!(undo_label(&app).as_deref(), Some("Split Audio Clip"));
    // Outside the region: nothing.
    app.region_act(0, 0, 1, R::Split(100_000));
    assert_eq!(regions(&app, 0, 0), v);
}

#[test]
fn duplicate_follows_the_region() {
    let (mut app, dir) = app();
    let r = dropped(&mut app, dir.path(), 0);
    app.region_act(0, 0, 0, R::Duplicate);
    let v = regions(&app, 0, 0);
    assert_eq!(v.len(), 2);
    let end = {
        let d = app.doc.as_ref().unwrap().borrow();
        r.end(d.project())
    };
    assert_eq!(v[1], Region { position: end, ..r });
    assert_eq!(app.selected_region(), Some((0, 0, 1)));
    assert_eq!(undo_label(&app).as_deref(), Some("Duplicate Audio Clip"));
}

#[test]
fn delete_leaves_the_file() {
    let (mut app, dir) = app();
    let file = wav(dir.path(), "b.wav", 4800);
    app.drop_audio(0, 0, 0, file.clone());
    app.region_act(0, 0, 0, R::Delete);
    assert!(regions(&app, 0, 0).is_empty());
    assert!(file.exists());
    assert_eq!(app.selected_region(), None);
    assert_eq!(undo_label(&app).as_deref(), Some("Delete Audio Clip"));
}

#[test]
fn an_unreadable_file_adds_nothing_and_says_so() {
    let (mut app, dir) = app();
    let bad = dir.path().join("bad.wav");
    std::fs::write(&bad, b"not audio").unwrap();
    app.drop_audio(0, 0, 0, bad);
    assert!(regions(&app, 0, 0).is_empty());
    assert!(app.status.contains("bad.wav"), "{}", app.status);
}

#[test]
fn open_groups_and_the_selection_belong_to_the_project() {
    let (mut app, dir) = app();
    dropped(&mut app, dir.path(), 0);
    assert!(!app.group_open(2));
    app.toggle_group_open(2);
    assert!(app.group_open(2));
    app.toggle_group_open(2);
    assert!(!app.group_open(2));
    app.toggle_group_open(2);
    forget();
    assert!(!app.group_open(2));
    assert_eq!(app.selected_region(), None);
}

/// An undo that leaves another region at the selected index: the selection names
/// nothing, not that one.
#[test]
fn a_selection_follows_its_region_not_its_index() {
    let (mut app, dir) = app();
    let a = dropped(&mut app, dir.path(), 1920);
    // (Another label, so the undo takes this step alone.)
    let d = Region { position: 0, path: "d.wav".into(), ..a.clone() };
    app.doc.as_ref().unwrap().borrow_mut().set_regions(0, 0, vec![d, a.clone()], "Other").unwrap();
    app.region_act(0, 0, 0, R::Select);
    assert_eq!(app.selected_region(), Some((0, 0, 0)), "the new one, first");
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    assert_eq!(regions(&app, 0, 0), vec![a.clone()]);
    assert_eq!(app.selected_region(), None, "its region is gone");
    // Selected, it's found again wherever it moves to in the list.
    app.region_act(0, 0, 0, R::Select);
    app.drop_audio(0, 0, 0, wav(dir.path(), "e.wav", RATE));
    app.region_act(0, 0, 1, R::Select);
    assert_eq!(regions(&app, 0, 0)[1], a);
    app.region_act(0, 0, 0, R::Delete);
    assert_eq!(app.selected_region(), None, "deleting selects nothing");
    app.region_act(0, 0, 0, R::Select);
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    assert_eq!(app.selected_region(), Some((0, 0, 1)), "the undo put e.wav's back before it");
}

/// Deleting an earlier Group shifts the next one into the selected one's place: the
/// selection names nothing rather than that Group's region.
#[test]
fn a_selection_doesnt_slide_onto_a_neighbour() {
    let (mut app, dir) = app();
    for _ in 0..2 {
        app.doc.as_ref().unwrap().borrow_mut().add_group().unwrap();
    }
    for g in 0..3 {
        app.drop_audio(g, 0, 0, wav(dir.path(), &format!("{g}.wav"), RATE));
    }
    app.region_act(1, 0, 0, R::Select);
    assert_eq!(app.selected_region(), Some((1, 0, 0)));
    app.doc.as_ref().unwrap().borrow_mut().delete_group(0).unwrap();
    assert_eq!(app.selected_region(), None);
}
