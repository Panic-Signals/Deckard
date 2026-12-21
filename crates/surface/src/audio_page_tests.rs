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
    let (mut s, v) = on_input_routing();
    hold(&mut s, &v, "BUTTON_CAP_3", true);
    hold(&mut s, &v, "BUTTON_CAP_3", false);
    let f = std::fs::File::create(dir.join("audio-routing.png")).unwrap();
    let mut e = png::Encoder::new(f, 960, 272);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&s.picture(&v).concat()).unwrap();
}

/// The AUDIO tab's first input routing page (IN 1 … IN 2: knob 3 is IN 2L).
fn on_input_routing() -> (Surface, View) {
    let (mut s, mut v) = on_audio_tab();
    v.settings.values.insert("in_alias_3".into(), "Moog".into());
    press(&mut s, &v, "BUTTON_RIGHT");
    (s, v)
}

#[test]
fn a_named_input_shows_its_name() {
    let (s, v) = on_input_routing();
    assert!(shows(&s, &v, "MOOG"), "{:?}", s.screen_text(&v));
    assert!(shows(&s, &v, "IN 1L"));
}

#[test]
fn the_touched_input_is_named_on_the_keyboard() {
    let (mut s, v) = on_input_routing();
    hold(&mut s, &v, "BUTTON_CAP_3", true);
    hold(&mut s, &v, "BUTTON_CAP_3", false);
    assert!(shows(&s, &v, "NAME IN 2L"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    assert_eq!(s.page(), "name");
    assert!(shows(&s, &v, "Moog"), "its name to begin with: {:?}", s.screen_text(&v));
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_WHEEL");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::ChannelName { input: true, channel: 2 }]);
    assert_eq!(s.take_channel_name().as_deref(), Some("Moog A"));
    assert_eq!(s.page(), "settings");
}

#[test]
fn a_name_cleared_is_the_inputs_own_again() {
    let (mut s, v) = on_input_routing();
    hold(&mut s, &v, "BUTTON_CAP_3", true);
    hold(&mut s, &v, "BUTTON_CAP_3", false);
    press(&mut s, &v, "BUTTON_SCREEN_8");
    for _ in 0.."Moog".len() {
        press(&mut s, &v, "BUTTON_SCREEN_6");
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::ChannelName { input: true, channel: 2 }]);
    assert_eq!(s.take_channel_name().as_deref(), Some(""));
}

/// The AUDIO tab's first output routing page (OUT 1 … OUT 2: knob 3 is OUT 2L).
fn on_output_routing() -> (Surface, View) {
    let (mut s, v) = on_audio_tab();
    for _ in 0..5 {
        press(&mut s, &v, "BUTTON_RIGHT");
    }
    assert!(shows(&s, &v, "Output Routings (1-4)"), "{:?}", s.screen_text(&v));
    (s, v)
}

/// An output carries control voltage or audio: the touched one's CV button switches it,
/// lit while it's CV.
#[test]
fn the_touched_output_is_switched_to_cv() {
    let (mut s, mut v) = on_output_routing();
    hold(&mut s, &v, "BUTTON_CAP_3", true);
    hold(&mut s, &v, "BUTTON_CAP_3", false);
    assert!(shows(&s, &v, "CV OUT 2L"), "{:?}", s.screen_text(&v));
    let off = s.leds(&v).get("LED_SCREEN_BUTTON_7");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::Setting("out_cv", 2, 1)]);
    v.settings.values.insert("out_cv_3".into(), "On".into());
    assert_ne!(s.leds(&v).get("LED_SCREEN_BUTTON_7"), off, "lit while it's CV");
}

/// Inputs carry no CV: their pages have no CV button.
#[test]
fn inputs_have_no_cv_button() {
    let (mut s, v) = on_input_routing();
    hold(&mut s, &v, "BUTTON_CAP_3", true);
    hold(&mut s, &v, "BUTTON_CAP_3", false);
    assert!(!s.screen_text(&v).iter().any(|t| t.starts_with("CV ")), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
}
