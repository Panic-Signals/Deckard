//! Settings ▸ AUDIO's DEVICE knob: touched, the interfaces listed with their channels;
//! turned, a highlight moves down the list; let go, the highlighted one is chosen.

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

fn device(name: &str, ins: usize, outs: usize) -> AudioDevice {
    AudioDevice { name: name.into(), ins, outs }
}

/// The AUDIO tab, with the Maschine+'s own card in use and an UltraLite plugged in.
fn on_audio_tab() -> (Surface, View) {
    let (mut s, mut v) = (Surface::new(), view());
    v.settings.audio_devices = vec![device("Maschine Plus", 2, 4), device("UltraLite-mk5", 18, 22), device("M4", 4, 4)];
    v.settings.values.insert("device".into(), "Maschine Plus".into());
    press(&mut s, &v, "BUTTON_SETTINGS");
    press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(shows(&s, &v, "DEVICE"), "{:?}", s.screen_text(&v));
    (s, v)
}

#[test]
fn touching_device_lists_the_interfaces_and_their_channels() {
    let (mut s, v) = on_audio_tab();
    assert!(!shows(&s, &v, "18 in · 22 out"));
    assert!(hold(&mut s, &v, "BUTTON_CAP_2", true).is_empty());
    for t in ["Maschine Plus", "2 in · 4 out", "UltraLite-mk5", "18 in · 22 out", "M4", "4 in · 4 out"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
}

#[test]
fn turned_while_touched_the_one_let_go_on_is_chosen() {
    let (mut s, v) = on_audio_tab();
    hold(&mut s, &v, "BUTTON_CAP_2", true);
    let now = Instant::now();
    assert!(s.event(&Event::Knob(1, 0.1), &v, now).is_empty(), "the audio stays as it is while choosing");
    assert!(s.event(&Event::Knob(1, 0.1), &v, now).is_empty());
    assert!(s.event(&Event::Knob(1, 0.1), &v, now).is_empty(), "no further than the last");
    assert_eq!(hold(&mut s, &v, "BUTTON_CAP_2", false), [Action::Setting("device_at", 2, 0)], "M4, the third");
    assert!(!shows(&s, &v, "4 in · 4 out"), "the list closes");
}

#[test]
fn let_go_on_the_one_in_use_changes_nothing() {
    let (mut s, v) = on_audio_tab();
    hold(&mut s, &v, "BUTTON_CAP_2", true);
    assert!(hold(&mut s, &v, "BUTTON_CAP_2", false).is_empty());
}

#[test]
fn turned_untouched_it_steps_as_before() {
    let (mut s, v) = on_audio_tab();
    assert_eq!(s.event(&Event::Knob(1, 0.1), &v, Instant::now()), [Action::Setting("device", 0, 1)]);
}

/// DEVICE's list to `DECKARD_RENDER_DIR` (`--ignored`; to look at).
#[test]
#[ignore]
fn render_device_list() {
    let Ok(dir) = std::env::var("DECKARD_RENDER_DIR").map(std::path::PathBuf::from) else { return };
    let (mut s, v) = on_audio_tab();
    hold(&mut s, &v, "BUTTON_CAP_2", true);
    s.event(&Event::Knob(1, 0.1), &v, Instant::now());
    let f = std::fs::File::create(dir.join("audio-devices.png")).unwrap();
    let mut e = png::Encoder::new(f, 960, 272);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&s.picture(&v).concat()).unwrap();
}
