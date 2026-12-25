//! The Mikros' Sampling tabs (`lua/devices/maschine_mikro_mk*/sampling.lua`): which there
//! are to step through.

use std::time::Instant;

use crate::device::{Device, Out};
use crate::tests_support::view;
use crate::{Action, NoSample, SampleView, View};

fn actions(out: Vec<Out>) -> Vec<Action> {
    out.into_iter()
        .filter_map(|o| match o {
            Out::App(a) => Some(a),
            _ => None,
        })
        .collect()
}

/// SHIFT + `button` on the open Sampling page.
fn shift(d: &mut Device, v: &View, button: &'static str) -> Vec<Action> {
    let now = Instant::now();
    d.button("BUTTON_SHIFT", true, v, now);
    let out = actions(d.button(button, true, v, now));
    d.button(button, false, v, now);
    d.button("BUTTON_SHIFT", false, v, now);
    out
}

/// With no sample there is only RECORD (as on the MK3): from it there is no tab to step
/// to, and from a tab left open either way goes to RECORD. With a sample, all four.
#[test]
fn a_sound_with_no_sample_has_record_only() {
    for name in ["maschine_mikro_mk3", "maschine_mikro_mk2"] {
        let mut d = Device::new(name, None);
        assert_eq!(d.error(), None, "{name}");
        let mut v = view();
        let now = Instant::now();
        d.open(&v, now);
        d.button("BUTTON_SAMPLING", true, &v, now);
        d.button("BUTTON_SAMPLING", false, &v, now);
        v.sampling.no_sample = Some(NoSample { title: "NO SAMPLE".into(), detail: "Record or load one".into() });
        v.sampling.tab = 0;
        assert!(shift(&mut d, &v, "BUTTON_RIGHT").is_empty(), "{name}: nothing after RECORD");
        v.sampling.tab = 2;
        assert_eq!(shift(&mut d, &v, "BUTTON_RIGHT"), [Action::SamplingTab(0)], "{name}: from SLICE left open");
        assert_eq!(shift(&mut d, &v, "BUTTON_LEFT"), [Action::SamplingTab(0)], "{name}: from SLICE left open");
        v.sampling.no_sample = None;
        v.sampling.sample = Some(SampleView {
            name: "Tone.wav".into(),
            frames: 44_100,
            rate: 44_100,
            view: (0.0, 44_100.0),
            play: (0, 44_100),
            ..Default::default()
        });
        v.sampling.tab = 0;
        assert_eq!(shift(&mut d, &v, "BUTTON_RIGHT"), [Action::SamplingTab(1)], "{name}: EDIT with a sample");
    }
}
