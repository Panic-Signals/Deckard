//! Pad mode's SHIFT layer over the right screen (as the MK3's own): RENAME, BOUNCE and
//! MOVE, for the focused sound, take the place of the base key's OCTAVE and SEMITONE
//! buttons.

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

fn hold(s: &mut Surface, v: &View, name: &'static str, down: bool) {
    s.event(&Event::Button(name, down), v, Instant::now());
}

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

const KEYS: [&str; 4] = ["OCTAVE-", "OCTAVE+", "SEMITONE-", "SEMITONE+"];

#[test]
fn shift_shows_rename_and_bounce_for_the_base_keys_buttons() {
    let (mut s, v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    for key in KEYS {
        assert!(shows(&s, &v, key), "{key}: {:?}", s.screen_text(&v));
    }
    assert!(!shows(&s, &v, "BOUNCE"));
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    let text = s.screen_text(&v);
    for key in KEYS {
        assert!(!shows(&s, &v, key), "{key} gives way: {text:?}");
    }
    assert_eq!(text.iter().filter(|t| *t == "RENAME").count(), 2, "the group's and the sound's: {text:?}");
    assert!(shows(&s, &v, "BOUNCE"), "{text:?}");
    assert_eq!(text.iter().filter(|t| *t == "MOVE").count(), 2, "the group's and the sound's: {text:?}");
    assert_eq!(s.error(), None);
}

#[test]
fn shift_6_bounces_the_focused_sound() {
    let (mut s, mut v) = (Surface::new(), view());
    v.sound = 2;
    press(&mut s, &v, "BUTTON_PAD_MODE");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::Bounce { group: 0, sound: 2 }]);
    assert_eq!(s.error(), None);
}

#[test]
fn bounce_is_the_ideas_views_alone() {
    let (mut s, mut v) = (Surface::new(), view());
    v.song_view = true;
    press(&mut s, &v, "BUTTON_PAD_MODE");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    assert!(!shows(&s, &v, "BOUNCE"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_6").is_empty(), "nor an octave up");
}

#[test]
fn shift_7_8_move_the_focused_sound_and_respect_the_ends() {
    let (mut s, mut v) = (Surface::new(), view());
    let last = v.groups[0].sounds.len() - 1;
    v.sound = 1;
    press(&mut s, &v, "BUTTON_PAD_MODE");
    assert!(!press(&mut s, &v, "BUTTON_SCREEN_7").is_empty(), "a semitone down, without SHIFT");
    hold(&mut s, &v, "BUTTON_SHIFT", true);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::MoveSound { group: 0, from: 1, to: 0 }]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::MoveSound { group: 0, from: 1, to: 2 }]);
    v.sound = 0;
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty(), "the first stays");
    v.sound = last;
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty(), "the last stays");
    assert_eq!(s.error(), None);
}
