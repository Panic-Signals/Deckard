//! Scale Lock (`scale_lock.rs`): with Fold to Scale on, the controller's PITCH knob and
//! Keyboard mode's transpose move notes along the scale.

use crate::scale_lock::along;
use deckard_lua_host::api::scales::in_scale;
use deckard_model::Note;
use deckard_surface::Action as A;

/// C Major: (root, bank, scale in it).
const MAJOR: (i64, i64, i64) = (60, 0, 1);

fn c_major(p: i64) -> bool {
    in_scale(0, 1, 60, p)
}

fn note(position: i64, pitch: i64) -> Note {
    Note { ratchet: Default::default(), expr: None, sound: 0, position, length: 240, pitch, velocity: 100, probability: 100 }
}

/// A new project whose focused pattern has these notes, all selected, in C Major.
fn app(notes: &[Note], fold: bool) -> crate::App {
    let mut app = crate::App { grid: 240, ..Default::default() };
    app.new_project();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_pattern(0, 0, "Pattern 1").unwrap();
    doc.borrow_mut().assign_pattern(0, 0, Some(0)).unwrap();
    doc.borrow_mut().set_pattern_length(0, 0, 3840).unwrap();
    doc.borrow_mut().edit_notes("t", 0, 0, &[], notes).unwrap();
    (app.group, app.pattern, app.scene) = (0, 0, 0);
    app.scale = MAJOR;
    app.settings.scale_fold = fold;
    app.surface_act(A::Events("select_sound", 0));
    app
}

fn pitches(app: &crate::App) -> Vec<i64> {
    let mut n = app.doc.as_ref().unwrap().borrow().project().groups[0].patterns[0].notes.clone();
    n.sort_by_key(|n| n.position);
    n.iter().map(|n| n.pitch).collect()
}

#[test]
fn a_step_of_the_scale() {
    // E up to F (a semitone), F up to G (two), C down to B.
    assert_eq!((along(c_major, 64, 1), along(c_major, 65, 1), along(c_major, 60, -1)), (65, 67, 59));
    // Three steps up from C: F.
    assert_eq!(along(c_major, 60, 3), 65);
    // Outside the scale, the nearest of it that way first: C# up to D, down to C.
    assert_eq!((along(c_major, 61, 1), along(c_major, 61, -1)), (62, 60));
    // It stops at the scale's last pitch in range (127 is G, C Major's highest).
    assert_eq!((along(c_major, 127, 1), along(c_major, 126, 2), along(c_major, 0, -1)), (127, 127, 0));
}

#[test]
fn folded_the_pitch_knob_moves_each_note_a_step_of_the_scale() {
    // C, E and G up a step: D, F and A (each by its own interval).
    let mut app = app(&[note(0, 60), note(240, 64), note(480, 67)], true);
    app.surface_act(A::Events("pitch", 1));
    assert_eq!(pitches(&app), [62, 65, 69]);
    app.surface_act(A::Events("pitch", -2));
    assert_eq!(pitches(&app), [59, 62, 65], "two steps down: B, D, F");
}

#[test]
fn folded_keyboard_transpose_moves_along_the_scale_and_shift_by_octaves() {
    let mut app = app(&[note(0, 60), note(240, 64)], true);
    app.surface_act(A::Events("select_none", 0));
    app.surface_act(A::Events("transpose_scale", 1));
    assert_eq!(pitches(&app), [62, 65]);
    app.surface_act(A::Events("transpose_scale", -12));
    assert_eq!(pitches(&app), [50, 53], "an octave is twelve semitones");
    // The SEMITONE shortcuts (SHIFT + pads, the Mikro's and the JAM's) stay chromatic.
    app.surface_act(A::Events("transpose", 1));
    assert_eq!(pitches(&app), [51, 54]);
}

#[test]
fn unfolded_or_chromatic_pitch_moves_by_semitones() {
    let mut app = app(&[note(0, 60), note(240, 64)], false);
    app.surface_act(A::Events("pitch", 1));
    assert_eq!(pitches(&app), [61, 65], "Fold to Scale off");

    let mut app = self::app(&[note(0, 60), note(240, 64)], true);
    app.scale = (60, 0, 0);
    app.surface_act(A::Events("pitch", 1));
    assert_eq!(pitches(&app), [61, 65], "the chromatic scale");
}
