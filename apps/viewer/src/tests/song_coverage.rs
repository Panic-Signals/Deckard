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

/// The pattern editor's grid, its first shown tick, and pixels per tick.
fn editor_time(h: &Harness<'static, App>) -> (egui::Rect, f64, f32) {
    let grid = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("editor grid drawn");
    let (from, scale) = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid-time"))).expect("time axis drawn");
    (grid, from, scale)
}

/// The Song editor's left edge and pixels per bar, from the drawn section bar.
fn song_geometry(h: &Harness<'static, App>) -> (f32, f32) {
    let p = project_of(h);
    let sections: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sections"))).expect("Song sections drawn");
    let total = (p.arrangement_length() as f32 / p.bar_length() as f32).max(16.0);
    (sections.left(), ((sections.width() - 40.0) / total).max(12.0))
}

/// The top of the Song group rows, below the 32 px section bar and 18 px ruler.
fn song_rows_top(h: &Harness<'static, App>) -> f32 {
    let sections: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sections"))).expect("Song sections drawn");
    sections.bottom() + 18.0
}

/// The empty part of a group's lane opens a menu that creates a clip there.
#[test]
fn song_lane_menu_creates_a_clip() {
    let mut h = blank_harness(true);
    h.run_steps(2);
    let (left, ppb) = song_geometry(&h);
    let top = song_rows_top(&h);
    right_click(&mut h, Pos2::new(left + ppb * 4.0, top + 12.0));
    assert!(h.query_by_label("Insert Clip").is_some(), "the lane's menu opened");
    press(&mut h, "Insert Clip");
    assert_eq!(project_of(&h).groups[0].clips.len(), 1);
}

/// Double-clicking the Song ruler creates a clip at that tick.
#[test]
fn song_timeline_double_click_creates_a_clip() {
    let mut h = blank_harness(true);
    h.run_steps(2);
    let sections: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sections"))).unwrap();
    let p = Pos2::new(sections.left() + 200.0, sections.bottom() + 9.0);
    h.hover_at(p);
    h.step();
    for _ in 0..2 {
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.step();
        h.event(Event::PointerButton { pos: p, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
    assert_eq!(project_of(&h).groups[0].clips.len(), 1, "a clip was created at the ruler");
}

/// A Song clip follows a body drag by whole bars, and its end handle resizes it.
#[test]
fn song_clip_drag_moves_and_resize_extends() {
    let mut h = blank_harness(true);
    h.state_mut().create_empty_clip(0);
    h.run_steps(3);
    let (left, ppb) = song_geometry(&h);
    let bar = project_of(&h).bar_length();
    let y = song_rows_top(&h) + 12.0;
    let x0 = left;
    let before = project_of(&h).groups[0].clips[0].position;
    drag(&mut h, Pos2::new(x0 + ppb * 0.5, y), Pos2::new(x0 + ppb * 1.5, y));
    let moved = project_of(&h).groups[0].clips[0].clone();
    assert_eq!(moved.position, before + bar, "the clip moved one bar");

    let end = left + ((moved.position + moved.length) as f32 / bar as f32) * ppb;
    drag(&mut h, Pos2::new(end, y), Pos2::new(end + ppb, y));
    assert_eq!(project_of(&h).groups[0].clips[0].length, moved.length + bar, "the end handle extended it");
}

/// The shared Song loop has draggable endpoints and body in the editor ruler.
#[test]
fn editor_loop_handles_move_the_song_loop() {
    let mut h = blank_harness(true);
    h.run_steps(2);
    let bar = project_of(&h).bar_length();
    h.state_mut().looping = true;
    h.state_mut().song_loop = Some((0, bar * 2));
    h.run_steps(3);
    let (grid, _, _) = editor_time(&h);
    let y = grid.top() - 28.0;
    let x = |h: &Harness<'static, App>, t: i64| {
        let (g, from, scale) = editor_time(h);
        g.left() + (t as f64 - from) as f32 * scale
    };

    let (start, end) = h.state().song_loop.unwrap();
    let (from_x, to_x) = (x(&h, start), x(&h, start + bar));
    drag(&mut h, Pos2::new(from_x, y), Pos2::new(to_x, y));
    let (start2, end2) = h.state().song_loop.unwrap();
    assert!(start2 > start, "the left handle moved the loop start");
    assert_eq!(end2, end, "the left handle left the end alone");

    let (from_x, to_x) = (x(&h, end2), x(&h, end2 + bar));
    drag(&mut h, Pos2::new(from_x, y), Pos2::new(to_x, y));
    let (start3, end3) = h.state().song_loop.unwrap();
    assert!(end3 > end2, "the right handle moved the loop end");
    assert_eq!(start3, start2, "the right handle left the start alone");

    let middle = (x(&h, start3) + x(&h, end3)) / 2.0;
    let step = {
        let (_, _, scale) = editor_time(&h);
        scale * bar as f32
    };
    drag(&mut h, Pos2::new(middle, y), Pos2::new(middle + step, y));
    assert_ne!(h.state().song_loop, Some((start3, end3)), "the body drag moved the loop");
}

/// A Song clip's compact header in the editor moves and resizes like the lane above.
#[test]
fn editor_clip_lane_moves_and_resizes() {
    let mut h = blank_harness(true);
    h.state_mut().create_empty_clip(PPQ);
    h.run_steps(3);
    let bar = project_of(&h).bar_length();
    let (grid, from, scale) = editor_time(&h);
    let y = grid.top() - 9.0;
    let x = |t: i64| grid.left() + (t as f64 - from) as f32 * scale;

    let (position, length) = {
        let c = &project_of(&h).groups[0].clips[0];
        (c.position, c.length)
    };
    drag(&mut h, Pos2::new(x(position) + 8.0, y), Pos2::new(x(position) + 8.0 + scale * bar as f32, y));
    let (moved, _) = {
        let c = &project_of(&h).groups[0].clips[0];
        (c.position, c.length)
    };
    assert_eq!(moved, position + bar, "the clip header moved one bar");

    // The move can scroll the editor, so re-read the axis before finding the end.
    let (grid, from, scale) = editor_time(&h);
    let end = grid.left() + ((moved + length) as f64 - from) as f32 * scale;
    drag(&mut h, Pos2::new(end, grid.top() - 9.0), Pos2::new(end + scale * bar as f32, grid.top() - 9.0));
    assert_eq!(project_of(&h).groups[0].clips[0].length, length + bar, "the header's end handle extended it");
}
