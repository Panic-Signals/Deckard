//! Renaming the focused pattern, scene, group or sound on the controller: SHIFT on the
//! Pattern page, the Scene page or Pad mode shows RENAME, which types the name on the
//! naming page (as the Maschine+ renames a group or a sound).

use std::time::Instant;

use deckard_mk3::Event;

use crate::tests_support::view;
use crate::*;

fn press(s: &mut Surface, v: &View, name: &'static str) -> Vec<Action> {
    let now = Instant::now();
    let mut out = s.event(&Event::Button(name, true), v, now);
    out.extend(s.event(&Event::Button(name, false), v, now));
    out
}

fn hold(s: &mut Surface, v: &View, name: &'static str, down: bool) -> Vec<Action> {
    s.event(&Event::Button(name, down), v, Instant::now())
}

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

/// A pattern called "Beat" in the focused group, and two scenes.
fn project() -> View {
    let mut v = view();
    v.groups[0].patterns = vec![PatternView { name: "Beat".into(), color: 1, ..Default::default() }];
    v.scenes = ["Intro", "Verse"].iter().map(|n| SceneView { name: n.to_string(), ..Default::default() }).collect();
    v
}

/// SHIFT + display 2 on `page`'s held button opens the naming page.
fn rename_from(s: &mut Surface, v: &View, button: &'static str) {
    hold(s, v, button, true);
    hold(s, v, "BUTTON_SHIFT", true);
    assert!(shows(s, v, "RENAME"), "SHIFT shows RENAME: {:?}", s.screen_text(v));
    let other = if button == "BUTTON_PATTERN" { "CLIP" } else { "UNIQUE" };
    assert!(!shows(s, v, other), "RENAME takes {other}'s place: {:?}", s.screen_text(v));
    assert!(press(s, v, "BUTTON_SCREEN_2").is_empty(), "nothing renamed yet");
    hold(s, v, "BUTTON_SHIFT", false);
    hold(s, v, button, false);
    assert_eq!(s.page(), "name", "the naming page stays when {button} is let go");
}

/// Types " A" after the name there and saves it.
fn add_a(s: &mut Surface, v: &View) -> Vec<Action> {
    press(s, v, "BUTTON_SCREEN_5");
    press(s, v, "BUTTON_WHEEL");
    press(s, v, "BUTTON_SCREEN_8")
}

#[test]
fn shift_on_the_pattern_page_renames_the_focused_pattern() {
    let (mut s, v) = (Surface::new(), project());
    let before = s.page();
    rename_from(&mut s, &v, "BUTTON_PATTERN");
    assert!(shows(&s, &v, "Beat"), "its name to begin with: {:?}", s.screen_text(&v));
    assert_eq!(add_a(&mut s, &v), [Action::Rename(ColorOf::Pattern)]);
    assert_eq!(s.take_rename().as_deref(), Some("Beat A"));
    assert_eq!(s.take_rename(), None, "taken once");
    assert_eq!(s.page(), before, "back to the page under the Pattern page");
}

#[test]
fn shift_on_the_scene_page_renames_the_focused_scene() {
    let (mut s, v) = (Surface::new(), project());
    rename_from(&mut s, &v, "BUTTON_SCENE");
    assert!(shows(&s, &v, "Intro"), "{:?}", s.screen_text(&v));
    assert_eq!(add_a(&mut s, &v), [Action::Rename(ColorOf::Scene)]);
    assert_eq!(s.take_rename().as_deref(), Some("Intro A"));
}

#[test]
fn a_pinned_pattern_page_is_back_after_renaming() {
    let (mut s, v) = (Surface::new(), project());
    hold(&mut s, &v, "BUTTON_PATTERN", true);
    press(&mut s, &v, "BUTTON_SCREEN_1");
    hold(&mut s, &v, "BUTTON_PATTERN", false);
    assert_eq!(s.page(), "pattern", "pinned");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    press(&mut s, &v, "BUTTON_SCREEN_2");
    hold(&mut s, &v, "BUTTON_SHIFT", false);
    assert_eq!(s.page(), "name");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty(), "CANCEL renames nothing");
    assert_eq!(s.page(), "pattern");
    assert_eq!(s.take_rename(), None);
}

#[test]
fn shift_2_in_pad_mode_renames_the_focused_group() {
    let (mut s, v) = (Surface::new(), project());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    assert!(shows(&s, &v, "RENAME"), "{:?}", s.screen_text(&v));
    press(&mut s, &v, "BUTTON_SCREEN_2");
    hold(&mut s, &v, "BUTTON_SHIFT", false);
    assert!(shows(&s, &v, "Drums"), "{:?}", s.screen_text(&v));
    assert_eq!(add_a(&mut s, &v), [Action::Rename(ColorOf::Group)]);
    assert_eq!(s.take_rename().as_deref(), Some("Drums A"));
    assert_eq!(s.page(), "pad_mode");
}

#[test]
fn shift_5_in_pad_mode_renames_the_focused_sound() {
    let (mut s, v) = (Surface::new(), project());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_5").is_empty(), "not an octave down");
    hold(&mut s, &v, "BUTTON_SHIFT", false);
    assert!(shows(&s, &v, "Sound 1"), "{:?}", s.screen_text(&v));
    assert_eq!(add_a(&mut s, &v), [Action::Rename(ColorOf::Sound)]);
    assert_eq!(s.take_rename().as_deref(), Some("Sound 1 A"));
}

#[test]
fn an_empty_name_isnt_saved() {
    let (mut s, v) = (Surface::new(), project());
    rename_from(&mut s, &v, "BUTTON_SCENE");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    press(&mut s, &v, "BUTTON_SCREEN_6");
    hold(&mut s, &v, "BUTTON_SHIFT", false);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    assert_eq!(s.page(), "name");
}
