//! Audio clips (regions) on the Song view's Sound rows: dropped there, dragged along
//! and between rows, trimmed by their edges, split from their menu, deleted by key, and
//! drawn hatched when their file is gone.

use super::*;
use crate::layout::{Act, header_rect};
use deckard_model::region::Region;
use egui::Modifiers;

const RATE: u32 = 48_000;

/// A mono sine WAV of `seconds` at 48 kHz (a bar is two seconds at 120 BPM).
fn wav(dir: &Path, name: &str, seconds: f32, hz: f32) -> PathBuf {
    let path = dir.join(name);
    let spec = hound::WavSpec { channels: 1, sample_rate: RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    let frames = (seconds * RATE as f32) as u32;
    for f in 0..frames {
        let t = f as f32 / RATE as f32;
        // A tone that swells and fades, so the waveform has a shape.
        let env = (std::f32::consts::PI * f as f32 / frames as f32).sin();
        w.write_sample(((2.0 * std::f32::consts::PI * hz * t).sin() * env * 0.8 * i16::MAX as f32) as i16).unwrap();
    }
    w.finalize().unwrap();
    path
}

fn region_of(file: &Path, position: i64) -> Region {
    let frames = hound::WavReader::open(file).unwrap().duration() as u64;
    Region { position, path: file.to_string_lossy().into_owned(), rate: RATE, length: frames, start: 0, frames }
}

fn regions(h: &Harness<'static, App>, g: usize, s: usize) -> Vec<Region> {
    project_of(h).groups[g].sounds[s].regions.clone()
}

fn bar(h: &Harness<'static, App>) -> i64 {
    project_of(h).bar_length()
}

/// A new project in the Song view with Group A open: Sound 1 has a two-bar region at
/// bar 2 (the second bar), Sound 2 a one-bar region at bar 6.
fn song() -> (Harness<'static, App>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut h = blank_harness(true);
    let bar = bar(&h);
    let (a, b) = (wav(dir.path(), "a.wav", 4.0, 220.0), wav(dir.path(), "b.wav", 2.0, 330.0));
    {
        let doc = h.state().doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        d.set_regions(0, 0, vec![region_of(&a, bar)], "t").unwrap();
        d.set_regions(0, 1, vec![region_of(&b, 5 * bar)], "t").unwrap();
    }
    h.state_mut().toggle_group_open(0);
    h.run_steps(3);
    (h, dir)
}

fn noted(h: &Harness<'static, App>, name: &str) -> Option<egui::Rect> {
    h.ctx.data(|d| d.get_temp(header_rect(name)))
}

/// The x of song tick `tick` (the view not scrolled) and the pixels per tick.
fn x_of(h: &Harness<'static, App>, tick: i64) -> f32 {
    let p = project_of(h);
    let sections: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sections"))).expect("Song sections drawn");
    let total = (p.arrangement_length() as f32 / p.bar_length() as f32).max(16.0);
    let ppb = ((sections.width() - 40.0) / total).max(12.0);
    sections.left() + tick as f32 / p.bar_length() as f32 * ppb
}

/// The middle of Sound `s`'s row (of Group A) at tick `tick`.
fn on_row(h: &Harness<'static, App>, s: usize, tick: i64) -> Pos2 {
    let row = noted(h, &format!("sound row 0 {s}")).expect("the Sound's row");
    Pos2::new(x_of(h, tick), row.center().y)
}

fn drag_with(h: &mut Harness<'static, App>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    h.event(Event::ModifiersChanged(modifiers));
    h.hover_at(from);
    h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 6.0)));
        h.step();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers });
    h.step();
    h.event(Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(3);
}

/// Steps until every region's waveform is ready (they're worked out off the UI thread).
fn waveforms(h: &mut Harness<'static, App>) {
    // (A frame first, so every region shown has asked for its waveform.)
    h.step();
    let wait = std::time::Instant::now();
    while crate::regions_ui::peaks_pending() && wait.elapsed() < std::time::Duration::from_secs(20) {
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.step();
    }
    h.run_steps(2);
}

#[test]
fn a_dropped_file_becomes_a_region_on_that_row() {
    let (mut h, dir) = song();
    let bar = bar(&h);
    // From the desktop, onto Sound 1's row in the ninth bar: a region there, and the
    // focused sound gets no sample.
    let c = wav(dir.path(), "c.wav", 1.0, 440.0);
    let at = on_row(&h, 0, 8 * bar + bar / 10);
    h.hover_at(at);
    h.input_mut().hovered_files = vec![egui::HoveredFile { path: Some(c.clone()), ..Default::default() }];
    h.step();
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files = vec![std::sync::Arc::new(Dropped(c.clone())) as egui::DroppedFileHandle];
    h.step();
    h.input_mut().dropped_files.clear();
    h.run_steps(3);
    let v = regions(&h, 0, 0);
    assert_eq!(v.len(), 2, "{v:?}");
    assert_eq!(v[1].position, 8 * bar, "snapped to the bar");
    assert_eq!(v[1].frames, RATE as u64);
    assert!(project_of(&h).groups[0].sounds[0].slots.is_empty(), "not loaded as the sound's sample too");

    // From the Browser's files, onto Sound 2's row.
    let d = wav(dir.path(), "d.wav", 1.0, 440.0);
    let at = on_row(&h, 1, 10 * bar);
    egui::DragAndDrop::set_payload(&h.ctx, layout::browser::DraggedFile(d));
    h.hover_at(at);
    h.step();
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(regions(&h, 0, 1).iter().map(|r| r.position).collect::<Vec<_>>(), vec![5 * bar, 10 * bar]);

    // A recorded take, onto Sound 2's row.
    let e = wav(dir.path(), "e.wav", 1.0, 440.0);
    let at = on_row(&h, 1, 12 * bar);
    egui::DragAndDrop::set_payload(&h.ctx, layout::sampling::DraggedTake(e));
    h.hover_at(at);
    h.step();
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(regions(&h, 0, 1).len(), 3);
    assert_eq!(regions(&h, 0, 1)[2].position, 12 * bar);
}

#[test]
fn dragging_moves_it_along_and_to_another_row() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let r = noted(&h, "region 0 0 0").expect("the region is drawn");
    assert_eq!(r.left().round(), x_of(&h, bar).round());
    assert!(noted(&h, "region 0 1 0").is_some());

    // One bar along.
    let from = on_row(&h, 0, bar + bar / 2);
    let to = from + egui::vec2(x_of(&h, bar) - x_of(&h, 0), 0.0);
    drag_with(&mut h, from, to, Modifiers::NONE);
    assert_eq!(regions(&h, 0, 0)[0].position, 2 * bar);
    assert_eq!(h.state().selected_region(), Some((0, 0, 0)));

    // To Sound 2's row, a bar earlier.
    let from = on_row(&h, 0, 2 * bar + bar / 2);
    let to = on_row(&h, 1, bar + bar / 2);
    drag_with(&mut h, from, to, Modifiers::NONE);
    assert!(regions(&h, 0, 0).is_empty());
    assert_eq!(regions(&h, 0, 1).iter().map(|r| r.position).collect::<Vec<_>>(), vec![bar, 5 * bar]);
    assert_eq!(h.state().selected_region(), Some((0, 1, 0)));

    // Onto the Group's own row: refused.
    let before = project_of(&h);
    let from = on_row(&h, 1, bar + bar / 2);
    let group = noted(&h, "group row 0").unwrap();
    drag_with(&mut h, from, Pos2::new(from.x, group.center().y), Modifiers::NONE);
    assert_eq!(project_of(&h).groups[0].sounds[1].regions, before.groups[0].sounds[1].regions);
}

#[test]
fn dragging_an_edge_trims_it() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let r = regions(&h, 0, 0)[0].clone();
    // The left edge a bar in: the audio stays where it was.
    let edge = on_row(&h, 0, bar);
    let to = on_row(&h, 0, 2 * bar);
    drag_with(&mut h, edge, to, Modifiers::NONE);
    let t = regions(&h, 0, 0)[0].clone();
    assert_eq!((t.position, t.start, t.frames), (2 * bar, 2 * RATE as u64, r.frames - 2 * RATE as u64));
    assert_eq!(h.state().doc.as_ref().unwrap().borrow().undo_label(), Some("Trim Audio Clip"));

    // The right edge (a bar on, at 3 bars): past the file's end it stops there; a third
    // of a bar back snaps to where it was.
    let end = on_row(&h, 0, 3 * bar);
    let to = on_row(&h, 0, 5 * bar);
    drag_with(&mut h, end, to, Modifiers::NONE);
    assert_eq!(regions(&h, 0, 0)[0].frames, r.frames - 2 * RATE as u64, "not past the file's end");
    let end = on_row(&h, 0, 3 * bar);
    let to = on_row(&h, 0, 3 * bar - bar / 3);
    drag_with(&mut h, end, to, Modifiers::NONE);
    assert_eq!(regions(&h, 0, 0)[0].frames, r.frames - 2 * RATE as u64, "snapped back to where it was");
    // Shortened by half a bar with Alt (no snap).
    let to = on_row(&h, 0, 3 * bar - bar / 2);
    drag_with(&mut h, end, to, Modifiers::ALT);
    let frames = regions(&h, 0, 0)[0].frames as i64;
    assert!((frames - RATE as i64).abs() < 200, "a second left: {frames}");
}

#[test]
fn alt_frees_the_snap() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let from = on_row(&h, 0, bar + bar / 2);
    let by = (x_of(&h, bar) - x_of(&h, 0)) * 0.3;
    drag_with(&mut h, from, from + egui::vec2(by, 0.0), Modifiers::NONE);
    assert_eq!(regions(&h, 0, 0)[0].position, bar, "without Alt, a third of a bar snaps back");
    drag_with(&mut h, from, from + egui::vec2(by, 0.0), Modifiers::ALT);
    let at = regions(&h, 0, 0)[0].position;
    assert!((at - (bar + bar * 3 / 10)).abs() <= bar / 50, "with Alt, where it was dropped: {at}");
}

#[test]
fn the_menu_splits_at_the_pointer() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let r = regions(&h, 0, 0)[0].clone();
    let at = on_row(&h, 0, bar + bar * 3 / 4);
    right_click(&mut h, at);
    assert!(h.query_by_label("Split").is_some(), "the region's menu opened");
    assert!(h.query_by_label("Duplicate").is_some());
    assert!(h.query_by_label("Delete").is_some());
    press(&mut h, "Split");
    let v = regions(&h, 0, 0);
    assert_eq!(v.len(), 2, "{v:?}");
    assert!((v[1].position - (bar + bar * 3 / 4)).abs() <= bar / 50, "split at the pointer: {}", v[1].position);
    assert_eq!(v[0].frames + v[1].frames, r.frames);
}

#[test]
fn delete_removes_the_selected_region() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    // A pattern clip selected first: clicking the region takes the selection from it.
    h.state_mut().create_empty_clip(12 * bar);
    h.run_steps(2);
    assert!(h.state().clip.is_some());
    let at = on_row(&h, 0, bar + bar / 2);
    click(&mut h, at);
    assert_eq!(h.state().selected_region(), Some((0, 0, 0)));
    assert_eq!(h.state().clip, None, "one selection at a time");

    // ⌘D: a copy after it; ⌘E: a split at the song's position.
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::D);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).iter().map(|r| r.position).collect::<Vec<_>>(), vec![bar, 3 * bar]);
    assert_eq!(h.state().selected_region(), Some((0, 0, 1)), "the copy is selected");
    h.state_mut().parked = Some(Playhead { mode: Mode::Arrangement, queued: None, position: (4 * bar) as f64, played: 0.0 });
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::E);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).iter().map(|r| r.position).collect::<Vec<_>>(), vec![bar, 3 * bar, 4 * bar]);

    // Delete: the selected one goes (the right half of the split).
    assert_eq!(h.state().selected_region(), Some((0, 0, 2)));
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).iter().map(|r| r.position).collect::<Vec<_>>(), vec![bar, 3 * bar]);
    assert_eq!(h.state().selected_region(), None);
    assert_eq!(project_of(&h).groups[0].clips.len(), 1, "the pattern clip stays");
}

#[test]
fn a_missing_file_is_drawn_and_said_once() {
    let dir = tempfile::tempdir().unwrap();
    let song = dir.path().join("song.mxprj");
    let gone = wav(dir.path(), "gone.wav", 2.0, 220.0);
    {
        let mut d = deckard_doc::Document::new_project().unwrap();
        let bar = d.project().bar_length();
        let here = wav(dir.path(), "here.wav", 2.0, 330.0);
        d.set_regions(0, 0, vec![region_of(&gone, bar)], "t").unwrap();
        d.set_regions(0, 1, vec![region_of(&here, bar), region_of(&gone, 4 * bar)], "t").unwrap();
        d.save_as(&song).unwrap();
    }
    std::fs::remove_file(&gone).unwrap();
    let mut app = App { settings: settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.open(&song);
    assert_eq!(app.status, "2 audio clips' files are missing");
    let mut h = harness_of(app, true);
    h.state_mut().toggle_group_open(0);
    h.state_mut().status = "something else".into();
    waveforms(&mut h);
    assert_eq!(h.state().status, "something else", "said once, on opening");

    let missing = noted(&h, "region 0 0 0").expect("the missing one is drawn");
    // (Diagonal lines: the waveform's are upright.)
    let hatched = |r: egui::Rect| {
        h.output()
            .shapes
            .iter()
            .filter(|s| {
                matches!(&s.shape, egui::Shape::LineSegment { points: [a, b], .. }
                if r.contains(*a) && r.contains(*b) && a.x != b.x && a.y != b.y)
            })
            .count()
    };
    assert!(hatched(missing) >= 3, "hatched");
    let named = h
        .output()
        .shapes
        .iter()
        .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == "gone.wav" && missing.contains(t.pos)));
    assert!(named, "with its file's name");
    let found = noted(&h, "region 0 1 0").unwrap();
    assert_eq!(hatched(found), 0, "a found file isn't hatched");
    let upright = h
        .output()
        .shapes
        .iter()
        .filter(|s| matches!(&s.shape, egui::Shape::LineSegment { points: [a, b], .. } if found.contains(*a) && a.x == b.x))
        .count();
    assert!(upright > 10, "a found file has its waveform: {upright}");
}

/// The Song view with Group A open and three audio clips, to
/// `$DECKARD_RENDER_DIR/song-regions.png` (run with `--ignored`; needs a GPU).
#[test]
#[ignore]
fn render_song_regions() {
    let Some(out) = render_dir() else { return };
    let (mut h, dir) = song();
    let bar = bar(&h);
    let c = wav(dir.path(), "Pad Swell.wav", 6.0, 110.0);
    h.state_mut().drop_audio(0, 1, 8 * bar, c);
    {
        let doc = h.state().doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        d.rename(deckard_doc::Target::Sound(0, 0), "Vocal").unwrap();
        d.rename(deckard_doc::Target::Sound(0, 1), "Pad").unwrap();
    }
    layout::style(&h.ctx);
    waveforms(&mut h);
    h.render().unwrap().save(out.join("song-regions.png")).unwrap();
}

/// A selection whose region is gone (undone) names nothing.
#[test]
fn a_stale_selection_names_nothing() {
    let (mut h, dir) = song();
    let c = wav(dir.path(), "c.wav", 1.0, 440.0);
    h.state_mut().drop_audio(0, 2, 0, c);
    assert_eq!(h.state().selected_region(), Some((0, 2, 0)));
    assert!(h.state().doc.as_ref().unwrap().borrow_mut().undo());
    assert_eq!(h.state().selected_region(), None);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).len(), 1, "nothing deleted");
}

/// The pattern editor's notes: one at the start of a new pattern on Sound 1.
fn a_note(h: &mut Harness<'static, App>) -> Note {
    use crate::layout::apply_acts;
    let n =
        Note { ratchet: Default::default(), expr: None, sound: 0, position: 0, length: PPQ, pitch: 60, velocity: 100, probability: 100 };
    let app = h.state_mut();
    apply_acts(app, vec![Act::NewPattern(0, 0)]);
    let pattern = app.editor_pattern();
    apply_acts(app, vec![Act::EditNotes { g: 0, p: pattern, label: "Note", remove: Vec::new(), add: vec![n] }]);
    h.run_steps(3);
    n
}

fn notes(h: &Harness<'static, App>) -> usize {
    let p = project_of(h);
    p.groups[0].patterns.iter().map(|x| x.notes.len()).sum()
}

/// Selecting notes after a region takes the keys from it: Delete removes the notes,
/// and again, nothing (the region isn't the user's selection any more).
#[test]
fn notes_selected_after_a_region_take_delete_from_it() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let n = a_note(&mut h);
    assert_eq!(notes(&h), 1);
    let at = on_row(&h, 0, bar + bar / 2);
    click(&mut h, at);
    assert_eq!(h.state().selected_region(), Some((0, 0, 0)));
    // The Pattern Editor selects the note.
    h.state_mut().selected = vec![n];
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(notes(&h), 0, "the note went");
    assert_eq!(regions(&h, 0, 0).len(), 1);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).len(), 1, "the region stays");
    assert_eq!(h.state().selected_region(), None);
}

/// A click in the Pattern Editor's grid, or a pattern clip made current, takes the
/// keys from the region too.
#[test]
fn the_pattern_editor_or_a_clip_takes_the_keys_from_a_region() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let at = on_row(&h, 0, bar + bar / 2);
    click(&mut h, at);
    assert_eq!(h.state().selected_region(), Some((0, 0, 0)));
    let grid: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("the grid");
    click(&mut h, grid.center());
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).len(), 1, "a click in the grid: the region stays");

    let at = on_row(&h, 0, bar + bar / 2);
    click(&mut h, at);
    assert_eq!(h.state().selected_region(), Some((0, 0, 0)));
    h.state_mut().create_empty_clip(12 * bar);
    h.run_steps(2);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::D);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(regions(&h, 0, 0).len(), 1, "a clip made current: the region stays, not copied");
    assert_eq!(h.state().selected_region(), None);
}

/// An edge drag whose region stops being drawn before the release (its Group closed)
/// does nothing, then or when it's drawn again.
#[test]
fn a_drag_whose_region_goes_out_of_sight_does_nothing() {
    let (mut h, _dir) = song();
    let bar = bar(&h);
    let before = project_of(&h);
    let from = on_row(&h, 0, 3 * bar);
    let to = on_row(&h, 0, 2 * bar);
    h.hover_at(from);
    h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE });
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    h.state_mut().toggle_group_open(0);
    h.run_steps(2);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    h.state_mut().toggle_group_open(0);
    h.run_steps(3);
    assert_eq!(regions(&h, 0, 0), before.groups[0].sounds[0].regions, "no trim");
    assert_eq!(h.state().doc.as_ref().unwrap().borrow().undo_label(), Some("t"), "no step");
}

/// Finder files dropped at `at`.
fn drop_files(h: &mut Harness<'static, App>, at: Pos2, files: &[PathBuf]) {
    h.hover_at(at);
    h.input_mut().hovered_files = files.iter().map(|f| egui::HoveredFile { path: Some(f.clone()), ..Default::default() }).collect();
    h.step();
    h.input_mut().hovered_files.clear();
    h.input_mut().dropped_files = files.iter().map(|f| std::sync::Arc::new(Dropped(f.clone())) as egui::DroppedFileHandle).collect();
    h.step();
    h.input_mut().dropped_files.clear();
    h.run_steps(3);
}

/// File ▸ New, then Group A opened: its first Sound has a row to drop onto, and once it
/// has a clip the next Sound has one.
#[test]
fn a_new_projects_open_group_has_a_row_to_drop_onto() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = blank_harness(true);
    let bar = bar(&h);
    h.state_mut().toggle_group_open(0);
    h.run_steps(3);
    assert!(noted(&h, "sound row 0 0").is_some(), "Sound 1's row");
    assert!(noted(&h, "sound row 0 1").is_none(), "no more");

    let a = wav(dir.path(), "a.wav", 1.0, 440.0);
    let at = on_row(&h, 0, bar);
    drop_files(&mut h, at, &[a]);
    assert_eq!(regions(&h, 0, 0).iter().map(|r| r.position).collect::<Vec<_>>(), vec![bar]);
    assert!(noted(&h, "sound row 0 1").is_some(), "now Sound 2's row");
    assert!(noted(&h, "sound row 0 2").is_none());
}

/// A sample from the Browser's results, dropped on a Sound's row, becomes a clip there; a
/// result that isn't a sample (a Group, say) isn't taken.
#[test]
fn a_browser_result_dropped_on_a_row_becomes_a_region() {
    let (mut h, dir) = song();
    let bar = bar(&h);
    let f = wav(dir.path(), "f.wav", 1.0, 440.0);
    let item = deckard_library::Item { kind: deckard_library::Kind::OneShot, name: "f".into(), path: f.clone(), ..Default::default() };
    h.state_mut().browser.results = deckard_library::BrowserResults { items: vec![item.clone()].into(), ..Default::default() }.into();
    let at = on_row(&h, 1, 10 * bar);
    egui::DragAndDrop::set_payload(&h.ctx, layout::browser::Dragged(0));
    h.hover_at(at);
    h.step();
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    let v = regions(&h, 0, 1);
    assert_eq!(v.iter().map(|r| r.position).collect::<Vec<_>>(), vec![5 * bar, 10 * bar], "{}", h.state().status);
    assert_eq!(v[1].frames, RATE as u64);

    // Not a sample: no clip, and the payload is left for whatever else takes it.
    let group = deckard_library::Item { kind: deckard_library::Kind::Group, ..item };
    h.state_mut().browser.results = deckard_library::BrowserResults { items: vec![group].into(), ..Default::default() }.into();
    let at = on_row(&h, 1, 12 * bar);
    egui::DragAndDrop::set_payload(&h.ctx, layout::browser::Dragged(0));
    h.hover_at(at);
    h.step();
    assert!(egui::DragAndDrop::has_payload_of_type::<layout::browser::Dragged>(&h.ctx), "not taken while over the row");
    h.event(Event::PointerButton { pos: at, button: PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE });
    h.run_steps(3);
    assert_eq!(regions(&h, 0, 1).len(), 2);
}

/// Several files dropped from the desktop: the first becomes a clip, and the status line
/// says so.
#[test]
fn several_dropped_files_place_the_first_and_say_so() {
    let (mut h, dir) = song();
    let bar = bar(&h);
    let files: Vec<PathBuf> = (0..3).map(|k| wav(dir.path(), &format!("m{k}.wav"), 1.0, 440.0)).collect();
    let at = on_row(&h, 0, 8 * bar);
    drop_files(&mut h, at, &files);
    let v = regions(&h, 0, 0);
    assert_eq!(v.len(), 2, "{v:?}");
    assert!(v[1].path.ends_with("m0.wav"), "{}", v[1].path);
    assert_eq!(h.state().status, "Placed the first of 3 files");

    // One file: nothing said about it.
    h.state_mut().status.clear();
    let at = on_row(&h, 1, 8 * bar);
    drop_files(&mut h, at, &files[1..2]);
    assert_eq!(regions(&h, 0, 1).len(), 2);
    assert!(!h.state().status.contains("first of"), "{}", h.state().status);
}
