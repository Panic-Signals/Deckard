//! A scene pattern's length only grows for new notes that start past its end, never for
//! edits of its notes (the MK3's 4-D encoder nudging one right grew it).

use crate::layout::{self, Act};
use crate::note_growth::grown_length;
use deckard_model::Note;

const BAR: i64 = 3840;

fn note(position: i64, length: i64) -> Note {
    Note { ratchet: Default::default(), expr: None, sound: 0, position, length, pitch: 60, velocity: 100, probability: 100 }
}

#[test]
fn notes_inside_the_pattern_never_grow_it() {
    // A bar and two beats: a note in the second bar was rounded up to two bars.
    assert_eq!(grown_length(0, BAR + BAR / 2, &[note(BAR + 240, 240)], BAR), None);
    // Shorter than the default length (a bar).
    assert_eq!(grown_length(0, BAR / 2, &[note(480, 240)], BAR), None);
    // A tail hanging over the end rings across the loop.
    assert_eq!(grown_length(0, BAR, &[note(BAR - 240, BAR)], BAR), None);
    // Notes are counted from the pattern's start, its end is start + length.
    assert_eq!(grown_length(2 * BAR, BAR, &[note(2 * BAR + 960, 240)], BAR), None);
}

#[test]
fn a_note_past_the_end_grows_it_by_whole_bars_from_its_start() {
    assert_eq!(grown_length(0, BAR, &[note(BAR, 240)], BAR), Some(2 * BAR));
    assert_eq!(grown_length(0, BAR + BAR / 2, &[note(BAR + BAR / 2, 240)], BAR), Some(2 * BAR));
    assert_eq!(grown_length(BAR, BAR, &[note(2 * BAR + 10, 240)], BAR), Some(2 * BAR));
    assert_eq!(grown_length(0, BAR, &[], BAR), None);
}

fn app_with(length: i64, start: i64, notes: &[Note]) -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    // (Drawing makes the pattern; its span is set after.)
    layout::apply_acts(&mut app, vec![Act::EditNotes { g: 0, p: 0, label: "Draw Notes", remove: Vec::new(), add: notes.to_vec() }]);
    app.doc.as_ref().unwrap().borrow_mut().set_pattern_span(0, 0, start, length).unwrap();
    app
}

fn pattern(app: &crate::App) -> (i64, Vec<Note>) {
    let d = app.doc.as_ref().unwrap().borrow();
    let p = &d.project().groups[0].patterns[0];
    (p.length, p.notes.clone())
}

#[test]
fn nudging_a_note_right_keeps_the_pattern_length() {
    for (length, start) in [(BAR + BAR / 2, 0), (BAR / 2, 0), (BAR, 2 * BAR)] {
        let n = note(start + 240, 240);
        let mut app = app_with(length, start, &[n]);
        assert_eq!(pattern(&app), (length, vec![n]));
        app.surface_act(deckard_surface::Action::Events("select_all", 0));
        for _ in 0..3 {
            app.surface_act(deckard_surface::Action::Events("nudge_shown", 1));
        }
        let (after, notes) = pattern(&app);
        assert_ne!(notes, [n], "the note moved");
        assert_eq!(after, length, "length {length} from {start}: nudging must not grow it");
    }
}

#[test]
fn editing_notes_never_changes_the_length_only_new_notes_grow_it() {
    let n = note(240, 240);
    let mut app = app_with(BAR, 0, &[n]);
    // Moved past the end (a mouse drag): an edit, so the length stays.
    let moved = note(BAR * 2, 240);
    layout::apply_acts(&mut app, vec![Act::EditNotes { g: 0, p: 0, label: "Move Notes", remove: vec![n], add: vec![moved] }]);
    assert_eq!(pattern(&app), (BAR, vec![moved]));
    // Lengthened from the knobs.
    app.surface_act(deckard_surface::Action::Events("select_all", 0));
    app.surface_act(deckard_surface::Action::Events("length", 8));
    assert_eq!(pattern(&app).0, BAR);
    // A new note drawn past the end grows it.
    let drawn = note(BAR + 480, 240);
    layout::apply_acts(&mut app, vec![Act::EditNotes { g: 0, p: 0, label: "Draw Notes", remove: Vec::new(), add: vec![drawn] }]);
    assert_eq!(pattern(&app).0, 2 * BAR);
}
