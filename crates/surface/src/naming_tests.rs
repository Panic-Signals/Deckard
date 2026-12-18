//! Naming a project on the controller (FILE ▸ SAVE COPY, SAVE AS, and SAVE for a project
//! with no file yet), as Maschine+ does it, and FILE ▸ PROJECTS into the browser.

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

fn turn(s: &mut Surface, v: &View, steps: i32) -> Vec<Action> {
    s.event(&Event::Wheel(steps), v, Instant::now())
}

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

/// FILE ▸ SAVE COPY names the copy on the displays, starting from the project's name.
fn naming_a_copy() -> (Surface, View) {
    let (mut s, mut v) = (Surface::new(), view());
    v.project = "Demo".into();
    v.project_file = true;
    press(&mut s, &v, "BUTTON_FILE");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_4").is_empty(), "nothing saved yet");
    assert_eq!(s.page(), "name");
    (s, v)
}

#[test]
fn a_name_is_typed_with_the_encoder_and_saved() {
    let (mut s, v) = naming_a_copy();
    assert!(shows(&s, &v, "Demo Copy"), "a copy's name to begin with: {:?}", s.screen_text(&v));
    for _ in 0.."Demo Copy".len() {
        press(&mut s, &v, "BUTTON_SCREEN_6");
    }
    press(&mut s, &v, "BUTTON_WHEEL");
    turn(&mut s, &v, 2);
    press(&mut s, &v, "BUTTON_WHEEL");
    press(&mut s, &v, "BUTTON_WHEEL_DOWN");
    press(&mut s, &v, "BUTTON_WHEEL");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_WHEEL_DOWN");
    turn(&mut s, &v, -3);
    press(&mut s, &v, "BUTTON_WHEEL");
    assert!(shows(&s, &v, "ACc 0"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SaveNamed { copy: true, replace: false }]);
    assert_eq!(s.take_name().as_deref(), Some("ACc 0"));
    assert_eq!(s.take_name(), None, "taken once");
}

#[test]
fn shift_backspace_clears_and_an_empty_name_isnt_saved() {
    let (mut s, v) = naming_a_copy();
    let now = Instant::now();
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
    press(&mut s, &v, "BUTTON_SCREEN_6");
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, now);
    assert!(!shows(&s, &v, "Demo Copy"));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
}

#[test]
fn cancel_goes_back_without_saving() {
    let (mut s, v) = naming_a_copy();
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
    assert_ne!(s.page(), "name");
}

#[test]
fn a_taken_name_asks_to_replace_it() {
    let (mut s, mut v) = naming_a_copy();
    press(&mut s, &v, "BUTTON_SCREEN_8");
    s.take_name();
    v.naming.taken = "Demo Copy".into();
    assert!(shows(&s, &v, "REPLACE"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SaveNamed { copy: true, replace: true }]);
    assert_eq!(s.take_name().as_deref(), Some("Demo Copy"));
}

#[test]
fn the_page_closes_once_the_app_has_saved() {
    let (mut s, mut v) = naming_a_copy();
    press(&mut s, &v, "BUTTON_SCREEN_8");
    s.screen_text(&v);
    assert_eq!(s.page(), "name", "waiting for the app");
    v.naming.saved += 1;
    s.screen_text(&v);
    assert_ne!(s.page(), "name");
}

#[test]
fn an_error_saving_is_shown() {
    let (mut s, mut v) = naming_a_copy();
    press(&mut s, &v, "BUTTON_SCREEN_8");
    v.naming.error = "No SD card".into();
    assert!(s.screen_text(&v).iter().any(|t| t.contains("No SD card")), "{:?}", s.screen_text(&v));
}

#[test]
fn save_names_a_project_with_no_file_and_saves_one_that_has_one() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_FILE");
    press(&mut s, &v, "BUTTON_SCREEN_3");
    assert_eq!(s.page(), "save");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    assert_eq!(s.page(), "name", "a new project is named first");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SaveNamed { copy: false, replace: false }]);

    let mut s = Surface::new();
    v.project_file = true;
    press(&mut s, &v, "BUTTON_FILE");
    press(&mut s, &v, "BUTTON_SCREEN_3");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::File("save", 0)]);
    press(&mut s, &v, "BUTTON_FILE");
    press(&mut s, &v, "BUTTON_SCREEN_3");
    assert!(shows(&s, &v, "SAVE AS"));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
    assert_eq!(s.page(), "name", "SAVE AS names it");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SaveNamed { copy: false, replace: false }]);
}

#[test]
fn saving_before_new_or_load_names_a_new_project_over_the_question() {
    let (mut s, mut v) = (Surface::new(), view());
    v.project = "Untitled".into();
    v.ask = Some(AskView { question: "Save changes to \"the project\"?".into(), revert: false });
    assert!(press(&mut s, &v, "BUTTON_SCREEN_5").is_empty(), "no file: named first");
    assert!(shows(&s, &v, "Untitled"), "{:?}", s.screen_text(&v));
    assert!(!shows(&s, &v, "DON'T SAVE"), "the naming shows over the question");
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert!(shows(&s, &v, "DON'T SAVE"), "cancelled: the question again");
    v.project_file = true;
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::Ask("save")]);
}

#[test]
fn file_projects_opens_the_browser_on_your_projects() {
    let (mut s, v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_FILE");
    assert!(shows(&s, &v, "PROJECTS"));
    let acts = press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(acts.contains(&Action::Browse(Browse::Kind(0))) && acts.contains(&Action::Browse(Browse::User(true))), "{acts:?}");
    assert_eq!(s.page(), "browse");
}

#[test]
fn reloaded_scripts_name_the_project_again() {
    let (mut s, v) = naming_a_copy();
    s.set_theme("deep");
    assert_eq!(s.page(), "name");
    assert!(shows(&s, &v, "Demo"), "{:?}", s.screen_text(&v));
}

/// FILE ▸ PROJECTS shows your own projects; on from there to GROUPS, everything is listed,
/// not just your own groups. Anywhere else the USER choice stays as it is.
#[test]
fn leaving_the_projects_lets_go_of_user() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_BROWSE");
    (v.browser.kind, v.browser.user) = (0, true);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::Browse(Browse::User(false)), Action::Browse(Browse::Kind(1))]);
    v.browser.kind = 1;
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::Browse(Browse::Kind(2))]);
}
