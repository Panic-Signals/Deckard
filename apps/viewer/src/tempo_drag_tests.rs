//! Dragging the header's BPM: whole beats per minute, hundredths with Shift.

use eframe::egui::{Event, Modifiers, PointerButton, vec2};
use egui_kittest::Harness;

fn tempo(h: &Harness<'static, crate::App>) -> f64 {
    h.state().doc.as_ref().unwrap().borrow().project().tempo
}

fn set_tempo(h: &mut Harness<'static, crate::App>, bpm: f64) {
    let app = h.state_mut();
    crate::layout::apply_acts(app, vec![crate::layout::Act::SetTempo(bpm)]);
    h.run_steps(2);
}

/// Drag the BPM cell `up` points, a few points a frame as a hand does.
fn drag_bpm(h: &mut Harness<'static, crate::App>, up: f32) {
    let from = h.ctx.data(|d| d.get_temp::<eframe::egui::Rect>(crate::layout::header_rect("bpm"))).expect("bpm drawn").center();
    h.hover_at(from);
    h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    let frames = 20;
    for k in 1..=frames {
        h.event(Event::PointerMoved(from - vec2(0.0, up * k as f32 / frames as f32)));
        h.step();
    }
    let to = from - vec2(0.0, up);
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(3);
}

/// A drag moves the tempo by whole beats per minute, a slow one too.
#[test]
fn a_drag_changes_the_tempo_by_whole_bpm() {
    let Some(mut h) = crate::tests::harness(false, false) else { return };
    set_tempo(&mut h, 120.0);
    drag_bpm(&mut h, 30.0);
    let up = tempo(&h);
    assert!(up > 120.0, "dragged up: {up}");
    assert_eq!(up.fract(), 0.0, "a whole tempo: {up}");
    drag_bpm(&mut h, -50.0);
    let down = tempo(&h);
    assert!(down < up, "dragged down: {down}");
    assert_eq!(down.fract(), 0.0, "a whole tempo: {down}");
}

/// The hundredths a tempo has stay as they are under a drag.
#[test]
fn a_drag_keeps_the_tempos_decimals() {
    let Some(mut h) = crate::tests::harness(false, false) else { return };
    set_tempo(&mut h, 98.53);
    drag_bpm(&mut h, 30.0);
    let t = tempo(&h);
    assert!(t > 99.0, "dragged up: {t}");
    assert_eq!(((t * 100.0).round() as i64).rem_euclid(100), 53, "still .53: {t}");
}

/// With Shift the drag changes the hundredths.
#[test]
fn a_shift_drag_changes_the_tempo_by_hundredths() {
    let Some(mut h) = crate::tests::harness(false, false) else { return };
    set_tempo(&mut h, 120.0);
    h.event(Event::ModifiersChanged(Modifiers::SHIFT));
    drag_bpm(&mut h, 30.0);
    h.event(Event::ModifiersChanged(Default::default()));
    h.run_steps(2);
    let t = tempo(&h);
    assert!(t > 120.0 && t < 121.0, "a fine change: {t}");
}

/// The steps a drag makes of the points it has moved: one BPM every four points, the
/// rest carried to the next frame; with Shift a hundredth a point.
#[test]
fn the_points_dragged_become_steps() {
    use crate::tempo_drag::step;
    assert_eq!(step(120.0, 0.0, 1.5, false), (120.0, 1.5));
    assert_eq!(step(120.0, 1.5, 3.0, false), (121.0, 0.5));
    assert_eq!(step(120.5, 0.0, -9.0, false), (118.5, -1.0));
    assert_eq!(step(120.0, 0.0, 3.0, true), (120.03, 0.0));
}
