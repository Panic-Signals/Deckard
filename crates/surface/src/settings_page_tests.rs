//! The Settings page (SETTINGS): going through its tabs.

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

/// Whether `led` is lit (not off).
/// Lit: a colour LED not dark, a one-colour button above its backlight.
fn lit(s: &Surface, v: &View, led: &str) -> bool {
    let hw = deckard_mk3::leds::is_colour(led);
    s.leds(v).get(led).is_some_and(|c| if hw { c != 0 } else { c > deckard_mk3::leds::BACKLIGHT })
}

#[test]
fn settings_shows_the_settings_tabs() {
    let (mut s, v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_SETTINGS");
    assert_eq!(s.page(), "settings");
    let leds = s.leds(&v);
    assert_eq!((leds.get("LED_SETTINGS"), leds.get("LED_SCREEN_BUTTON_1")), (Some(crate::leds::ON), Some(crate::leds::ON)));
    // GENERAL, the first of GENERAL, AUDIO, MIDI, HARDWARE, WI-FI, VIRTUAL JAM and NI ACCOUNT; three knob pages.
    assert!(!lit(&s, &v, "LED_SCREEN_BUTTON_5") && lit(&s, &v, "LED_SCREEN_BUTTON_6"));
    assert!(!lit(&s, &v, "LED_WHEEL_BUTTON_LEFT") && lit(&s, &v, "LED_WHEEL_BUTTON_RIGHT"));
    assert!(!lit(&s, &v, "LED_LEFT") && lit(&s, &v, "LED_RIGHT"));
    press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(lit(&s, &v, "LED_SCREEN_BUTTON_5") && lit(&s, &v, "LED_SCREEN_BUTTON_6"), "AUDIO");
    press(&mut s, &v, "BUTTON_WHEEL_RIGHT");
    press(&mut s, &v, "BUTTON_WHEEL_RIGHT");
    assert!(lit(&s, &v, "LED_RIGHT"), "HARDWARE: two knob pages, the second Pad mode's");
    press(&mut s, &v, "BUTTON_WHEEL_RIGHT");
    press(&mut s, &v, "BUTTON_WHEEL_RIGHT");
    press(&mut s, &v, "BUTTON_WHEEL_RIGHT");
    assert!(!lit(&s, &v, "LED_SCREEN_BUTTON_6") && !lit(&s, &v, "LED_WHEEL_BUTTON_RIGHT"), "NI ACCOUNT, the last");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    assert!(lit(&s, &v, "LED_RIGHT"), "MIDI: two knob pages");
    press(&mut s, &v, "BUTTON_SETTINGS");
    assert_eq!(s.page(), "control", "SETTINGS again: back");
}
