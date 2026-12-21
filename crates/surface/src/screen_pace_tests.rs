//! The MK3's screens drawn at most once a gap, and at once after the controller's input.

use std::time::{Duration, Instant};

use crate::screen_pace::ScreenPace;
use crate::tests_support::view;
use crate::{Event, Surface};

const GAP: Duration = Duration::from_millis(40);

#[test]
fn no_gap_draws_every_time() {
    let mut p = ScreenPace::default();
    let now = Instant::now();
    assert!(p.due(now, false) && p.due(now, false));
    assert_eq!(p.owed(now), None);
}

#[test]
fn a_draw_too_soon_is_put_off_and_owed() {
    let mut p = ScreenPace::default();
    p.gap = GAP;
    let now = Instant::now();
    assert!(p.due(now, false), "the first picture");
    let soon = now + Duration::from_millis(10);
    assert!(!p.due(soon, false), "too soon");
    assert_eq!(p.owed(soon), Some(Duration::from_millis(30)));
    assert!(p.due(soon, true), "something it shows changed");
    assert_eq!(p.owed(soon), None);
    assert!(!p.due(soon + Duration::from_millis(1), false));
    assert!(p.due(soon + GAP, false), "due once the gap is over");
    assert_eq!(p.owed(soon + GAP), None, "nothing owed after a picture");
}

#[test]
fn input_draws_at_once() {
    let mut p = ScreenPace::default();
    p.gap = GAP;
    let now = Instant::now();
    assert!(p.due(now, false));
    p.input = true;
    assert!(p.due(now, false), "a press shows at once");
    assert!(!p.due(now, false), "and only that once");
}

/// Through the surface: an error shown over the picture changes it, so a picture comes
/// back exactly when one is drawn.
#[test]
fn the_surface_draws_its_screens_at_most_once_a_gap() {
    let mut s = Surface::new();
    let v = view();
    s.set_screen_gap(GAP);
    assert!(s.outputs(&v).2.is_some(), "the first picture");
    s.set_error("one");
    assert!(s.outputs(&v).2.is_none(), "too soon: not drawn");
    assert!(s.screen_owed().is_some_and(|d| d <= GAP), "owed");
    std::thread::sleep(GAP + Duration::from_millis(5));
    assert!(s.outputs(&v).2.is_some(), "drawn once due");
    assert_eq!(s.screen_owed(), None);
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
    s.set_error("two");
    assert!(s.outputs(&v).2.is_some(), "the controller's input draws at once");
}
