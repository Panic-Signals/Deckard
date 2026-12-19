//! The Step Mod page of DECKARD's own controller layer (a step's pad held in Step
//! mode): the knobs write the held steps' modulation, a step's for that step alone
//! ([`deckard_surface::Action::StepMod`]).

use crate::layout::ChainTab;
use deckard_surface::Action as A;

fn app() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    doc.borrow_mut().add_slot(0, 0, 1, &deckard_doc::NewModule::Effect("Compressor")).unwrap();
    (app.group, app.sound, app.chain_tab, app.channel, app.slot) = (0, 0, ChainTab::Sound, false, Some(1));
    // (A pattern: Step mode's first step.)
    app.surface_step(0, 240, 100);
    app
}

/// The first knob shown that can be modulated.
fn knob(app: &mut crate::App) -> usize {
    let v = app.surface_view();
    v.control.knobs.iter().position(|k| k.as_ref().is_some_and(|k| k.modulatable)).expect("a knob to modulate")
}

fn points(app: &crate::App) -> Vec<(i64, f64)> {
    let d = app.doc.as_ref().unwrap().borrow();
    d.project().groups[0].patterns[0].mods.iter().map(|m| (m.position, (m.value * 1000.0).round() / 1000.0)).collect()
}

#[test]
fn a_held_steps_knob_writes_its_modulation() {
    let mut app = app();
    let k = knob(&mut app);
    let undo = app.doc.as_ref().unwrap().borrow().undo_labels().len();
    app.surface_act(A::StepModAt(Some((480, 240))));
    assert_eq!(app.surface_view().control.knobs[k].as_ref().unwrap().step_mod, None, "none yet");
    app.surface_act(A::StepMod { from: 0, length: 240, pads: 1 << 2, knob: k, inc: 0.25 });
    assert_eq!(app.surface_view().control.knobs[k].as_ref().unwrap().step_mod.as_deref(), Some("+25%"));
    // That step alone: back to none either side.
    assert_eq!(points(&app), [(479, 0.0), (480, 0.25), (719, 0.25), (720, 0.0)]);
    app.surface_act(A::StepMod { from: 0, length: 240, pads: 1 << 2 | 1 << 3, knob: k, inc: 0.25 });
    // (Step 4 starts where step 3's ended: at none.)
    assert_eq!(points(&app), [(479, 0.0), (480, 0.5), (719, 0.5), (720, 0.25), (959, 0.25), (960, 0.0)]);
    assert_eq!(app.surface_view().control.knobs[k].as_ref().unwrap().step_mod.as_deref(), Some("+50%"));
    // Let go: one undo step for it all.
    app.surface_act(A::StepModAt(None));
    assert_eq!(app.surface_view().control.knobs[k].as_ref().unwrap().step_mod, None);
    assert_eq!(app.doc.as_ref().unwrap().borrow().undo_labels().len(), undo + 1);
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    assert!(points(&app).is_empty());
}

/// With Auto-write on, each knob that can be modulated shows its modulation where the
/// song is (stopped: the focused pattern's start), as a percentage (C31).
#[test]
fn auto_write_shows_each_knobs_modulation() {
    let mut app = app();
    let k = knob(&mut app);
    let auto_mod = |app: &mut crate::App| app.surface_view().control.knobs[k].as_ref().unwrap().auto_mod.clone();
    assert_eq!(auto_mod(&mut app), None, "AUTO off");
    app.auto_write = true;
    assert_eq!(auto_mod(&mut app).as_deref(), Some("0%"), "none written");
    app.surface_act(A::StepModAt(Some((0, 240))));
    app.surface_act(A::StepMod { from: 0, length: 240, pads: 1, knob: k, inc: 0.25 });
    app.surface_act(A::StepModAt(None));
    assert_eq!(auto_mod(&mut app).as_deref(), Some("+25%"));
    let v = app.surface_view();
    assert!(v.control.knobs.iter().flatten().filter(|k| !k.modulatable).all(|k| k.auto_mod.is_none()));
}

/// Touch Auto-write (HARDWARE ▸ AUTO-WRITE): a knob held with Auto-write on while the song
/// plays writes its modulation, though it isn't turned.
#[test]
fn a_touched_knob_writes_with_touch_auto_write() {
    let mut app = app();
    let k = knob(&mut app);
    app.auto_write = true;
    let head = Some((deckard_engine::Mode::Scene(0), 100.0));
    app.touch_write_at(k, head);
    assert!(app.mod_takes.is_empty(), "Touch Auto-write off");
    app.settings.touch_auto_write = true;
    app.touch_write_at(k, None);
    assert!(app.mod_takes.is_empty(), "stopped");
    app.touch_write_at(k, head);
    assert!(!app.mod_takes.is_empty(), "writing");
}

/// Automated knobs show an indicator on the MK3 whether playing or stopped, and
/// ERASE + tapping the knob deletes the automation and removes the indicator.
#[test]
fn automated_knobs_show_an_indicator_and_erase_tap_removes_it() {
    use deckard_mk3::Event as E;
    let mut app = app();
    let k = knob(&mut app);
    let mut s = deckard_surface::Surface::new();
    let now = std::time::Instant::now();

    let v0 = app.surface_view();
    assert!(!v0.control.knobs[k].as_ref().unwrap().modulated, "unmodulated at first");
    let before = s.picture(&v0);

    // Record step modulation on knob `k` (while stopped).
    app.surface_act(A::StepModAt(Some((0, 240))));
    app.surface_act(A::StepMod { from: 0, length: 240, pads: 1, knob: k, inc: 0.25 });
    app.surface_act(A::StepModAt(None));

    let v1 = app.surface_view();
    assert!(v1.control.knobs[k].as_ref().unwrap().modulated, "modulated while stopped");
    let with_ind = s.picture(&v1);
    assert_ne!(before, with_ind, "MK3 screen draws the indicator");

    // Switching to a new empty pattern hides the indicator; switching back shows it.
    app.surface_act(A::NewPatternIn(0));
    app.surface_act(A::PickPattern(1));
    assert!(!app.surface_view().control.knobs[k].as_ref().unwrap().modulated, "empty pattern has no indicator");
    app.surface_act(A::PickPattern(0));
    assert!(app.surface_view().control.knobs[k].as_ref().unwrap().modulated, "modulated pattern shows indicator");

    // ERASE + tap knob on the MK3 deletes the automation in one undo step and removes the indicator.
    let cap: &'static str = ["CAP_1", "CAP_2", "CAP_3", "CAP_4", "CAP_5", "CAP_6", "CAP_7", "CAP_8"][k];
    let undo_before = app.doc.as_ref().unwrap().borrow().undo_labels().len();
    let v = app.surface_view();
    s.event(&E::Button("ERASE", true), &v, now);
    let acts = s.event(&E::Button(cap, true), &v, now);
    assert_eq!(acts, [A::EraseKnob(k)]);
    for a in acts {
        app.surface_act(a);
    }
    s.event(&E::Button(cap, false), &app.surface_view(), now);
    s.event(&E::Button("ERASE", false), &app.surface_view(), now);

    assert!(points(&app).is_empty(), "modulation deleted");
    assert_eq!(app.doc.as_ref().unwrap().borrow().undo_labels().len(), undo_before + 1, "one undo step");
    let v2 = app.surface_view();
    assert!(!v2.control.knobs[k].as_ref().unwrap().modulated, "indicator cleared");
    assert_eq!(s.picture(&v2), before, "MK3 screen back to unmodulated");

    // Undo brings the modulation and indicator back; SHIFT + pad 10 (Clear Auto) clears the pattern's.
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo());
    assert!(app.surface_view().control.knobs[k].as_ref().unwrap().modulated);
    app.surface_act(A::Edit("clear_modulation"));
    assert!(!app.surface_view().control.knobs[k].as_ref().unwrap().modulated);
}

/// End-to-end on a real `App`: holding a step pad on the MK3 and turning the 4-D encoder
/// changes that step's note velocity in the document, displays the updated velocity in
/// the MK3 info bar, and keeps the step when released.
#[test]
fn holding_a_step_and_turning_4d_wheel_updates_note_velocity_and_screen() {
    use deckard_mk3::Event;

    let mut app = crate::App::default();
    app.new_project();
    let doc = app.doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        d.add_pattern(0, 0, "Pattern 1").unwrap();
        d.assign_pattern(0, 0, Some(0)).unwrap();
        d.add_note(
            0,
            0,
            deckard_model::Note {
                position: 0,
                length: 240,
                sound: 0,
                pitch: 60,
                velocity: 100,
                probability: 100,
                ratchet: Default::default(),
                expr: None,
            },
        )
        .unwrap();
    }
    app.grid = 240;

    let t0 = std::time::Instant::now();
    let at = |ms: u64| t0 + std::time::Duration::from_millis(ms);
    let send = |app: &mut crate::App, ev: Event, ms: u64| {
        let view = app.surface_view();
        let acts = app.surface.event(&ev, &view, at(ms));
        for a in acts {
            app.surface_act(a);
        }
    };

    let info_bar = |app: &mut crate::App| -> Vec<[u8; 4]> {
        let px = app.surface.picture(&app.surface_view());
        assert_eq!(app.surface.error(), None);
        let px = &px;
        (35..59).flat_map(|y| (0..480).map(move |x| px[y * 960 + x])).collect()
    };

    send(&mut app, Event::Button("BUTTON_STEP", true), 0);
    send(&mut app, Event::Button("BUTTON_STEP", false), 10);
    assert_eq!(app.surface.page(), "step");
    let before = info_bar(&mut app);

    // Hold pad 1 (tick 0, velocity 100) and turn 4-D wheel down 2 clicks (-10 -> 90).
    send(&mut app, Event::PadOn(1, 0.8), 20);
    send(&mut app, Event::Wheel(-2), 50);
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].velocity, 90);
    let at_90 = info_bar(&mut app);
    assert_ne!(before, at_90, "velocity readout appears in the info bar while turning");

    // SHIFT + wheel up 1 click (+1 -> 91).
    send(&mut app, Event::Button("BUTTON_SHIFT", true), 70);
    send(&mut app, Event::Wheel(1), 80);
    send(&mut app, Event::Button("BUTTON_SHIFT", false), 90);
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].velocity, 91);
    let at_91 = info_bar(&mut app);
    assert_ne!(at_90, at_91, "velocity readout updates in the info bar as velocity changes");

    // Release pad 1 early (< 400 ms): the note stays in the pattern at velocity 91.
    send(&mut app, Event::PadOff(1), 120);
    let d = doc.borrow();
    let notes = &d.project().groups[0].patterns[0].notes;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].velocity, 91);
    assert_eq!(app.surface.error(), None);
}
