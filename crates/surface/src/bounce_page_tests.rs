//! A bounce is asked about on the displays, as Maschine asks it (Don't Allow, Allow
//! Once, Always Allow), and then shows how far it is, over whatever page shows.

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

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

#[test]
fn a_bounce_is_asked_about_on_the_displays() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    v.bounce = Some(BounceView { progress: None });
    for want in ["DON'T ALLOW", "ALLOW ONCE", "ALWAYS ALLOW"] {
        assert!(shows(&s, &v, want), "{want}: {:?}", s.screen_text(&v));
    }
    assert!(!shows(&s, &v, "PAD MODE"), "the page under it waits: {:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_5").is_empty(), "no octave down under the question");
    assert!(press(&mut s, &v, "BUTTON_PATTERN").is_empty(), "nor another page");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::BounceAnswer("no")]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::BounceAnswer("once")]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::BounceAnswer("always")]);
    assert_eq!(s.error(), None);
    v.bounce = None;
    assert!(shows(&s, &v, "PAD MODE"), "the page comes back: {:?}", s.screen_text(&v));
}

#[test]
fn a_running_bounce_shows_how_far_it_is_and_can_be_cancelled() {
    let (mut s, mut v) = (Surface::new(), view());
    v.bounce = Some(BounceView { progress: Some(0.4) });
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "40%") && text.iter().any(|t| t == "CANCEL"), "{text:?}");
    assert!(!text.iter().any(|t| t == "ALLOW ONCE"), "answered: {text:?}");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::BounceAnswer("cancel")]);
    assert_eq!(s.error(), None);
}
