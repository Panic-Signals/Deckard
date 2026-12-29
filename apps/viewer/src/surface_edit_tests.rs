//! SHIFT + a pad on DECKARD's own controller layer: the edits printed on the pads
//! ([`deckard_surface::Action::Edit`]) and SHIFT + ERASE + a pad
//! ([`deckard_surface::Action::ResetSound`]).

use deckard_surface::Action as A;

fn app() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    app
}

fn notes(app: &crate::App) -> usize {
    let d = app.doc.as_ref().unwrap().borrow();
    d.project().groups[app.group].patterns.get(app.pattern).map_or(0, |p| p.notes.len())
}

fn app_with_tone() -> (crate::App, tempfile::TempDir) {
    let app = app();
    let temp = tempfile::tempdir().unwrap();
    let tone = temp.path().join("tone.wav");
    let sample = deckard_engine::sample::Sample { rate: 44_100, frames: vec![[0.25; 2]; 256] };
    deckard_engine::edit::write_wav(&tone, &sample).unwrap();
    {
        let mut doc = app.doc.as_ref().unwrap().borrow_mut();
        doc.sampler_only(0, 0).unwrap();
        doc.set_zones(0, 0, &[crate::new_zone(&tone, sample.frames.len(), deckard_doc::ZoneFrom::Template)], "Load").unwrap();
        doc.rename(deckard_doc::Target::Sound(0, 0), "Test tone").unwrap();
    }
    (app, temp)
}

#[test]
fn mk3_duplicate_copies_the_pad_sound_without_copying_pattern_notes() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    let (mut app, _temp) = app_with_tone();
    app.surface_step(0, 240, 100);
    assert!(!app.surface_view().groups[0].sounds[1].used);

    let mut requests = Vec::new();
    let held = app.mk3_events(vec![Button("BUTTON_DUPLICATE", true), PadOn(1, 0.8), PadOff(1)], &mut requests);
    assert!(!held.route.play, "pads select the source silently while held");
    let released = app.mk3_events(vec![PadOn(2, 0.8), PadOff(2), Button("BUTTON_DUPLICATE", false)], &mut requests);
    assert!(released.route.play, "pads play normally after release");

    let view = app.surface_view();
    assert_eq!(view.groups[0].sounds[0].name, "Test tone");
    assert_eq!(view.groups[0].sounds[1].name, "Test tone");
    assert_eq!(notes(&app), 1);

    let mut project = app.doc.as_ref().unwrap().borrow().project().clone();
    project.groups[0].patterns[app.pattern].notes.clear();
    for sound in [0, 1] {
        let (mut engine, _) =
            deckard_engine::Engine::new(&project, None, 44_100, deckard_engine::Mode::Arrangement, &mut Default::default());
        engine.note_on(0, sound, 60, 100, 240);
        let mut samples = [0.0; 512];
        engine.process(&mut samples);
        assert!(samples.iter().any(|x| x.abs() > 0.001), "pad {} plays the tone", sound + 1);
    }
}

#[test]
fn mk3_pattern_display_button_four_copies_both_hits() {
    use deckard_mk3::Event::Button;
    let (mut app, _temp) = app_with_tone();
    app.surface_step(0, 240, 100);
    app.surface_step(480, 240, 100);
    let source = app.pattern;

    app.mk3_events(
        vec![
            Button("BUTTON_PATTERN", true),
            Button("BUTTON_SCREEN_4", true),
            Button("BUTTON_SCREEN_4", false),
            Button("BUTTON_PATTERN", false),
        ],
        &mut Vec::new(),
    );

    assert_ne!(app.pattern, source);
    let doc = app.doc.as_ref().unwrap().borrow();
    let mode = deckard_engine::Mode::Pattern(0, app.pattern);
    let timeline = deckard_engine::timeline(doc.project(), mode);
    assert_eq!(timeline.events.iter().map(|event| (event.tick, event.sound)).collect::<Vec<_>>(), [(0, 0), (480, 0)]);
    let rate = 44_100;
    let (mut engine, _) = deckard_engine::Engine::new(doc.project(), None, rate, mode, &mut Default::default());
    let second_hit = (480.0 / crate::PPQ as f64 * 60.0 / doc.project().tempo * f64::from(rate)).round() as usize;
    let mut audio = vec![0.0; (second_hit + 256) * 2];
    engine.process(&mut audio);
    for frame in [0, second_hit] {
        assert!(audio[frame * 2..(frame + 256) * 2].iter().any(|x| x.abs() > 0.001), "hit at frame {frame}");
    }
}

#[test]
fn the_shift_pads_undo_redo_copy_and_paste() {
    let mut app = app();
    app.surface_step(0, 240, 100);
    app.surface_step(240, 240, 100);
    assert_eq!(notes(&app), 2);
    app.surface_act(A::Edit("undo"));
    assert_eq!(notes(&app), 1);
    app.surface_act(A::Edit("redo"));
    assert_eq!(notes(&app), 2);
    app.surface_act(A::Edit("undo_step"));
    assert_eq!(notes(&app), 1);
    app.surface_act(A::Edit("redo_step"));
    assert_eq!(notes(&app), 2);
    // (The step's note is selected: copied, and pasted in.)
    app.surface_act(A::Edit("copy"));
    app.surface_act(A::Edit("paste"));
    assert_eq!(notes(&app), 3);
    app.surface_act(A::Edit("clear_modulation"));
    assert_eq!(notes(&app), 3, "the notes stay");
}

#[test]
fn shift_erase_and_a_pad_removes_its_sound() {
    let mut app = app();
    let name = |app: &crate::App| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[1].name.clone();
    app.doc.as_ref().unwrap().borrow_mut().rename(deckard_doc::Target::Sound(0, 1), "Kick").unwrap();
    assert_eq!(name(&app), "Kick");
    app.surface_act(A::ResetSound(1));
    assert_eq!(name(&app), "Sound 2", "Maschine's Reset");
}

#[test]
fn prob_lock_locks_the_focused_sounds_chances() {
    let mut app = app();
    app.sound = 2;
    app.surface_act(A::ProbLock(true));
    assert!(app.surface_view().groups[0].sounds[2].prob_locked);
    let p = app.doc.as_ref().unwrap().borrow().project().clone();
    let t = deckard_engine::timeline(&p, deckard_engine::Mode::Arrangement);
    assert_eq!(t.prob_locked, [(0, 2)], "the engine keeps its chances");
    app.surface_act(A::ProbLock(false));
    assert!(!app.surface_view().groups[0].sounds[2].prob_locked);
}

#[test]
fn a_double_tapped_knob_sets_the_selected_notes_to_100() {
    let mut app = app();
    app.surface_step(0, 240, 40);
    let note = |app: &crate::App| app.doc.as_ref().unwrap().borrow().project().groups[app.group].patterns[app.pattern].notes[0];
    app.surface_act(A::Events("probability", -30));
    assert_eq!((note(&app).velocity, note(&app).probability), (40, 70));
    app.surface_act(A::Events("velocity_to", 100));
    app.surface_act(A::Events("probability_to", 100));
    assert_eq!((note(&app).velocity, note(&app).probability), (100, 100));
}

/// The Settings page's metronome VOLUME and AUTOENABLE (C32): stepped, shown and kept.
#[test]
fn the_metronome_volume_and_autoenable_are_settings() {
    let mut app = app();
    assert_eq!((app.settings.metronome_volume, app.settings.metronome_auto), (100, false));
    app.surface_act(A::Setting("metronome_volume", 0, -10));
    app.surface_act(A::Setting("metronome_auto", 0, 1));
    assert_eq!((app.settings.metronome_volume, app.settings.metronome_auto), (90, true));
    let v = app.settings_view();
    assert_eq!(v.values.get("metronome_volume").map(String::as_str), Some("90%"));
    assert_eq!(v.values.get("metronome_auto").map(String::as_str), Some("On"));
    let kept = crate::settings::Settings::parse(&app.settings.to_text());
    assert_eq!((kept.metronome_volume, kept.metronome_auto), (90, true));
}

#[test]
fn the_hardware_settings_are_settings() {
    let mut app = app();
    let s = &app.settings;
    assert_eq!((s.velocity_scaling, s.led_brightness, s.strip_position, s.touch_auto_write), (0, 100, 2, false));
    app.surface_act(A::Setting("velocity_scaling", 0, -2));
    app.surface_act(A::Setting("led_brightness", 0, -50));
    app.surface_act(A::Setting("strip_position", 0, -1));
    app.surface_act(A::Setting("touch_auto_write", 0, 1));
    let v = app.settings_view();
    let shown = |k: &str| v.values.get(k).cloned().unwrap_or_default();
    assert_eq!(
        [shown("velocity_scaling"), shown("led_brightness"), shown("strip_position"), shown("touch_auto_write")],
        ["Soft 2", "50%", "Rec. Only", "On"]
    );
    let kept = crate::settings::Settings::parse(&app.settings.to_text());
    assert_eq!((kept.velocity_scaling, kept.led_brightness, kept.strip_position, kept.touch_auto_write), (-2, 50, 1, true));
    // What the pads play and the strip and lights show follow them.
    assert_eq!(app.surface_view().strip_position, 1);
    assert!(app.surface_view().touch_auto_write);
}

/// C50: SHIFT + a group button from the MK3, through the app: bank 2's first group.
#[test]
fn shift_and_a_group_button_pick_the_bank_from_the_mk3() {
    use deckard_mk3::Event as E;
    let mut app = app();
    while app.doc.as_ref().unwrap().borrow().project().groups.len() < 10 {
        app.surface_act(A::AddGroup);
    }
    app.focus_group(2);
    let mut requests = Vec::new();
    for e in [
        E::Button("BUTTON_SHIFT", true),
        E::Button("BUTTON_GROUP_B", true),
        E::Button("BUTTON_GROUP_B", false),
        E::Button("BUTTON_SHIFT", false),
    ] {
        app.mk3_events(vec![e], &mut requests);
    }
    assert_eq!(app.group, 8);
    // All at once, as a fast press comes in one frame.
    app.focus_group(2);
    app.mk3_events(
        vec![
            E::Button("BUTTON_SHIFT", true),
            E::Button("BUTTON_GROUP_B", true),
            E::Button("BUTTON_GROUP_B", false),
            E::Button("BUTTON_SHIFT", false),
        ],
        &mut requests,
    );
    assert_eq!(app.group, 8, "in one frame");
}
