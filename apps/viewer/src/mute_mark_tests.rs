//! The mark on a muted sound's pad and a muted group's tile (`layout/mute_mark.rs`).

use crate::App;
use crate::tests::blank_harness;
use deckard_doc::Target;
use eframe::egui::{Event, PointerButton, Pos2, Rect};
use egui_kittest::Harness;

type H = Harness<'static, App>;

fn noted(h: &H, name: &str) -> Option<Rect> {
    h.ctx.data(|d| d.get_temp(crate::layout::header_rect(name)))
}

/// The mark `name`, as the next frames draw it (the note is forgotten first: it stays
/// in egui's memory from the frame that drew it).
fn marked(h: &mut H, name: &str) -> Option<Rect> {
    h.ctx.data_mut(|d| d.remove::<Rect>(crate::layout::header_rect(name)));
    h.run_steps(2);
    noted(h, name)
}

fn mute(h: &mut H, target: Target, on: bool) {
    h.state().doc.as_ref().unwrap().borrow_mut().set_mute(target, on).unwrap();
    h.run_steps(3);
}

/// The pattern editor's Pad view, on a new project whose first two sounds have names.
fn pads() -> H {
    let mut h = blank_harness(false);
    h.state_mut().piano_roll = false;
    {
        let doc = h.state().doc.clone().unwrap();
        let mut doc = doc.borrow_mut();
        doc.add_pattern(0, 0, "Pattern 1").unwrap();
        doc.rename(Target::Sound(0, 0), "Kick").unwrap();
        doc.rename(Target::Sound(0, 1), "Snare").unwrap();
    }
    h.state_mut().settings.pad_view = true;
    h.run_steps(3);
    h
}

#[test]
fn a_muted_sound_s_pad_is_marked_and_the_others_are_not() {
    let mut h = pads();
    assert!(noted(&h, "pad 1").is_some(), "the Pad view is drawn");
    assert!(marked(&mut h, "muted pad 1").is_none(), "not muted: no mark");
    mute(&mut h, Target::Sound(0, 0), true);
    assert_eq!(marked(&mut h, "muted pad 1"), noted(&h, "pad 1"), "muted: marked, over the whole pad");
    assert!(marked(&mut h, "muted pad 2").is_none(), "only the muted one");
    mute(&mut h, Target::Sound(0, 0), false);
    assert!(marked(&mut h, "muted pad 1").is_none(), "unmuted again: gone");
}

#[test]
fn a_muted_pad_still_takes_its_click() {
    let mut h = pads();
    mute(&mut h, Target::Sound(0, 1), true);
    let pos: Pos2 = noted(&h, "pad 2").unwrap().center();
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(2);
    assert!(h.state().is_sound_selected(0, 1), "the click selects it, mark or not");
}

#[test]
fn a_muted_group_s_tile_is_marked_and_the_others_are_not() {
    let mut h = blank_harness(false);
    h.state().doc.as_ref().unwrap().borrow_mut().add_group().unwrap();
    h.run_steps(3);
    assert!(noted(&h, "group tile 1").is_some(), "the tiles are drawn");
    assert!(marked(&mut h, "muted group tile 1").is_none(), "not muted: no mark");
    mute(&mut h, Target::Group(1), true);
    assert_eq!(marked(&mut h, "muted group tile 1"), noted(&h, "group tile 1"), "muted: marked, over the tile");
    assert!(marked(&mut h, "muted group tile 0").is_none(), "only the muted one");
}

/// A picture of the marks, to look at: a muted pad and a muted group
/// (`DECKARD_PICTURE=mute.png cargo test -p deckard -- --ignored mute_mark_picture`).
#[test]
#[ignore = "writes a picture to look at"]
fn mute_mark_picture() {
    let mut h = pads();
    h.state_mut().show_controller = false;
    h.state().doc.as_ref().unwrap().borrow_mut().add_group().unwrap();
    mute(&mut h, Target::Sound(0, 1), true);
    mute(&mut h, Target::Group(1), true);
    h.run_steps(3);
    let out = std::env::var("DECKARD_PICTURE").unwrap_or_else(|_| "mute.png".into());
    h.render().unwrap().save(out).unwrap();
}
