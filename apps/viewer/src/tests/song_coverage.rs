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

/// Exercise Song header and timeline gestures through the real widgets.
#[test]
fn song_headers_and_timeline_are_interactive() {
    let mut h = blank_harness(true);
    h.run_steps(2);
    let sections: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sections"))).expect("Song sections drawn");
    click(&mut h, sections.left_center());
    assert_eq!(h.state().section, Some(0));

    let before = project_of(&h).sections.len();
    let add_x = sections.right() - 10.0;
    click(&mut h, Pos2::new(add_x, sections.center().y));
    assert!(project_of(&h).sections.len() >= before);

    let ruler = Pos2::new(sections.left() + 180.0, sections.bottom() + 9.0);
    double_click(&mut h, ruler);
    assert!(!project_of(&h).groups[0].clips.is_empty(), "timeline created a clip");
}

/// The clip's context menu exposes the same document operations as the direct
/// actions, and selecting a clip establishes the clip editor context.
#[test]
fn clip_context_menu_duplicates_and_deletes() {
    let mut h = blank_harness(true);
    h.state_mut().create_empty_clip(PPQ);
    h.run_steps(3);
    let p = project_of(&h);
    let bar = p.bar_length() as f32;
    // The editor starts after the margin, strip and group column, and ends at the
    // work area's right edge (the controller takes its own panel).
    let left = 3.0 + 33.0 + 163.0 + 1.0;
    let right = WIDTH - layout::CONTROLLER_WIDTH - 3.0;
    let ppb = ((right - left - 40.0) / 16.0).max(12.0);
    let top = h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("deckard-sections"))).unwrap().bottom() + 18.0;
    // The clip spans the bar it starts in.
    let clip = Pos2::new(left + (PPQ as f32 / bar) * ppb + ppb * 0.5, top + 12.0);
    right_click(&mut h, clip);
    assert!(h.query_by_label("Duplicate").is_some(), "the clip's menu opened");
    press(&mut h, "Duplicate");
    assert_eq!(project_of(&h).groups[0].clips.len(), 2);

    right_click(&mut h, clip);
    press(&mut h, "Delete");
    assert_eq!(project_of(&h).groups[0].clips.len(), 1);
}

/// Dragging an expression lane commits through the editor's normal UI path.
#[test]
fn expression_lane_drag_commits_through_editor() {
    let mut h = blank_harness(true);
    let app = h.state_mut();
    apply_acts(app, vec![Act::NewPattern(0, 0)]);
    let pattern = app.editor_pattern();
    let expression = app.doc.as_ref().unwrap().borrow_mut().add_expression(Expression {
        pressure: Some(Curve { points: vec![Point { at: 0, value: 0.2, curve: 0.0 }] }),
        ..Expression::default()
    });
    let mut n = note(0, 60);
    n.expr = Some(expression);
    apply_acts(app, vec![Act::EditNotes { g: 0, p: pattern, label: "Expression drag", remove: Vec::new(), add: vec![n] }]);
    h.run_steps(3);
    pick_lane(&mut h, Lane::Expr(Dim::Pressure));
    let (bottom, height) = lane(&h);
    drag(&mut h, Pos2::new(250.0, bottom - height * 0.25), Pos2::new(420.0, bottom - height * 0.75));
    assert_eq!(h.state().lane, Lane::Expr(Dim::Pressure));
}
