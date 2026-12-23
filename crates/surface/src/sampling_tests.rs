//! The Sampling page (SAMPLE, `pages/sampling.lua`; docs/sampling-controller.md).

use super::*;
use crate::tests_support::view;

fn press(s: &mut Surface, v: &View, name: &'static str) -> Vec<Action> {
    let now = Instant::now();
    let mut out = s.event(&Event::Button(name, true), v, now);
    out.extend(s.event(&Event::Button(name, false), v, now));
    out
}

/// A second-long sample on tab `tab`, sliced in four, with EDIT's and ZONE's pages.
fn sampled(tab: usize) -> View {
    let mut v = view();
    let frames = 44_100;
    let knob = |key: &str, name: &str, text: &str, value: f64, max: f64| SamplingKnob {
        key: key.into(),
        name: name.into(),
        text: text.into(),
        value,
        min: 0.0,
        max,
        step: 441.0,
        turn: 0.01,
    };
    let range = |name: &str, key: &str| KnobPage {
        name: name.into(),
        knobs: vec![
            knob(&format!("{key}.Start"), "START", "0.000 s", 0.0, 44_099.0),
            knob(&format!("{key}.End"), "END", "1.000 s", 44_099.0, 44_099.0),
        ],
    };
    v.sampling = SamplingView {
        tab,
        pages: [
            vec![KnobPage { name: "RECORDING".into(), knobs: vec![knob("Rec.Mode", "MODE", "Detect", 0.0, 3.0)] }],
            vec![range("PLAY RANGE", "Edit"), range("SELECTION RANGE", "Sel")],
            Vec::new(),
            vec![range("PLAY RANGE", "Zone")],
            Vec::new(),
        ],
        // (Choices: a step each.)
        slice: vec![knob("Slice.Mode", "MODE", "Split", 1.0, 3.0), knob("Slice.Split", "SLICES", "4", 0.0, 3.0)]
            .into_iter()
            .map(|k| SamplingKnob { step: 1.0, ..k })
            .collect(),
        sample: Some(SampleView {
            name: "Tone.wav".into(),
            frames,
            rate: 44_100,
            overview: vec![(-0.5, 0.5); 480],
            detail: vec![(-0.5, 0.5); 480],
            view: (0.0, frames as f64),
            play: (0, frames),
            slices: vec![0, 11_025, 22_050, 33_075],
            zones: vec![((0, 127), (0, 127))],
            ..Default::default()
        }),
        ..Default::default()
    };
    v
}

#[test]
fn sample_shows_the_sampling_page_and_again_goes_back() {
    let (mut s, v) = (Surface::new(), sampled(1));
    assert_eq!(s.leds(&v).get("LED_SAMPLE"), Some(deckard_mk3::leds::SAMPLE_DIM), "dim outside Sampling, as the other buttons");
    assert_eq!(press(&mut s, &v, "BUTTON_SAMPLE"), [Action::Sampling(true)]);
    assert_eq!(s.page(), "sampling");
    assert_eq!(s.leds(&v).get("LED_SAMPLE"), Some(deckard_mk3::leds::palette(16, 4)), "lit in Sampling");
    let text = s.screen_text(&v);
    for want in ["RECORD", "EDIT", "SLICE", "ZONE", "TRUNCATE", "APPLY", "PLAY RANGE", "1/2", "Tone.wav", "LENGTH"] {
        assert!(text.iter().any(|t| t == want), "{want} in {text:?}");
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SAMPLE"), [Action::Sampling(false)]);
    assert_ne!(s.page(), "sampling");
    assert_eq!(s.leds(&v).get("LED_SAMPLE"), Some(deckard_mk3::leds::SAMPLE_DIM), "dim again when closed");
}

/// SAMPLING lights red while it records, on its page or not.
#[test]
fn sample_lights_red_while_recording() {
    let (mut s, mut v) = (Surface::new(), sampled(0));
    let red = crate::leds::bright([255, 0, 0]);
    assert_ne!(s.leds(&v).get("LED_SAMPLE"), Some(red));
    v.sampling.record.recording = true;
    assert_eq!(s.leds(&v).get("LED_SAMPLE"), Some(red), "recording, elsewhere");
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(s.page(), "sampling");
    assert_eq!(s.leds(&v).get("LED_SAMPLE"), Some(red), "recording, on the page");
    v.sampling.record.recording = false;
    assert_eq!(s.leds(&v).get("LED_SAMPLE"), Some(deckard_mk3::leds::palette(16, 4)), "white again");
}

/// RECORD: TAKES (button 7, next to DELETE) puts the takes on the pads (Maschine's), a
/// pad plays its take and they light, the focused brightest; the takes show under the
/// meters as mini waveforms.
#[test]
fn takes_go_on_the_pads_and_show_under_the_meters() {
    let (mut s, mut v) = (Surface::new(), sampled(0));
    let now = Instant::now();
    (v.sampling.takes, v.sampling.take) = (3, Some(2));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let before = s.picture(&v);
    v.sampling.take_waves = vec![std::sync::Arc::new(vec![(-0.8, 0.8); 64]); 3];
    let after = s.picture(&v);
    let changed = before.iter().zip(&after).filter(|(a, b)| a != b).count();
    assert!(changed > 200, "the takes' waves drawn ({changed} pixels)");
    assert!(s.event(&Event::PadOn(1, 0.8), &v, now).is_empty(), "RECORD's pads: nothing yet");
    // TAKES, next to DELETE, no SHIFT needed; lit while on.
    let text = s.screen_text(&v);
    let at = |t: &str| text.iter().position(|x| x == t).unwrap_or_else(|| panic!("{t}: {text:?}"));
    assert_eq!(at("TAKES"), at("DELETE") + 1, "{text:?}");
    let dim = s.leds(&v).get("LED_SCREEN_BUTTON_6");
    assert_eq!(s.leds(&v).get("LED_SCREEN_BUTTON_7"), dim, "TAKES off: dim, as DELETE");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
    let leds = s.leds(&v);
    assert_ne!(leds.get("LED_SCREEN_BUTTON_7"), dim, "TAKES on: lit");
    assert_eq!(leds.get("LED_PAD_3"), Some(deckard_mk3::leds::palette(16, 4)), "the focused take bright");
    assert_eq!(leds.get("LED_PAD_1"), Some(deckard_mk3::leds::palette(16, 2)), "a take, dim");
    assert_eq!(leds.get("LED_PAD_4"), Some(0), "no take");
    assert_eq!(s.event(&Event::PadOn(1, 0.8), &v, now), [Action::Take { index: 0, delete: false }]);
    assert!(s.event(&Event::PadOn(4, 0.8), &v, now).is_empty(), "no fourth take");
}

/// An Audio plug-in's take: RECORD and EDIT; SLICE and ZONE aren't there.
#[test]
fn a_take_has_record_and_edit_only() {
    let (mut s, mut v) = (Surface::new(), sampled(1));
    v.sampling.sample.as_mut().unwrap().take = true;
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_3").is_empty(), "no SLICE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_1"), [Action::SamplingTab(0)]);
    let text = s.screen_text(&v);
    assert!(!text.iter().any(|t| t == "SLICE" || t == "ZONE"), "{text:?}");
}

#[test]
fn the_display_buttons_pick_the_tab() {
    let (mut s, v) = (Surface::new(), sampled(1));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_3"), [Action::SamplingTab(2)]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_1"), [Action::SamplingTab(0)]);
}

#[test]
fn the_edit_tab_turns_its_pages_and_applies_its_functions() {
    let (mut s, v) = (Surface::new(), sampled(1));
    let now = Instant::now();
    press(&mut s, &v, "BUTTON_SAMPLE");
    // END: a step back for each hundredth of a turn.
    assert_eq!(s.event(&Event::Knob(1, -0.02), &v, now), [Action::SamplingKnob { page: 0, knob: 1, value: 44_099.0 - 882.0 }]);
    press(&mut s, &v, "BUTTON_RIGHT");
    assert_eq!(s.event(&Event::Knob(0, 0.01), &v, now), [Action::SamplingKnob { page: 1, knob: 0, value: 441.0 }], "SELECTION RANGE");
    // ◀ TRUNCATE ▶: NORMALIZE, applied.
    press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(s.screen_text(&v).iter().any(|t| t == "NORMALIZE"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::Edit(2))]);
    // Back round past TRUNCATE to the last: TO NEW SAMPLER, and AUTOLOOP before it.
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::Convert)]);
    press(&mut s, &v, "BUTTON_SCREEN_5");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::AutoLoop)]);
}

#[test]
fn play_range_start_and_end_turn_finely_with_shift() {
    for tab in [1, 3] {
        let (mut s, v) = (Surface::new(), sampled(tab));
        let now = Instant::now();
        press(&mut s, &v, "BUTTON_SAMPLE");
        s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
        // Without SHIFT, 0.02 of a turn moves 882 frames (2 * 441); with SHIFT, a tenth (88 frames)
        // and even a single encoder tick (0.001) moves 4 frames immediately.
        assert_eq!(
            s.event(&Event::Knob(0, 0.001), &v, now),
            [Action::SamplingKnob { page: 0, knob: 0, value: 4.0 }],
            "tab {tab} START tick"
        );
        assert_eq!(s.event(&Event::Knob(0, 0.02), &v, now), [Action::SamplingKnob { page: 0, knob: 0, value: 92.0 }], "tab {tab} START");
        assert_eq!(
            s.event(&Event::Knob(1, -0.02), &v, now),
            [Action::SamplingKnob { page: 0, knob: 1, value: 44_099.0 - 88.0 }],
            "tab {tab} END",
        );
        s.event(&Event::Button("BUTTON_SHIFT", false), &v, now);
    }
}

/// TUNE (a zone's, a layer's) turns by semitones, onto a whole one from wherever it was;
/// with SHIFT by cents.
#[test]
fn tune_turns_by_semitones_and_with_shift_by_cents() {
    for (tab, key, turn) in [(3, "Zone.Tune", 1.0 / 1200.0), (4, "Layer.Tune", 1.0 / 200.0)] {
        let (mut s, mut v) = (Surface::new(), if tab == 4 { layered(4, 2, 0) } else { sampled(tab) });
        let tune = SamplingKnob {
            key: key.into(),
            name: "TUNE".into(),
            text: "+4.03".into(),
            value: 4.03,
            min: -36.0,
            max: 36.0,
            step: 0.01,
            turn,
        };
        v.sampling.pages[tab] = vec![KnobPage { name: "TUNE".into(), knobs: vec![tune] }];
        let now = Instant::now();
        press(&mut s, &v, "BUTTON_SAMPLE");
        let sent = |a: Vec<Action>| match a[..] {
            [Action::SamplingKnob { page: 0, knob: 0, value }] => value,
            _ => panic!("{key}: {a:?}"),
        };
        assert!(s.event(&Event::Knob(0, 0.005), &v, now).is_empty(), "{key}: not a semitone's turn yet");
        assert_eq!(sent(s.event(&Event::Knob(0, 0.01), &v, now)), 5.0, "{key}: up a semitone");
        assert_eq!(sent(s.event(&Event::Knob(0, 0.014), &v, now)), 6.0, "{key}: and another");
        assert_eq!(sent(s.event(&Event::Knob(0, -0.03), &v, now)), 4.0, "{key}: two down");
        s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
        let cents = sent(s.event(&Event::Knob(0, 12.0 * turn), &v, now));
        assert!((cents - 4.01).abs() < 1e-9, "{key}: a cent with SHIFT, {cents}");
    }
}

#[test]
fn knobs_5_and_6_zoom_and_scroll_the_sample() {
    let (mut s, mut v) = (Surface::new(), sampled(1));
    let now = Instant::now();
    press(&mut s, &v, "BUTTON_SAMPLE");
    let [Action::SamplingCall(SamplingCall::View(a, b))] = s.event(&Event::Knob(4, 0.05), &v, now)[..] else { panic!("zoomed") };
    assert!(b - a < 44_100.0 && a > 0.0, "in, about the middle: {a}..{b}");
    v.sampling.sample.as_mut().unwrap().view = (a, b);
    let [Action::SamplingCall(SamplingCall::View(c, d))] = s.event(&Event::Knob(5, 0.05), &v, now)[..] else { panic!("scrolled") };
    assert!(c > a && ((d - c) - (b - a)).abs() < 1.0, "on, as wide: {c}..{d}");
    // Touched, their icons show.
    assert!(s.event(&Event::Button("CAP_5", true), &v, now).is_empty());
}

/// A New Sampler zone's EDIT tab: its TEMPO / PITCH page, and under SHIFT the
/// display buttons double or halve its tempo or give it to the song.
#[test]
fn a_new_sampler_zone_has_its_tempo_on_edit() {
    let (mut s, mut v) = (Surface::new(), sampled(1));
    let k = |key: &str, name: &str, text: &str, value: f64| SamplingKnob {
        key: key.into(),
        name: name.into(),
        text: text.into(),
        value,
        min: 0.0,
        max: 999.0,
        step: 1.0,
        turn: 0.01,
    };
    v.sampling.pages[1].push(KnobPage {
        name: "TEMPO / PITCH".into(),
        knobs: vec![k("Beat.Mode", "MODE", "Sync", 1.0), k("Beat.Bpm", "BPM", "120.00", 120.0), k("Beat.Root", "ROOT", "A1", 45.0)],
    });
    press(&mut s, &v, "BUTTON_SAMPLE");
    press(&mut s, &v, "BUTTON_RIGHT");
    press(&mut s, &v, "BUTTON_RIGHT");
    assert!(s.screen_text(&v).iter().any(|t| t == "TEMPO / PITCH"));
    assert_eq!(s.event(&Event::Knob(1, 0.01), &v, Instant::now()), [Action::SamplingKnob { page: 2, knob: 1, value: 121.0 }]);
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
    assert!(s.screen_text(&v).iter().any(|t| t == "TO PROJECT"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::SamplingCall(SamplingCall::ScaleBpm(true))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::SamplingCall(SamplingCall::ScaleBpm(false))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::SamplingCall(SamplingCall::ToProject)]);
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, Instant::now());
    // Without SHIFT, ANALYZE beside the edit functions: its tempo and root heard again.
    assert!(s.screen_text(&v).iter().any(|t| t == "ANALYZE"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::SamplingCall(SamplingCall::Reanalyze)]);
    // The edit functions as ever.
    press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(s.screen_text(&v).iter().any(|t| t == "NORMALIZE"));
    // Back past the first: the New Sampler's own, last. TO SAMPLER (the warp ones are
    // held back for now).
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    assert!(s.screen_text(&v).iter().any(|t| t == "TO SAMPLER"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::Convert)]);
    press(&mut s, &v, "BUTTON_SCREEN_5");
    assert!(!s.screen_text(&v).iter().any(|t| t == "CLEAR WARP"));
    press(&mut s, &v, "BUTTON_SCREEN_6");
    // A plain Sampler's zone converts the other way.
    v.sampling.pages[1].pop();
    assert!(s.screen_text(&v).iter().any(|t| t == "TO SAMPLER PREVIEW"));
}

/// A zone with stem lanes: on EDIT's STEMS knob page the knobs are the lanes' levels,
/// display buttons 5-8 mute them and, with SHIFT, solo them.
#[test]
fn stem_lanes_have_their_mutes_on_the_display_buttons() {
    use deckard_model::sampling_view::LaneView;
    let (mut s, mut v) = (Surface::new(), sampled(1));
    let lane =
        |lane: usize, name: &str| LaneView { lane, name: name.into(), heard: true, detail: vec![(-0.2, 0.2); 480], ..Default::default() };
    v.sampling.sample.as_mut().unwrap().lanes = vec![lane(0, "DRUMS"), lane(1, "VOCALS"), lane(3, "LEADS")];
    v.sampling.pages[1].push(KnobPage {
        name: "STEMS".into(),
        knobs: vec![SamplingKnob {
            key: "Stem.Gain0".into(),
            name: "DRUMS".into(),
            text: "+0.0 dB".into(),
            value: 0.0,
            min: -60.0,
            max: 6.0,
            step: 0.5,
            turn: 0.01,
        }],
    });
    press(&mut s, &v, "BUTTON_SAMPLE");
    // Off the STEMS page the buttons are the edit functions'.
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::Edit(1))], "APPLY (TRUNCATE)");
    press(&mut s, &v, "BUTTON_RIGHT");
    press(&mut s, &v, "BUTTON_RIGHT");
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "STEMS") && text.iter().any(|t| t == "LEADS"), "{text:?}");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::SamplingCall(SamplingCall::LaneMute(0))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::SamplingCall(SamplingCall::LaneMute(3))], "the third shown is Leads");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty(), "no fourth lane");
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::SamplingCall(SamplingCall::LaneSolo(1))]);
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, Instant::now());
    assert_eq!(s.event(&Event::Knob(0, -0.01), &v, Instant::now()), [Action::SamplingKnob { page: 2, knob: 0, value: -0.5 }]);
}

/// A New Sampler zone with stem lanes: three more edit functions set its root or tempo
/// as one stem alone has it; button 7 goes round the stems.
#[test]
fn a_stem_gives_the_root_or_tempo_from_the_edit_functions() {
    use deckard_model::sampling_view::LaneView;
    let (mut s, mut v) = (Surface::new(), sampled(1));
    let lane = |lane: usize, name: &str| LaneView { lane, name: name.into(), heard: true, ..Default::default() };
    let knob = |key: &str, text: &str| SamplingKnob {
        key: key.into(),
        name: key.into(),
        text: text.into(),
        value: 1.0,
        min: 0.0,
        max: 999.0,
        step: 1.0,
        turn: 0.01,
    };
    let tempo = KnobPage { name: "TEMPO / PITCH".into(), knobs: vec![knob("Beat.Mode", "Sync"), knob("Beat.Bpm", "120.00")] };
    v.sampling.pages[1].push(tempo);
    press(&mut s, &v, "BUTTON_SAMPLE");
    let shown = |s: &mut Surface, v: &_, t: &str| s.screen_text(v).iter().any(|x| x == t);
    // No stems: no such functions (back from the first: TO SAMPLER).
    press(&mut s, &v, "BUTTON_SCREEN_5");
    assert!(shown(&mut s, &v, "TO SAMPLER"));
    // With them: STEM ROOT, STEM TEMPO, STEM ANALYZE come before it.
    v.sampling.sample.as_mut().unwrap().lanes = vec![lane(0, "Drums"), lane(2, "Bass"), lane(3, "Leads")];
    assert!(shown(&mut s, &v, "STEM ROOT") && shown(&mut s, &v, "BASS"), "the bass first, for a root");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::LaneHear(2, true, false))]);
    press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(shown(&mut s, &v, "STEM TEMPO") && shown(&mut s, &v, "DRUMS"), "the drums first, for a tempo");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::LaneHear(0, false, true))]);
    press(&mut s, &v, "BUTTON_SCREEN_6");
    assert!(shown(&mut s, &v, "STEM ANALYZE") && shown(&mut s, &v, "BASS"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::LaneHear(2, true, true))]);
    press(&mut s, &v, "BUTTON_SCREEN_5");
    press(&mut s, &v, "BUTTON_SCREEN_5");
    // Button 7 goes round the stems there are: Leads, then Drums.
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
    assert!(shown(&mut s, &v, "LEADS"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::LaneHear(3, true, false))]);
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert!(shown(&mut s, &v, "DRUMS"));
    // The stems gone (cleared): the pick with them, and nothing breaks.
    v.sampling.sample.as_mut().unwrap().lanes.clear();
    assert!(!shown(&mut s, &v, "STEM ROOT"));
}

#[test]
fn record_starts_stops_and_cancels() {
    let (mut s, mut v) = (Surface::new(), sampled(0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert!(s.screen_text(&v).iter().any(|t| t == "START"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::RecordSample(RecordPress::Toggle)]);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_6").is_empty(), "DELETE: no take");
    v.sampling.record.recording = true;
    assert!(s.screen_text(&v).iter().any(|t| t == "STOP"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::RecordSample(RecordPress::Cancel)]);
    v.sampling.record.recording = false;
    (v.sampling.takes, v.sampling.take) = (2, Some(1));
    // SHIFT + 7: PREVIOUS (7 itself is TAKES).
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::Take { index: 0, delete: false }], "PREVIOUS");
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::Take { index: 1, delete: true }], "DELETE");
}

#[test]
fn the_slice_pads_pick_slices_and_the_buttons_edit_them() {
    let (mut s, v) = (Surface::new(), sampled(2));
    let now = Instant::now();
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(s.event(&Event::PadOn(2, 0.8), &v, now), [Action::SamplingCall(SamplingCall::Prehear(11_025, 22_050))]);
    assert!(s.event(&Event::PadOn(9, 0.8), &v, now).is_empty(), "no ninth slice");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::SamplingCall(SamplingCall::SplitSlice(1))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::SamplingCall(SamplingCall::RemoveSlice(1))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::SamplingCall(SamplingCall::ClearSlices)]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::ApplySlices)]);
    // The Slicer page: Split's SLICES on knob 2.
    assert_eq!(s.event(&Event::Knob(1, 0.01), &v, now), [Action::SamplingKnob { page: 0, knob: 1, value: 1.0 }]);
}

/// A slice's START and END stop at the slices beside it, and turn back from there at
/// once: a turn past the neighbour is not counted.
#[test]
fn a_slice_edge_turned_past_its_neighbour_turns_back_at_once() {
    let (mut s, mut v) = (Surface::new(), sampled(2));
    let now = Instant::now();
    press(&mut s, &v, "BUTTON_SAMPLE");
    s.event(&Event::PadOn(2, 0.8), &v, now);
    press(&mut s, &v, "BUTTON_RIGHT");
    // (Slice 2's END is the third marker, a frame before the fourth already.)
    v.sampling.sample.as_mut().unwrap().slices[2] = 33_074;
    for _ in 0..3 {
        assert!(s.event(&Event::Knob(3, 0.01), &v, now).is_empty(), "END is at the next slice");
    }
    assert_eq!(s.event(&Event::Knob(3, -0.01), &v, now), [Action::SamplingCall(SamplingCall::MoveSlice(2, 33_074 - 441))]);
    // START the same, against the slice before.
    v.sampling.sample.as_mut().unwrap().slices[1] = 1;
    for _ in 0..3 {
        assert!(s.event(&Event::Knob(2, -0.01), &v, now).is_empty(), "START is at the slice before");
    }
    assert_eq!(s.event(&Event::Knob(2, 0.01), &v, now), [Action::SamplingCall(SamplingCall::MoveSlice(1, 1 + 441))]);
}

#[test]
fn the_slice_pads_catch_keep_and_key_shift() {
    let (mut s, mut v) = (Surface::new(), sampled(2));
    let now = Instant::now();
    let call = |c| vec![Action::SamplingCall(c)];
    let mode = |v: &mut View, m: &str| v.sampling.slice[0].text = m.into();
    press(&mut s, &v, "BUTTON_SAMPLE");
    // Manual, the sample playing: an empty pad drops a slice there; one with a slice plays it.
    mode(&mut v, "Manual");
    assert!(s.event(&Event::PadOn(9, 0.8), &v, now).is_empty(), "nothing plays: nothing caught");
    v.sampling.sample.as_mut().unwrap().playhead = Some(5000);
    assert_eq!(s.event(&Event::PadOn(9, 0.8), &v, now), call(SamplingCall::CatchSlice(false)));
    assert_eq!(s.event(&Event::PadOn(2, 0.8), &v, now), call(SamplingCall::Prehear(11_025, 22_050)));
    // SHIFT + a pad is the shortcut printed under it, as on every page: undo, redo...
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
    assert_eq!(s.event(&Event::PadOn(1, 0.8), &v, now), [Action::Edit("undo")]);
    assert_eq!(s.event(&Event::PadOn(2, 0.8), &v, now), [Action::Edit("redo")]);
    assert_eq!(s.event(&Event::PadOn(12, 0.8), &v, now), [Action::Edit("paste")]);
    assert!(!s.screen_text(&v).iter().any(|t| t == "KEEP"), "Manual keeps none");
    // SHIFT + display 5: the focused slice key shifted. No RE-ROLL outside Random.
    assert!(s.screen_text(&v).iter().any(|t| t == "KEY SHIFT"));
    assert!(!s.screen_text(&v).iter().any(|t| t == "RE-ROLL"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), call(SamplingCall::KeyShift(1)));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_6").is_empty());
    // Find and Random: SHIFT + display 8 keeps the focused slice (the pad last pressed).
    for m in ["Find", "Random"] {
        mode(&mut v, m);
        assert!(s.screen_text(&v).iter().any(|t| t == "KEEP"), "{m}");
        assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), call(SamplingCall::KeepSlice(1)), "{m}");
        assert_eq!(s.event(&Event::PadOn(1, 0.8), &v, now), [Action::Edit("undo")], "{m}");
    }
    assert!(s.screen_text(&v).iter().any(|t| t == "RE-ROLL"));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), call(SamplingCall::Reroll));
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, now);
    assert!(s.event(&Event::PadOn(9, 0.8), &v, now).is_empty(), "Random: no catching");
    // A kept slice's pad is lit as the focused one is.
    let lit = |s: &mut Surface, v: &View, pad: &str| s.leds(v).get(pad);
    let dim = lit(&mut s, &v, "LED_PAD_4");
    v.sampling.sample.as_mut().unwrap().kept = vec![3];
    assert_ne!(lit(&mut s, &v, "LED_PAD_4"), dim, "kept: bright");
    // The focused slice kept already: the button lets it go.
    v.sampling.sample.as_mut().unwrap().kept = vec![1];
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
    assert!(s.screen_text(&v).iter().any(|t| t == "UNKEEP"));
}

#[test]
fn the_slice_pads_bank() {
    let (mut s, mut v) = (Surface::new(), sampled(2));
    let now = Instant::now();
    press(&mut s, &v, "BUTTON_SAMPLE");
    // (Pad 16 is dark wherever this counts: lit pads are the ones unlike it.)
    let lit = |s: &mut Surface, v: &View| {
        let leds = s.leds(v);
        (1..=16).filter(|i| leds.get(&format!("LED_PAD_{i}")) != leds.get("LED_PAD_16")).count()
    };
    // Few slices: one bank, no button.
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
    assert!(s.screen_text(&v).iter().any(|t| t == "BANK 1/1"));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty());
    // Forty: three banks, the last of eight (pad 16 dark there, as it is with few).
    v.sampling.sample.as_mut().unwrap().slices = (0..40).map(|k| k * 1000).collect();
    assert!(s.screen_text(&v).iter().any(|t| t == "BANK 1/3"));
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert!(s.screen_text(&v).iter().any(|t| t == "BANK 2/3"));
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, now);
    assert_eq!(s.event(&Event::PadOn(1, 0.8), &v, now), [Action::SamplingCall(SamplingCall::Prehear(16_000, 17_000))], "pad 1: slice 17");
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert!(s.screen_text(&v).iter().any(|t| t == "BANK 3/3"));
    assert_eq!(lit(&mut s, &v), 8, "the last bank's eight");
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, now);
    assert!(s.event(&Event::PadOn(9, 0.8), &v, now).is_empty(), "no slice 41");
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, now);
    press(&mut s, &v, "BUTTON_SCREEN_7");
    assert!(s.screen_text(&v).iter().any(|t| t == "BANK 1/3"), "round to the first");
    // On the last bank when the slices become few: the pads show the ones there are.
    press(&mut s, &v, "BUTTON_SCREEN_7");
    press(&mut s, &v, "BUTTON_SCREEN_7");
    v.sampling.sample.as_mut().unwrap().slices = (0..4).map(|k| k * 1000).collect();
    assert_eq!(lit(&mut s, &v), 4);
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, now);
    assert_eq!(s.event(&Event::PadOn(2, 0.8), &v, now), [Action::SamplingCall(SamplingCall::Prehear(1000, 2000))]);
}

#[test]
fn the_zone_buttons_go_through_the_zones() {
    let (mut s, mut v) = (Surface::new(), sampled(3));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty(), "NEXT: one zone");
    v.sampling.sample.as_mut().unwrap().zones.push(((60, 127), (0, 127)));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::FocusZone(1))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::SamplingCall(SamplingCall::RemoveZone(0))]);
}

/// C49: armed and waiting (Detect), WAITING flashes, with no error (the scripts have no
/// `os` library: the time is `deckard.now()`).
#[test]
fn waiting_to_record_flashes_start() {
    let (mut s, mut v) = (Surface::new(), sampled(0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    v.sampling.record.waiting = true;
    let lit: std::collections::HashSet<u8> = (0..40)
        .map(|i| {
            s.tick(&v, Instant::now() + std::time::Duration::from_millis(i * 25));
            s.leds(&v).get("LED_SCREEN_BUTTON_5").unwrap()
        })
        .collect();
    assert_eq!(s.error(), None);
    assert!(lit.len() > 1, "flashing: {lit:?}");
    assert!(s.screen_text(&v).iter().any(|t| t == "WAITING"));
}

/// With no sample to work on, EDIT, SLICE and ZONE say why (C64): what the sound
/// plays instead. RECORD has nothing to say: it makes one.
#[test]
fn a_sound_with_no_sample_says_so() {
    let mut s = Surface::new();
    let without = |tab: usize| {
        let mut v = sampled(tab);
        v.sampling.sample = None;
        v.sampling.no_sample = Some(NoSample { title: "NOT A SAMPLE".into(), detail: "Massive X is an instrument".into() });
        v
    };
    press(&mut s, &without(1), "BUTTON_SAMPLE");
    for tab in 1..=3 {
        let text = s.screen_text(&without(tab));
        for want in ["NOT A SAMPLE", "Massive X is an instrument"] {
            assert!(text.iter().any(|t| t == want), "tab {tab}: {want} in {text:?}");
        }
    }
    let text = s.screen_text(&without(0));
    assert!(!text.iter().any(|t| t == "NOT A SAMPLE"), "{text:?}");
}

/// With no sample there is only RECORD to go to: EDIT, SLICE and ZONE aren't on the
/// tab bar and their buttons do nothing (as Maschine has it). A tab left open still
/// says why it is empty.
#[test]
fn a_sound_with_no_sample_has_record_only() {
    let mut s = Surface::new();
    let mut v = sampled(1);
    v.sampling.sample = None;
    v.sampling.no_sample = Some(NoSample { title: "NO SAMPLE".into(), detail: "Record or load one".into() });
    press(&mut s, &v, "BUTTON_SAMPLE");
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "RECORD"), "{text:?}");
    assert!(!text.iter().any(|t| t == "EDIT" || t == "SLICE" || t == "ZONE"), "{text:?}");
    assert!(text.iter().any(|t| t == "NO SAMPLE"), "{text:?}");
    for b in ["BUTTON_SCREEN_2", "BUTTON_SCREEN_3", "BUTTON_SCREEN_4"] {
        assert!(press(&mut s, &v, b).is_empty(), "{b}");
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_1"), [Action::SamplingTab(0)]);
    for led in ["LED_SCREEN_2", "LED_SCREEN_3", "LED_SCREEN_4"] {
        assert_eq!(s.leds(&v).get(led), s.leds(&v).get("LED_SCREEN_6"), "{led} is dark, as an empty button");
    }
}

/// `sampled(tab)` with `n` layers, the LAYERS tab's pages, and layer `focus` focused.
fn layered(tab: usize, n: usize, focus: usize) -> View {
    use deckard_model::sampling_view::{LayerView, MorphView};
    let mut v = sampled(tab);
    let knob = |key: &str, name: &str, text: &str, value: f64, (min, max): (f64, f64), step: f64| SamplingKnob {
        key: key.into(),
        name: name.into(),
        text: text.into(),
        value,
        min,
        max,
        step,
        turn: 0.01,
    };
    v.sampling.pages[4] = vec![
        KnobPage { name: "LAYER".into(), knobs: vec![knob("Layer.Pan", "PAN", "C", 0.0, (-1.0, 1.0), 0.01)] },
        KnobPage {
            name: "MORPH".into(),
            knobs: vec![
                knob("Morph.On", "MORPH", "On", 1.0, (0.0, 1.0), 1.0),
                knob("Morph.Position", "POSITION", "0 %", 0.0, (0.0, 1.0), 0.005),
                knob("Morph.Rate", "RATE", "8 bars", 7.0, (0.0, 108.0), 1.0),
                knob("Morph.Shape", "SHAPE", "Round", 0.0, (0.0, 1.0), 1.0),
                knob("Morph.Depth", "DEPTH", "-", 1.0, (1.0, 1.0), 0.01),
                knob("Morph.Reset", "RESET", "On", 1.0, (0.0, 1.0), 1.0),
            ],
        },
    ];
    let s = v.sampling.sample.as_mut().unwrap();
    s.slices = Vec::new();
    s.layers = (0..n)
        .map(|k| LayerView {
            name: format!("Layer {}.wav", k + 1),
            heard: true,
            gain: 0.5,
            level: "-6.0 dB".into(),
            window: [0.0, 0.25, 0.5, 0.75],
            envelope: [0.005, 0.0, 1.0, 0.05],
            detail: vec![(-0.5, 0.5); 480],
            ..Default::default()
        })
        .collect();
    s.layer = focus;
    s.layered = true;
    s.morph = Some(MorphView { on: true, position: 0.3, round: true, power: false });
    v.sampling.sampler = Some(2);
    v
}

/// In Layers, display button 3 is LAYERS where SLICE was (a sound in Layers has no
/// slices), and button 4 is ZONE alone: no button with two tabs on it.
#[test]
fn button_three_is_layers_in_layers() {
    let (mut s, v) = (Surface::new(), layered(3, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_3"), [Action::SamplingTab(4)]);
    let v = layered(4, 3, 0);
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "Layer 2.wav"), "{text:?}");
    // Button 4 is ZONE, from LAYERS and pressed again on ZONE.
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_4"), [Action::SamplingTab(3)]);
    assert_eq!(press(&mut s, &layered(3, 3, 0), "BUTTON_SCREEN_4"), [Action::SamplingTab(3)]);
    assert_eq!(press(&mut s, &layered(1, 3, 0), "BUTTON_SCREEN_3"), [Action::SamplingTab(4)]);
    // It is the mode that says so, not what the sound holds: in Layers without a sample.
    let mut empty = view();
    empty.sampling.sampler = Some(2);
    assert_eq!(press(&mut s, &empty, "BUTTON_SCREEN_3"), [Action::SamplingTab(4)]);
    // The same zones in Advanced: SLICE is there.
    let mut advanced = layered(3, 1, 0);
    advanced.sampling.sampler = Some(1);
    assert_eq!(press(&mut s, &advanced, "BUTTON_SCREEN_4"), [Action::SamplingTab(3)]);
    assert_eq!(press(&mut s, &advanced, "BUTTON_SCREEN_3"), [Action::SamplingTab(2)]);
    assert!(s.screen_text(&advanced).iter().any(|t| t == "SLICE"));
    // Without layers: SLICE is there.
    let (mut s, v) = (Surface::new(), sampled(3));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_4"), [Action::SamplingTab(3)]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_3"), [Action::SamplingTab(2)]);
}

/// In Layers the tabs read RECORD, EDIT, LAYERS, ZONE: LAYERS before ZONE and no SLICE,
/// whichever tab shows. Elsewhere no LAYERS.
#[test]
fn the_tabs_say_layers_where_slice_was() {
    let (mut s, v) = (Surface::new(), layered(3, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let order = |s: &mut Surface, v: &View| {
        let text = s.screen_text(v);
        let at = |t: &str| text.iter().position(|x| x == t);
        (at("ZONE"), at("LAYERS"), at("SLICE"))
    };
    for tab in [0, 3, 4] {
        let (zone, layers, slice) = order(&mut s, &layered(tab, 3, 0));
        assert!(zone.is_some() && layers.is_some() && layers < zone, "tab {tab}: LAYERS, ZONE: {layers:?} {zone:?}");
        assert_eq!(slice, None, "tab {tab}");
    }
    // In Layers with no sample yet, too.
    let mut empty = view();
    empty.sampling.sampler = Some(2);
    assert!(order(&mut s, &empty).1.is_some());
    // The same zones in Advanced: no LAYERS.
    let mut advanced = layered(3, 1, 0);
    advanced.sampling.sampler = Some(1);
    assert_eq!(order(&mut s, &advanced).1, None);
    let (mut s, v) = (Surface::new(), sampled(3));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(order(&mut s, &v).1, None);
}

/// RECORD's button 8 is APPLY: lit, and the take's layer applied, only while one is
/// chosen. The pads' sixteen takes are those around the focused one.
#[test]
fn record_button_8_applies_a_takes_layer() {
    let (mut s, mut v) = (Surface::new(), sampled(0));
    (v.sampling.takes, v.sampling.take) = (20, Some(18));
    press(&mut s, &v, "BUTTON_SAMPLE");
    // Only in Layers.
    assert!(!s.screen_text(&v).iter().any(|t| t == "APPLY"), "Advanced has no APPLY");
    v.sampling.layer_pending = true;
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    v.sampling.layer_pending = false;
    v.sampling.sampler = Some(2);
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "APPLY") && !text.iter().any(|t| t.starts_with("BANK")), "{text:?}");
    let dark = s.leds(&v).get("LED_SCREEN_BUTTON_8");
    assert_ne!(dark, s.leds(&v).get("LED_SCREEN_BUTTON_6"), "nothing chosen: darker than DELETE");
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
    v.sampling.layer_pending = true;
    let lit = s.leds(&v).get("LED_SCREEN_BUTTON_8");
    assert!(lit != dark && lit != s.leds(&v).get("LED_SCREEN_BUTTON_6"), "chosen: lit, brighter than DELETE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::ApplyTakeLayer)]);
    // TAKES: the pads have takes 17 to 20, the focused take's sixteen.
    press(&mut s, &v, "BUTTON_SCREEN_7");
    let now = Instant::now();
    assert_eq!(s.event(&Event::PadOn(3, 0.8), &v, now), [Action::Take { index: 18, delete: false }]);
    assert!(s.event(&Event::PadOn(5, 0.8), &v, now).is_empty(), "no 21st take");
    assert_eq!(s.leds(&v).get("LED_PAD_3"), Some(deckard_mk3::leds::palette(16, 4)), "the focused take bright");
}

/// A mode change that loses the sound's changes asks on the displays: 7 CANCEL, 8 OK,
/// and nothing else acts.
#[test]
fn the_mode_change_is_confirmed_on_the_displays() {
    let (mut s, mut v) = (Surface::new(), layered(0, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    v.sampling.sampler_ask = Some(1);
    let text = s.screen_text(&v);
    for want in ["Changing the mode loses", "all changes to this sound.", "CANCEL", "OK", "TYPE: ADVANCED"] {
        assert!(text.iter().any(|t| t == want), "{want}: {text:?}");
    }
    assert!(!text.iter().any(|t| t == "START" || t == "RECORD"), "{text:?}");
    for name in ["BUTTON_SCREEN_1", "BUTTON_SCREEN_4", "BUTTON_SCREEN_5", "BUTTON_SCREEN_6", "BUTTON_RIGHT"] {
        assert!(press(&mut s, &v, name).is_empty(), "{name}");
    }
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::SamplingCall(SamplingCall::SamplerAnswer(false))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::SamplerAnswer(true))]);
    let leds = s.leds(&v);
    assert_ne!(leds.get("LED_SCREEN_BUTTON_8"), leds.get("LED_SCREEN_BUTTON_1"), "OK lit, the tabs dark");
    assert_eq!(leds.get("LED_SCREEN_BUTTON_1"), leds.get("LED_SCREEN_BUTTON_5"));
    // Answered: the page is as it was.
    v.sampling.sampler_ask = None;
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::SamplingTab(1)]);
}

/// TYPE (a Sampler Preview's mode) is RECORD's knob 5, on the right display, on the
/// first knob page only; knobs 1 to 4 are RECORDING's as ever.
#[test]
fn type_is_record_knob_five_on_the_first_page() {
    let (mut s, mut v) = (Surface::new(), layered(0, 3, 0));
    let now = Instant::now();
    let knob = |key: &str, name: &str, text: &str, value: f64| SamplingKnob {
        key: key.into(),
        name: name.into(),
        text: text.into(),
        value,
        min: 0.0,
        max: 2.0,
        step: 1.0,
        turn: 0.01,
    };
    v.sampling.pages[0] = vec![
        KnobPage { name: "RECORDING".into(), knobs: vec![knob("Mode", "MODE", "Detect", 0.0), knob("Type", "TYPE", "Layers", 2.0)] },
        KnobPage { name: "INPUT".into(), knobs: vec![knob("Source", "SOURCE", "Ext. Ster.", 0.0)] },
    ];
    press(&mut s, &v, "BUTTON_SAMPLE");
    let text = s.screen_text(&v);
    let at = |t: &str| text.iter().position(|x| x == t).unwrap_or_else(|| panic!("{t}: {text:?}"));
    assert!(at("MODE") < at("TYPE") && at("TYPE") < at("Layers"), "{text:?}");
    assert_eq!(text.iter().filter(|t| *t == "TYPE").count(), 1, "once, not among the left display's: {text:?}");
    assert_eq!(s.event(&Event::Knob(4, -0.01), &v, now), [Action::SamplingKnob { page: 0, knob: 1, value: 1.0 }]);
    assert!(s.event(&Event::Knob(1, -0.01), &v, now).is_empty(), "not knob 2");
    // While it asks, only TYPE turns.
    v.sampling.sampler_ask = Some(1);
    assert!(s.event(&Event::Knob(0, 0.01), &v, now).is_empty());
    assert_eq!(s.event(&Event::Knob(4, 0.01), &v, now), [Action::SamplingKnob { page: 0, knob: 1, value: 2.0 }]);
    v.sampling.sampler_ask = None;
    // The second page: no TYPE.
    press(&mut s, &v, "BUTTON_RIGHT");
    assert!(!s.screen_text(&v).iter().any(|t| t == "TYPE"));
    assert!(s.event(&Event::Knob(4, -0.01), &v, now).is_empty());
    if let Some(out) = std::env::var_os("DECKARD_TYPE_SHOT") {
        press(&mut s, &v, "BUTTON_LEFT");
        let px = s.picture(&v);
        let mut e = png::Encoder::new(std::fs::File::create(out).unwrap(), crate::screen::WIDTH as u32, crate::screen::HEIGHT as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&px.concat()).unwrap();
    }
}

/// (Review) A take on no layer shown (RECORD and EDIT only): display button 3 is still
/// LAYERS, and there is no ZONE.
#[test]
fn layers_is_a_button_away_from_a_take() {
    let (mut s, mut v) = (Surface::new(), layered(1, 3, 0));
    v.sampling.sample.as_mut().unwrap().take = true;
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_3"), [Action::SamplingTab(4)]);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_4").is_empty());
    assert!(!s.screen_text(&v).iter().any(|t| t == "ZONE"));
}

/// On LAYERS, display buttons 5 to 8 mute the four layers shown (those with the focused
/// one), SHIFT solos; SHIFT + 1 removes the focused layer, SHIFT + 2 spreads them.
#[test]
fn layers_buttons_mute_solo_remove_spread() {
    let (mut s, v) = (Surface::new(), layered(4, 6, 1));
    press(&mut s, &v, "BUTTON_SAMPLE");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::SamplingCall(SamplingCall::LayerMute(0))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::SamplingCall(SamplingCall::LayerMute(3))]);
    // The focused layer among 5 to 8: those are the four shown, and only two are there.
    let v = layered(4, 6, 4);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_6"), [Action::SamplingCall(SamplingCall::LayerMute(5))]);
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty(), "no seventh layer");
    s.event(&Event::Button("BUTTON_SHIFT", true), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_5"), [Action::SamplingCall(SamplingCall::LayerSolo(4))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_1"), [Action::SamplingCall(SamplingCall::RemoveLayer(4))]);
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::SamplingCall(SamplingCall::SpreadLayers)]);
    let text = s.screen_text(&v);
    assert!(text.iter().any(|t| t == "REMOVE") && text.iter().any(|t| t == "SPREAD"), "{text:?}");
    s.event(&Event::Button("BUTTON_SHIFT", false), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_1"), [Action::SamplingTab(0)], "without SHIFT: RECORD");
}

/// Knob 7 steps the focused layer; knob 8 is its level; knobs 1 to 6 are the page's.
#[test]
fn knob_seven_picks_the_layer_and_eight_its_level() {
    let (mut s, v) = (Surface::new(), layered(4, 3, 1));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let now = Instant::now();
    assert_eq!(s.event(&Event::Knob(6, 0.1), &v, now), [Action::SamplingCall(SamplingCall::FocusLayer(2))]);
    assert_eq!(s.event(&Event::Knob(6, -0.1), &v, now), [Action::SamplingCall(SamplingCall::FocusLayer(0))]);
    assert!(s.event(&Event::Knob(6, 0.1), &layered(4, 3, 2), now).is_empty(), "the last layer");
    match s.event(&Event::Knob(7, 0.01), &v, now).as_slice() {
        [Action::SamplingCall(SamplingCall::LayerLevel(g))] => assert!((g - 0.505).abs() < 1e-9, "{g}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(s.event(&Event::Knob(0, 0.01), &v, now), [Action::SamplingKnob { page: 0, knob: 0, value: 0.01 }]);
    // MORPH's page: six knobs, the sixth RESET.
    press(&mut s, &v, "BUTTON_RIGHT");
    let text = s.screen_text(&v);
    for want in ["MORPH", "POSITION", "RATE", "bars", "DEPTH", "RESET", "LAYER", "2/3", "LEVEL", "-6.0"] {
        assert!(text.iter().any(|t| t == want), "{want}: {text:?}");
    }
    assert_eq!(s.event(&Event::Knob(5, -0.01), &v, now), [Action::SamplingKnob { page: 1, knob: 5, value: 0.0 }]);
    // DEPTH in Round doesn't turn.
    assert!(s.event(&Event::Knob(4, 0.05), &v, now).is_empty());
    // (DECKARD_LAYERS_SHOT=<file>: both screens, to look at.)
    if let Some(out) = std::env::var_os("DECKARD_LAYERS_SHOT") {
        let mut v = layered(4, 6, 1);
        let l = &mut v.sampling.sample.as_mut().unwrap().layers;
        for (k, layer) in l.iter_mut().enumerate() {
            let c = (k as f64 + 0.5) / 6.0;
            layer.window = [c - 0.25, c, c, c + 0.25];
        }
        l[2].heard = false;
        l[2].mute = true;
        let px = s.picture(&v);
        let mut e = png::Encoder::new(std::fs::File::create(out).unwrap(), crate::screen::WIDTH as u32, crate::screen::HEIGHT as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&px.concat()).unwrap();
    }
}

/// On LAYERS each layer shown has its envelope drawn over its waveform (as the window
/// has): a longer attack changes that layer's row and no other.
#[test]
fn a_layers_envelope_is_drawn_over_it() {
    let (mut s, v) = (Surface::new(), layered(4, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let before = s.picture(&v);
    let mut slow = layered(4, 3, 0);
    slow.sampling.sample.as_mut().unwrap().layers[1].envelope = [2.0, 0.5, 0.4, 1.0];
    let after = s.picture(&slow);
    // (The four rows are 36 high from y 60, on the right display.)
    let changed = |y0: usize| {
        (y0..y0 + 36)
            .flat_map(|y| (480..960).map(move |x| (x, y)))
            .filter(|&(x, y)| before[y * crate::screen::WIDTH + x] != after[y * crate::screen::WIDTH + x])
            .count()
    };
    assert!(changed(96) > 20, "layer 2's envelope moved: {}", changed(96));
    assert_eq!((changed(60), changed(132)), (0, 0), "the others' didn't");
}

/// With the morph off, LAYERS' left display is the focused layer's envelope, large
/// (the windows on the morph mean nothing then); with it on, the windows as ever.
#[test]
fn morph_off_shows_the_focused_layers_envelope_on_the_left() {
    let (mut s, v) = (Surface::new(), layered(4, 3, 1));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let with = |on: bool, env: [f64; 4], focus: usize| {
        let mut v = layered(4, 3, focus);
        let smp = v.sampling.sample.as_mut().unwrap();
        smp.morph.as_mut().unwrap().on = on;
        smp.layers[1].envelope = env;
        v
    };
    // (The left display's picture, between the bars and the knobs.)
    let left = |s: &mut Surface, v: &View| -> Vec<[u8; 4]> {
        let px = s.picture(v);
        (60..204).flat_map(|y| px[y * crate::screen::WIDTH..y * crate::screen::WIDTH + 480].to_vec()).collect()
    };
    let (quick, slow) = ([0.005, 0.0, 1.0, 0.05], [2.0, 0.5, 0.4, 1.0]);
    assert_ne!(left(&mut s, &with(false, quick, 1)), left(&mut s, &with(false, slow, 1)), "the focused layer's envelope");
    assert_eq!(left(&mut s, &with(false, quick, 0)), left(&mut s, &with(false, slow, 0)), "not another layer's");
    assert_eq!(left(&mut s, &with(true, quick, 1)), left(&mut s, &with(true, slow, 1)), "morph on: the windows");
    let text = s.screen_text(&with(false, slow, 1));
    assert!(text.iter().any(|t| t == "ENVELOPE 2") && !text.iter().any(|t| t == "MORPH OFF"), "{text:?}");
}

/// A layer that plays has its playhead on its own row's waveform (680 to 869 across),
/// where it is in the sample; one that doesn't has none.
#[test]
fn a_playing_layer_has_its_playhead_on_its_row() {
    let (mut s, v) = (Surface::new(), layered(4, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let before = s.picture(&v);
    let mut playing = layered(4, 3, 0);
    playing.sampling.sample.as_mut().unwrap().layers[2].head = Some(0.5);
    let after = s.picture(&playing);
    let changed: Vec<(usize, usize)> = (0..crate::screen::HEIGHT)
        .flat_map(|y| (0..crate::screen::WIDTH).map(move |x| (x, y)))
        .filter(|&(x, y)| before[y * crate::screen::WIDTH + x] != after[y * crate::screen::WIDTH + x])
        .collect();
    assert!(changed.len() >= 20, "a line down the row: {}", changed.len());
    assert!(changed.iter().all(|&(x, y)| x == 680 + 94 && (132..168).contains(&y)), "layer 3's row, half way: {changed:?}");
}

/// A layer that loops has a line at each loop point: on its row (680 to 869 across) on
/// the right display and, with the morph off and it focused, on the left display's
/// large waveform (8 to 471 across).
#[test]
fn a_looping_layer_has_its_loop_points_on_both_displays() {
    let (mut s, v) = (Surface::new(), layered(4, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let columns = |s: &mut Surface, morph: bool| -> std::collections::BTreeSet<usize> {
        let with = |looped: bool| {
            let mut v = layered(4, 3, 1);
            let smp = v.sampling.sample.as_mut().unwrap();
            smp.morph.as_mut().unwrap().on = morph;
            smp.layers[1].loop_points = looped.then_some((0.25, 0.75));
            v
        };
        let (before, after) = (s.picture(&with(false)), s.picture(&with(true)));
        (0..before.len()).filter(|&i| before[i] != after[i]).map(|i| i % crate::screen::WIDTH).collect()
    };
    let right = [680 + 47, 680 + 141];
    assert_eq!(columns(&mut s, true).into_iter().collect::<Vec<_>>(), right, "morph on: its row only");
    let left = [8 + 115, 8 + 347];
    assert_eq!(columns(&mut s, false).into_iter().collect::<Vec<_>>(), [left[0], left[1], right[0], right[1]], "morph off: both");
}

/// LAYERS leaves the pads to the sounds.
#[test]
fn the_pads_still_play_on_layers() {
    let (mut s, v) = (Surface::new(), layered(4, 3, 0));
    press(&mut s, &v, "BUTTON_SAMPLE");
    let layers = s.event(&Event::PadOn(2, 0.8), &v, Instant::now());
    let (mut s2, v2) = (Surface::new(), sampled(1));
    press(&mut s2, &v2, "BUTTON_SAMPLE");
    assert_eq!(layers, s2.event(&Event::PadOn(2, 0.8), &v2, Instant::now()), "as EDIT's");
    assert!(!layers.is_empty());
}
