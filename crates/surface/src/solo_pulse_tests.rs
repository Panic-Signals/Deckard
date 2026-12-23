//! The soloed sound's pad and the soloed group's button pulse (`lua/lib/solo.lua`).

use crate::tests_support::view;
use crate::*;
use std::time::{Duration, Instant};

/// Light `name` every half second from `t0`, over two pulses (a pulse is a second long:
/// bright for half of it, dim for the other, whichever `t0` falls in).
fn pulse(s: &mut Surface, v: &View, t0: Instant, name: &str) -> Vec<u8> {
    [0, 500, 1000, 1500]
        .map(|ms| {
            s.tick(v, t0 + Duration::from_millis(ms));
            s.leds(v).get(name).unwrap()
        })
        .to_vec()
}

/// A time to count from.
fn start(s: &mut Surface, v: &View) -> Instant {
    let t0 = Instant::now();
    s.tick(v, t0);
    t0
}

#[test]
fn the_soloed_sounds_pad_pulses() {
    let (mut s, mut v) = (Surface::new(), view());
    let t0 = start(&mut s, &v);
    // (The view's first three sounds are used. Sound 2 soloed: 1 and 3 are muted.)
    let idle = pulse(&mut s, &v, t0, "LED_PAD_2");
    assert!(idle.iter().all(|l| *l == idle[0]), "no solo: steady, {idle:?}");
    v.groups[0].sounds[0].muted = true;
    v.groups[0].sounds[2].muted = true;
    let soloed = pulse(&mut s, &v, t0, "LED_PAD_2");
    assert_eq!(s.error(), None);
    assert_eq!((soloed[0], soloed[1]), (soloed[2], soloed[3]), "it repeats");
    assert_ne!(soloed[0], soloed[1], "bright and dim by turns");
    assert_eq!(soloed[0].min(soloed[1]), idle[0], "dim as an unfocused pad is");
    // (The muted ones are steady, and so is a pad that's held.)
    let muted = pulse(&mut s, &v, t0, "LED_PAD_3");
    assert!(muted.iter().all(|l| *l == muted[0]), "{muted:?}");
    s.event(&Event::PadOn(2, 0.8), &v, t0);
    let held = pulse(&mut s, &v, t0, "LED_PAD_2");
    assert!(held.iter().all(|l| *l == held[0]), "{held:?}");
}

/// Two sounds play and one is muted: that's a mute, not a solo.
#[test]
fn a_mute_alone_pulses_nothing() {
    let (mut s, mut v) = (Surface::new(), view());
    let t0 = start(&mut s, &v);
    v.groups[0].sounds[2].muted = true;
    for name in ["LED_PAD_1", "LED_PAD_2", "LED_PAD_3", "LED_GROUP_A", "LED_GROUP_B"] {
        let l = pulse(&mut s, &v, t0, name);
        assert!(l.iter().all(|x| *x == l[0]), "{name}: {l:?}");
    }
    assert_eq!(s.error(), None);
}

#[test]
fn the_soloed_groups_button_pulses() {
    let (mut s, mut v) = (Surface::new(), view());
    let t0 = start(&mut s, &v);
    // (Group B soloed: A, the focused one, is muted.)
    let idle = pulse(&mut s, &v, t0, "LED_GROUP_B");
    v.groups[0].muted = true;
    let soloed = pulse(&mut s, &v, t0, "LED_GROUP_B");
    assert_eq!(s.error(), None);
    assert_eq!((soloed[0], soloed[1]), (soloed[2], soloed[3]), "it repeats");
    assert_ne!(soloed[0], soloed[1], "bright and dim by turns");
    assert_eq!(soloed[0].min(soloed[1]), idle[0], "dim as an unfocused group is");
    let other = pulse(&mut s, &v, t0, "LED_GROUP_A");
    assert!(other.iter().all(|l| *l == other[0]), "{other:?}");
    // (While MUTE is held too.)
    s.event(&Event::Button("BUTTON_MUTE", true), &v, t0);
    let held = pulse(&mut s, &v, t0, "LED_GROUP_B");
    assert_ne!(held[0], held[1]);
}
