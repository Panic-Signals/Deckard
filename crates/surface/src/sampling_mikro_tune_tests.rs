//! TUNE on the Mikros' Sampling page (`lua/devices/maschine_mikro_mk*/sampling.lua`).

use std::time::Instant;

use crate::device::{Device, Out};
use crate::tests_support::view;
use crate::{Action, KnobPage, SampleView, SamplingKnob};

/// The value the encoder's turn sent to the first knob.
fn sent(out: Vec<Out>, what: &str) -> f64 {
    let acts: Vec<Action> = out
        .into_iter()
        .filter_map(|o| match o {
            Out::App(a) => Some(a),
            _ => None,
        })
        .collect();
    match acts[..] {
        [Action::SamplingKnob { page: 0, knob: 0, value }] => value,
        _ => panic!("{what}: {acts:?}"),
    }
}

/// A zone's TUNE turns a semitone a click, onto a whole one from wherever it was; with
/// SHIFT a cent (as on the MK3).
#[test]
fn tune_turns_by_semitones_and_with_shift_by_cents() {
    for name in ["maschine_mikro_mk3", "maschine_mikro_mk2"] {
        let mut d = Device::new(name, None);
        assert_eq!(d.error(), None, "{name}");
        let mut v = view();
        let now = Instant::now();
        d.open(&v, now);
        v.sampling.tab = 3;
        v.sampling.pages[3] = vec![KnobPage {
            name: "TUNE / GAIN".into(),
            knobs: vec![SamplingKnob {
                key: "Zone.Tune".into(),
                name: "TUNE".into(),
                text: "+4.03".into(),
                value: 4.03,
                min: -36.0,
                max: 36.0,
                step: 0.01,
                turn: 1.0 / 1200.0,
            }],
        }];
        v.sampling.sample = Some(SampleView {
            name: "Tone.wav".into(),
            frames: 44_100,
            rate: 44_100,
            view: (0.0, 44_100.0),
            play: (0, 44_100),
            ..Default::default()
        });
        d.button("BUTTON_SAMPLING", true, &v, now);
        d.button("BUTTON_SAMPLING", false, &v, now);
        assert_eq!(sent(d.encoder(1, &v, now), name), 5.0, "{name}: up to the next semitone");
        assert_eq!(sent(d.encoder(-1, &v, now), name), 3.0, "{name}: down from the nearest one");
        assert_eq!(sent(d.encoder(2, &v, now), name), 6.0, "{name}: two clicks");
        d.button("BUTTON_SHIFT", true, &v, now);
        let cent = sent(d.encoder(1, &v, now), name);
        assert!((cent - 4.04).abs() < 1e-9, "{name}: a cent with SHIFT, {cent}");
    }
}
