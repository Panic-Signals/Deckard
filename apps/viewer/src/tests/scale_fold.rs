//! The piano roll's Fold to Scale (`layout/scale_fold.rs`).

use super::*;
use deckard_lua_host::api::scales::in_scale;
use layout::scale_fold::Rows;

/// C Major: (root, bank, scale in it).
const MAJOR: (i64, i64, i64) = (60, 0, 1);

#[test]
fn unfolded_rows_are_every_pitch_from_the_top() {
    let rows = Rows::new(false, MAJOR, [61]);
    assert_eq!(rows.len(), 128);
    assert_eq!((rows.pitch(0), rows.pitch(127), rows.pitch(128), rows.pitch(-1)), (Some(127), Some(0), None, None));
    assert_eq!((rows.row(60), rows.near(60)), (Some(67), 67));
    assert_eq!((rows.moved(60, 1), rows.moved(60, -2), rows.moved(0, 1)), (Some(59), Some(62), None));
    assert!(rows.octave_base(127 - 60) && !rows.octave_base(127 - 61), "C is each octave's lowest key");
}

#[test]
fn folded_rows_are_the_scale_and_the_pitches_in_use() {
    let rows = Rows::new(true, MAJOR, []);
    assert_eq!(rows.len(), 75, "seven notes an octave");
    assert!((0..75).all(|r| in_scale(0, 1, 60, rows.pitch(r).unwrap())));
    assert_eq!((rows.row(61), rows.row(60).map(|r| rows.near(61) == r)), (None, Some(true)), "C# is hidden; a view of it centres on C");
    // A step along the scale, not a semitone: E up to F, and E down to D.
    assert_eq!((rows.moved(64, -1), rows.moved(64, 1)), (Some(65), Some(62)));
    // A note outside the scale keeps its row.
    let used = Rows::new(true, MAJOR, [61, 200]);
    assert_eq!((used.len(), used.moved(61, 1), used.moved(61, -1)), (76, Some(60), Some(62)));
    // An octave's lowest row is whichever the scale has there (D's Major has no C).
    let d = Rows::new(true, (62, 0, 1), []);
    let base = (0..d.len()).filter(|&r| d.octave_base(r)).map(|r| d.pitch(r as i64).unwrap().rem_euclid(12)).max();
    assert_eq!(base, Some(1), "C#");
    // Chromatic: nothing to fold.
    assert_eq!(Rows::new(true, (60, 0, 0), []).len(), 128);
}

/// Folded, the editor's rows are the scale's: a click adds a note of the scale, and a
/// note dragged up a row goes up a step of it.
#[test]
fn a_folded_piano_roll_adds_and_moves_notes_along_the_scale() {
    let mut h = blank_harness(false);
    a_pattern(&mut h);
    h.state_mut().piano_roll = true;
    h.state_mut().scale = MAJOR;
    h.state_mut().mouse = layout::MouseMode::Draw;
    layout::apply_acts(h.state_mut(), vec![layout::Act::ScaleFold(true)]);
    assert!(h.state().settings.scale_fold);
    h.run_steps(3);
    let grid: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("grid drawn");
    let key = egui::Id::new(("piano-fold-zoom", h.state().group, h.state().sound));
    let (first, count) = h.ctx.data(|d| d.get_temp::<(f32, f32)>(key)).expect("folded rows shown");
    assert!(first + count <= 75.0, "only the scale's rows: {first} {count}");
    let rows = Rows::new(true, MAJOR, []);
    let row_h = grid.height() / count;
    // The middle of the fourth row drawn whole.
    let row = first.ceil() as i64 + 3;
    let at = Pos2::new(grid.left() + 10.0, grid.top() + (row as f32 - first + 0.5) * row_h);
    click(&mut h, at);
    let pitch = rows.pitch(row).unwrap();
    assert_eq!(notes_of(&h).iter().map(|n| n.pitch).collect::<Vec<_>>(), [pitch], "the row's pitch");
    assert!(in_scale(0, 1, 60, pitch));
    h.state_mut().mouse = layout::MouseMode::Select;
    h.run_steps(2);
    drag(&mut h, at, at - egui::vec2(0.0, row_h));
    let up = rows.pitch(row - 1).unwrap();
    assert_eq!(notes_of(&h).iter().map(|n| n.pitch).collect::<Vec<_>>(), [up], "up a step of the scale");
    // Unfolded, the same rows are semitones again, and the view is the unfolded one.
    layout::apply_acts(h.state_mut(), vec![layout::Act::ScaleFold(false)]);
    h.run_steps(3);
    let unfolded = egui::Id::new(("piano-zoom", h.state().group, h.state().sound));
    assert!(h.ctx.data(|d| d.get_temp::<(f32, f32)>(unfolded)).is_some());
}

/// Fold to Scale is off unless switched on, and kept.
#[test]
fn fold_to_scale_is_off_unless_switched_on() {
    let mut s = settings::Settings::default();
    assert!(!s.scale_fold && !settings::Settings::parse("").scale_fold, "a settings file from before");
    s.scale_fold = true;
    assert!(settings::Settings::parse(&s.to_text()).scale_fold);
}

#[test]
fn drag_preview_tracks_the_grabbed_note_and_respects_selection_limits() {
    let rows = Rows::new(true, MAJOR, []);
    let notes = [Note { pitch: 60, ..Default::default() }, Note { pitch: 64, ..Default::default() }];
    assert_eq!(rows.selection_pitch(&notes, 60, -1), 62);
    assert_eq!(rows.selection_pitch(&notes, 64, -1), 65);
    let top = [notes[0], Note { pitch: 127, ..Default::default() }];
    assert_eq!(rows.selection_pitch(&top, 60, -1), 60);
}
