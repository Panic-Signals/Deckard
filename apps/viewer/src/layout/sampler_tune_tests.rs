use super::{Act, Edit, value_entry};
use deckard_doc::Target;

const TUNE: Edit = Edit::Param(Target::Sampler(0, 0), "tune", -1.0, 1.0, 0.0);

fn semitones(act: Act) -> f64 {
    let Act::SetParam(Target::Sampler(0, 0), "tune", value) = act else { panic!("expected sampler tune") };
    value * 36.0
}

#[test]
fn sampler_tune_drag_snaps_unless_shift_is_held() {
    for pitch in [-12.2_f64, 3.7] {
        let amount = (0.5 + pitch / 72.0) as f32;
        assert_eq!(semitones(TUNE.drag_act(amount, false)), pitch.round());
        assert!((semitones(TUNE.drag_act(amount, true)) - pitch).abs() < 1e-5);
    }
}

#[test]
fn sampler_tune_entry_preserves_semitones_and_cents() {
    let app = crate::App::default();
    for (typed, expected) in [("-12", -12.0), ("+1.23", 1.23), ("40", 36.0), ("-40", -36.0)] {
        let act = value_entry::resolve(&app, value_entry::What::Edit(TUNE), typed, "+0.00").unwrap();
        assert!((semitones(act) - expected).abs() < 1e-10);
    }
}

#[test]
fn sampler_tune_encoders_step_and_fine_tune() {
    use deckard_lua_host::state::ControlRequest;
    let mut doc = deckard_doc::Document::new_project().unwrap();
    if doc.project().groups[0].sounds[0].slots.is_empty() {
        doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    }
    let mut app = crate::App { doc: Some(std::rc::Rc::new(std::cell::RefCell::new(doc))), ..Default::default() };
    app.chain_tab = super::ChainTab::Sound;
    app.slot = Some(0);
    app.sampler_page = 1;
    let doc = app.doc.clone().unwrap();
    let pitch = || doc.borrow().num(Target::Sampler(0, 0), "tune").unwrap() * 36.0;
    let turn = |inc, fine| ControlRequest::Turn { pos: 0, inc, fine };
    app.control_request(turn(0.01, false));
    assert!(pitch().abs() < 1e-5);
    app.control_request(turn(0.01, false));
    assert!((pitch() - 1.0).abs() < 1e-5);
    app.control_request(turn(-0.01, true));
    assert!((pitch() - 0.928).abs() < 1e-5);
    app.step_knob(0, -13, false);
    assert!((pitch() + 12.0).abs() < 1e-5);
    app.step_knob(0, 1, true);
    assert!((pitch() + 11.99).abs() < 1e-5);
    app.step_knob(0, 60, false);
    assert_eq!(pitch(), 36.0);
}
