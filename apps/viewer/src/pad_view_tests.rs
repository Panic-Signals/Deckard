//! The pattern editor's Audition and Pad view (`pad_view.rs`, `layout/pad_view.rs`).

use crate::App;
use crate::pad_view::PadAct;
use crate::tests::blank_harness;
use eframe::egui::{self, Event, PointerButton, Pos2, Rect};
use egui_kittest::Harness;

type H = Harness<'static, App>;

/// A rect the layout noted by `name` (`layout::note_rect`).
fn noted(h: &H, name: &str) -> Option<Rect> {
    h.ctx.data(|d| d.get_temp(crate::layout::header_rect(name)))
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.hover_at(pos);
    h.step();
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
    h.run_steps(2);
}

fn click(h: &mut H, pos: Pos2) {
    button(h, pos, true);
    button(h, pos, false);
}

/// The pattern editor on a new project with a pattern, in the drum grid.
fn editor() -> H {
    let mut h = blank_harness(false);
    h.state_mut().piano_roll = false;
    h.state().doc.as_ref().unwrap().borrow_mut().add_pattern(0, 0, "Pattern 1").unwrap();
    h.run_steps(3);
    h
}

fn grid(h: &H) -> Rect {
    h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("grid drawn")
}

/// Whether a note can be held here: not on a machine with no audio output, where
/// there's nothing to tell from a press that holds none.
fn audio(h: &mut H) -> bool {
    h.state_mut().hold_pitch(0, 0, 60);
    let held = h.state().held.is_some();
    h.state_mut().release_held();
    held
}

/// What pressing at `pos` holds (let go again after).
fn press_holds(h: &mut H, pos: Pos2) -> Option<(usize, usize, i64)> {
    button(h, pos, true);
    let held = h.state().held;
    button(h, pos, false);
    held
}

/// The app with a new project.
fn app() -> App {
    let mut app = App::default();
    app.new_project();
    app
}

/// On Focus (On Trigger, Pinned) is one value: the Pad view sets what the controllers
/// read, and a controller's Focus knob sets what the Pad view shows.
#[test]
fn pinned_focus_is_one_value_for_the_window_and_the_controllers() {
    let mut app = app();
    assert!(!app.surface_view().focus_pinned, "On Trigger by default");
    app.pad_act(PadAct::FocusPinned(true));
    assert!(app.surface_view().focus_pinned, "the window's choice reaches the controller");
    app.surface_act(deckard_surface::Action::FocusPinned(false));
    assert!(!app.settings.focus_pinned, "the controller's knob reaches the window");
}

#[test]
fn the_speaker_button_switches_audition() {
    let mut h = editor();
    let at = noted(&h, "audition button").expect("the speaker button").center();
    click(&mut h, at);
    assert!(!h.state().settings.audition);
    click(&mut h, at);
    assert!(h.state().settings.audition);
}

/// A sound's row plays the sound at its base key while pressed, with Audition on;
/// with it off neither the row nor its number does.
#[test]
fn a_sound_plays_when_clicked_only_with_audition_on() {
    let mut h = editor();
    h.state().doc.as_ref().unwrap().borrow_mut().set("Base Key", deckard_doc::Target::Sound(0, 1), "base_key", mxprj::decode::Value::Int(62)).unwrap();
    let g = grid(&h);
    let (name, number) = (Pos2::new(g.left() - 80.0, g.top() + 36.0), Pos2::new(g.left() - 165.0, g.top() + 36.0));
    if audio(&mut h) {
        assert_eq!(press_holds(&mut h, name), Some((0, 1, 62)), "the sound, at its base key");
    }
    click(&mut h, name);
    assert_eq!(h.state().sound, 1, "and it's focused");
    h.state_mut().settings.audition = false;
    assert_eq!(press_holds(&mut h, name), None);
    assert_eq!(press_holds(&mut h, number), None, "nor its number");
}

#[test]
fn a_note_previews_only_with_audition_on() {
    let mut h = editor();
    h.state_mut().mouse = crate::layout::MouseMode::Draw;
    let g = grid(&h);
    let note = Pos2::new(g.left() + 10.0, g.top() + 12.0);
    if audio(&mut h) {
        assert_eq!(press_holds(&mut h, note), Some((0, 0, 60)));
    }
    h.state_mut().settings.audition = false;
    assert_eq!(press_holds(&mut h, Pos2::new(g.left() + 60.0, g.top() + 12.0)), None);
}

/// The piano roll's keys are an instrument, not a preview: they play with Audition off.
#[test]
fn the_piano_rolls_keys_play_with_audition_off() {
    let mut h = editor();
    h.state_mut().piano_roll = true;
    h.state_mut().settings.audition = false;
    h.run_steps(3);
    let g = grid(&h);
    if audio(&mut h) {
        assert!(press_holds(&mut h, Pos2::new(g.left() - 10.0, g.top() + 30.0)).is_some(), "a key plays");
    }
}

#[test]
fn the_buttons_work_with_no_project() {
    let mut h = editor();
    h.state_mut().doc = None;
    h.state_mut().pad_act(PadAct::Audition(false));
    h.state_mut().pad_act(PadAct::Open(true));
    h.run_steps(3);
    assert!(!h.state().settings.audition && h.state().settings.pad_view);
}
