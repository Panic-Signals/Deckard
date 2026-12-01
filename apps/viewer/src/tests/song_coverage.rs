//! Headless rendering of the Song/editor states added with the clip workflow.

use super::*;
use crate::layout::{Act, Lane, apply_acts};
use deckard_model::{Curve, Dim, Expression, Note, PPQ, Point};

fn note(position: i64, pitch: i64) -> Note {
    Note { ratchet: Default::default(), expr: None, sound: 0, position, length: PPQ, pitch, velocity: 100, probability: 100 }
}

/// Render the empty Song canvas as well as a populated one. This covers the
/// creation targets and the clip-lane widgets without requiring a project file.
#[test]
fn song_view_renders_empty_and_populated_clip_lanes() {
    let mut h = blank_harness(true);
    h.run_steps(2);
    h.state_mut().create_empty_clip(PPQ);
    h.state_mut().clip = Some((0, 0));
    h.run_steps(3);

    let app = h.state_mut();
    app.song_loop = Some((0, 8 * PPQ));
    app.looping = true;
    app.settings.song_panel_h = Some(300.0);
    h.run_steps(3);
    assert_eq!(h.state().clip, Some((0, 0)));
}

/// The Ideas arranger and Song arranger share the frame but take different
/// rendering paths. Render both, including the mixer and LFO replacements.
#[test]
fn frame_renders_ideas_mixer_and_lfo_views() {
    let mut h = blank_harness(false);
    h.run_steps(2);
    h.state_mut().song_view = true;
    h.run_steps(2);
    h.state_mut().mixer = true;
    h.run_steps(2);
    h.state_mut().mixer = false;
    h.state_mut().lfos = true;
    h.run_steps(2);
    assert!(h.state().lfos);
}

/// Render the note editor with a real note and expression lane so the editor,
/// lane list, curve drawing, and clip-local pattern selection all execute.
#[test]
fn clip_editor_renders_note_and_expression_lane() {
    let mut h = blank_harness(true);
    let app = h.state_mut();
    apply_acts(app, vec![Act::NewPattern(0, 0)]);
    let pattern = app.editor_pattern();
    let expression = app.doc.as_ref().unwrap().borrow_mut().add_expression(Expression {
        pressure: Some(Curve { points: vec![Point { at: 0, value: 0.5, curve: 0.0 }] }),
        ..Expression::default()
    });
    let mut n = note(0, 60);
    n.expr = Some(expression);
    apply_acts(app, vec![Act::EditNotes { g: 0, p: pattern, label: "Expression test", remove: Vec::new(), add: vec![n] }]);
    app.lane = Lane::Expr(Dim::Pressure);
    h.run_steps(4);
    assert_eq!(h.state().lane, Lane::Expr(Dim::Pressure));
}
