use std::time::{Duration, Instant};

use deckard_mk3::Event;

use crate::tests_support::view;
use crate::*;

fn press(s: &mut Surface, v: &View, button: &'static str) {
    let t = Instant::now();
    s.event(&Event::Button(button, true), v, t);
    s.event(&Event::Button(button, false), v, t);
}

/// Holding a step pad in Step mode (before or after Step Mod opens) and turning the 4-D
/// encoder adjusts that step's velocity (`±5`, `±1` with SHIFT), keeps the step on
/// release, and shows the velocity inline in the top bar like TEMPO.
#[test]
fn holding_a_step_and_turning_4d_wheel_changes_velocity_and_shows_in_bar() {
    let (mut s, mut v) = (Surface::new(), view());
    let t0 = Instant::now();
    let at = |ms: u64| t0 + Duration::from_millis(ms);
    (v.pattern_length, v.grid.step_ticks) = (3840, 240);
    v.notes = vec![
        NoteView { sound: 0, position: 480, length: 240, pitch: 60, velocity: 100, selected: false, ..Default::default() },
        NoteView { sound: 0, position: 960, length: 240, pitch: 60, velocity: 60, selected: false, ..Default::default() },
    ];
    press(&mut s, &v, "BUTTON_STEP");
    assert_eq!(s.page(), "step");

    // Hold pad 3 (tick 480) and turn 4-D wheel before MOD_HOLD: edits velocity, does not toggle on release.
    assert!(s.event(&Event::PadOn(3, 0.8), &v, at(0)).is_empty());
    let out = s.event(&Event::Wheel(1), &v, at(50));
    assert_eq!(out, [Action::SelectSteps { from: 0, length: 240, pads: 1 << 2 }, Action::Events("velocity_by", 5)]);
    v.notes[0].selected = true;
    v.notes[0].velocity = 105;
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "STEP 3 VELOCITY"), "bar title shown: {text:?}");
    assert!(text.iter().any(|t| t == "105"), "velocity value shown: {text:?}");

    // SHIFT + wheel adjusts finely by 1.
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, at(80));
    let fine = s.event(&Event::Wheel(-1), &v, at(90));
    assert_eq!(fine, [Action::SelectSteps { from: 0, length: 240, pads: 1 << 2 }, Action::Events("velocity_by", -1)]);
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, at(100));
    v.notes[0].velocity = 104;
    assert!(s.screen_text(&v).iter().any(|t| t == "104"));

    // Release before MOD_HOLD (400 ms): must NOT toggle/remove the step.
    assert!(s.event(&Event::PadOff(3), &v, at(150)).is_empty(), "edited step must not toggle on release");
    assert!(s.animates(), "redraw scheduled so velocity readout clears after linger");

    // After linger expires, the bar clears back to normal.
    s.tick(&v, at(1200));
    assert!(!s.screen_text(&v).iter().any(|t| t == "STEP 3 VELOCITY"), "readout clears after linger");

    // Hold pad 3 past MOD_HOLD into Step Mod on the `deep` theme: shows inline in the top-right bar like TEMPO without covering the left screen.
    s.set_theme("deep");
    s.event(&Event::PadOn(3, 0.8), &v, at(1500));
    s.tick(&v, at(2000));
    assert_eq!(s.page(), "step_mod");
    let before_mod = s.picture(&v);
    let out = s.event(&Event::Wheel(-2), &v, at(2050));
    assert_eq!(out, [Action::SelectSteps { from: 0, length: 240, pads: 1 << 2 }, Action::Events("velocity_by", -10)]);
    v.notes[0].velocity = 94;
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "STEP 3 VELOCITY") && text.iter().any(|t| t == "94"), "shown in bar on step_mod: {text:?}");
    let after_mod = s.picture(&v);
    let center_changed = (92..180).flat_map(|y| (120..360).map(move |x| y * 960 + x)).any(|i| before_mod[i] != after_mod[i]);
    assert!(!center_changed, "must not draw a modal box over the left screen on deep theme");
    let right_bar_changed = (35..60).flat_map(|y| (480..960).map(move |x| y * 960 + x)).any(|i| before_mod[i] != after_mod[i]);
    assert!(right_bar_changed, "velocity readout draws in the top-right bar like TEMPO on deep theme");

    // Hold pad 5 too (velocity 60 vs 94): shows range "65-99" and "STEPS VELOCITY".
    s.event(&Event::PadOn(5, 0.8), &v, at(2100));
    let out = s.event(&Event::Wheel(1), &v, at(2120));
    assert_eq!(out, [Action::SelectSteps { from: 0, length: 240, pads: (1 << 2) | (1 << 4) }, Action::Events("velocity_by", 5)]);
    v.notes[0].velocity = 99;
    v.notes[1].selected = true;
    v.notes[1].velocity = 65;
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "STEPS VELOCITY") && text.iter().any(|t| t == "65-99"), "multi-step range: {text:?}");

    // Turning a Step Mod knob clears the velocity readout immediately.
    for k in &mut v.control.knobs {
        if let Some(k) = k {
            k.modulatable = true;
        }
    }
    s.event(&Event::Knob(0, 0.05), &v, at(2150));
    assert!(!s.screen_text(&v).iter().any(|t| t == "STEPS VELOCITY"), "mod knob hides velocity readout");

    s.event(&Event::PadOff(5), &v, at(2200));
    s.event(&Event::PadOff(3), &v, at(2210));
    assert_eq!(s.page(), "step");
    assert_eq!(s.error(), None);
}
