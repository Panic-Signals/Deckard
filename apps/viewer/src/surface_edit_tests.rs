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
    app.mk3_events(vec![Button("BUTTON_DUPLICATE", true), PadOn(1, 0.8), PadOff(1)], &mut requests);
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
fn mk3_duplicate_pad_strikes_never_reach_the_audio_queue() {
    use deckard_mk3::Event::{Button, PadOff, PadOn, PadPressure};
    let mut app = app();
    let out = app.mk3_events(Vec::new(), &mut Vec::new());
    app.mk3_sinks.show(&out);
    app.play_virtual_pads(&[Button("BUTTON_DUPLICATE", true), PadOn(1, 0.8), PadPressure(1, 0.5), PadOff(1), PadOn(2, 0.8), PadOff(2)]);
    assert!(app.mk3_virtual_pads.pending().is_empty(), "copy taps cannot play or record");
    app.play_virtual_pads(&[Button("BUTTON_DUPLICATE", false), PadOn(3, 0.8)]);
    let pending = app.mk3_virtual_pads.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!((pending[0].0, pending[0].1), (0, 2));
}

#[test]
fn mk3_duplicate_pin_never_queues_hits_and_unpins_in_raw_input_order() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    let mut app = app();
    let out = app.mk3_events(Vec::new(), &mut Vec::new());
    app.mk3_sinks.show(&out);
    let pin = [
        Button("BUTTON_DUPLICATE", true),
        PadOn(1, 0.8),
        PadOff(1),
        Button("BUTTON_SCREEN_1", true),
        Button("BUTTON_SCREEN_1", false),
        Button("BUTTON_DUPLICATE", false),
        PadOn(2, 0.8),
        PadOff(2),
    ];
    app.play_virtual_pads(&pin);
    assert!(app.mk3_virtual_pads.pending().is_empty());
    let out = app.mk3_events(pin.to_vec(), &mut Vec::new());
    app.mk3_sinks.show(&out);
    assert!(app.mk3_virtual_pads.pending().is_empty());
    app.play_virtual_pads(&[Button("BUTTON_DUPLICATE", true), Button("BUTTON_DUPLICATE", false), PadOn(3, 0.8)]);
    let pending = app.mk3_virtual_pads.pending();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].1, 2);
}

#[test]
fn mk3_pattern_pad_copy_and_double_keep_both_hits() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    let (mut app, _temp) = app_with_tone();
    app.surface_step(0, 240, 100);
    app.surface_step(480, 240, 100);
    let doc = app.doc.clone().unwrap();
    let source_len = doc.borrow().project().groups[0].patterns[0].length;
    app.mk3_events(
        vec![
            Button("BUTTON_PATTERN", true),
            Button("BUTTON_DUPLICATE", true),
            PadOn(1, 0.8),
            PadOff(1),
            PadOn(2, 0.8),
            PadOff(2),
            Button("BUTTON_DUPLICATE", false),
            Button("BUTTON_PATTERN", false),
            Button("BUTTON_SHIFT", true),
            Button("BUTTON_DUPLICATE", true),
            Button("BUTTON_DUPLICATE", false),
            Button("BUTTON_SHIFT", false),
        ],
        &mut Vec::new(),
    );
    let d = doc.borrow();
    let group = &d.project().groups[0];
    assert_eq!(group.patterns[0].length, source_len * 2);
    assert_eq!(group.patterns[0].notes.iter().map(|n| n.position).collect::<Vec<_>>(), [0, 480, source_len, source_len + 480]);
    let timeline = deckard_engine::timeline(d.project(), deckard_engine::Mode::Pattern(0, 1));
    assert_eq!(timeline.events.iter().map(|e| (e.tick, e.sound)).collect::<Vec<_>>(), [(0, 0), (480, 0)]);
}

#[test]
fn mk3_duplicate_replaces_an_occupied_sound_and_undoes_with_or_without_events() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    use deckard_model::{MidiEvent, MidiKind, Note};
    for with_events in [false, true] {
        let (mut app, _temp) = app_with_tone();
        let doc = app.doc.clone().unwrap();
        app.surface_step(120, 240, 100);
        let source_midi = MidiEvent { sound: 0, position: 240, kind: MidiKind::PitchBend(7000) };
        let old_midi = MidiEvent { sound: 1, position: 480, kind: MidiKind::PitchBend(9000) };
        {
            let mut d = doc.borrow_mut();
            d.sampler_only(0, 1).unwrap();
            d.rename(deckard_doc::Target::Sound(0, 1), "Old Sound").unwrap();
            d.set_level(deckard_doc::Target::Sound(0, 0), 0.5).unwrap();
            d.add_note(0, 0, Note { sound: 1, position: 360, length: 240, pitch: 60, velocity: 100, probability: 100, ..Note::default() })
                .unwrap();
            d.edit_midi("Setup", 0, 0, &[], &[source_midi, old_midi]).unwrap();
        }
        let mut input = vec![Button("BUTTON_DUPLICATE", true)];
        if with_events {
            input.extend([Button("BUTTON_SCREEN_5", true), Button("BUTTON_SCREEN_5", false)]);
        }
        input.extend([PadOn(1, 0.8), PadOff(1), PadOn(2, 0.8), PadOff(2), Button("BUTTON_DUPLICATE", false)]);
        app.mk3_events(input, &mut Vec::new());
        let positions = |d: &deckard_doc::Document, sound| {
            d.project().groups[0].patterns[0].notes.iter().filter(|n| n.sound == sound).map(|n| n.position).collect::<Vec<_>>()
        };
        let mut d = doc.borrow_mut();
        let group = &d.project().groups[0];
        assert_eq!(group.sounds[1].name, "Test tone");
        assert_eq!(group.sounds[1].level, 0.5);
        assert_eq!(positions(&d, 0), [120]);
        assert_eq!(positions(&d, 1), [if with_events { 120 } else { 360 }]);
        let dest_midi = if with_events { MidiEvent { sound: 1, ..source_midi } } else { old_midi };
        assert_eq!(group.patterns[0].midi, [source_midi, dest_midi]);
        assert_eq!(d.undo_label(), Some("Duplicate Sound"));
        assert!(d.undo());
        assert_eq!(d.project().groups[0].sounds[1].name, "Old Sound");
        assert_eq!(positions(&d, 0), [120]);
        assert_eq!(positions(&d, 1), [360]);
        assert_eq!(d.project().groups[0].patterns[0].midi, [source_midi, old_midi]);
        assert!(d.redo());
        assert_eq!(d.project().groups[0].sounds[1].name, "Test tone");
        assert_eq!(positions(&d, 1), [if with_events { 120 } else { 360 }]);
    }
}

#[test]
fn mk3_duplicate_keeps_its_source_across_groups_and_copies_sparse_pattern_slots() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    use deckard_model::Note;
    let (mut app, _temp) = app_with_tone();
    let doc = app.doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        d.add_group().unwrap();
        let source = d.add_pattern_in_slot(0, 0, 4, "Source Pattern").unwrap();
        d.set_pattern_span(0, source, 240, crate::PPQ * 2).unwrap();
        d.add_note(0, source, Note { position: 480, length: 240, pitch: 60, velocity: 100, probability: 100, ..Note::default() }).unwrap();
        let unrelated = d.add_pattern_in_slot(1, 0, 2, "Unrelated Pattern").unwrap();
        d.add_note(
            1,
            unrelated,
            Note { sound: 1, position: 720, length: 240, pitch: 60, velocity: 100, probability: 100, ..Note::default() },
        )
        .unwrap();
    }
    app.mk3_events(
        vec![
            Button("BUTTON_DUPLICATE", true),
            Button("BUTTON_SCREEN_5", true),
            Button("BUTTON_SCREEN_5", false),
            PadOn(1, 0.8),
            PadOff(1),
            Button("BUTTON_GROUP_B", true),
            Button("BUTTON_GROUP_B", false),
            PadOn(2, 0.8),
            PadOff(2),
            PadOn(3, 0.8),
            PadOff(3),
            Button("BUTTON_DUPLICATE", false),
        ],
        &mut Vec::new(),
    );
    let mut d = doc.borrow_mut();
    let groups = &d.project().groups;
    assert_eq!(app.group, 1);
    assert_eq!(groups[0].sounds[0].name, "Test tone");
    assert!(!groups[0].sounds[1].in_use());
    assert_eq!(groups[1].sounds[1].name, "Test tone");
    assert_eq!(groups[1].sounds[2].name, "Test tone");
    let patterns = &groups[1].patterns;
    assert_eq!(patterns.iter().map(|p| p.slot).collect::<Vec<_>>(), [2, 4]);
    assert_eq!(patterns[0].notes.iter().map(|n| (n.sound, n.position)).collect::<Vec<_>>(), [(1, 720)]);
    assert_eq!((patterns[1].start, patterns[1].length), (240, crate::PPQ * 2));
    assert_eq!(patterns[1].notes.iter().map(|n| (n.sound, n.position)).collect::<Vec<_>>(), [(1, 480), (2, 480)]);
    assert!(d.undo());
    assert_eq!(d.project().groups[1].patterns[1].notes.len(), 1);
    assert!(d.undo());
    assert_eq!(d.project().groups[1].patterns.len(), 1);
    assert!(!d.project().groups[1].sounds[1].in_use());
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

#[test]
fn mk3_scene_pad_duplicate_keeps_occupied_slots_and_creates_independent_patterns() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    let (mut app, _temp) = app_with_tone();
    app.settings.duplicate_patterns = true;
    app.surface_step(120, 240, 100);
    let doc = app.doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        d.audio_only(0, 1).unwrap();
        let take = deckard_doc::TakeSpec { file: "test-loop.wav".into(), frames: 22_050, rate: 44_100, beats: 1.0 };
        d.set_takes(0, 1, &[take], "Load Loop").unwrap();
        d.set_audio_in(0, 1, &[0], Some(0), "Enable Cue").unwrap();
        d.set_audio_offset(0, 0, 1, 360, "Offset Cue").unwrap();
        let target = deckard_model::ModTarget { slot: None, field: "level".into() };
        d.set_modulation(deckard_doc::Chain::Sound(0, 0), &target, 0, (0, 960), &[(240, 0.25)]).unwrap();
        d.assign_pattern(0, 0, Some(0)).unwrap();
        d.add_scene().unwrap();
    }
    app.mk3_events(
        vec![
            Button("BUTTON_SCENE", true),
            Button("BUTTON_DUPLICATE", true),
            PadOn(1, 0.8),
            PadOff(1),
            PadOn(2, 0.8),
            PadOff(2),
            PadOn(4, 0.8),
            PadOff(4),
            PadOn(3, 0.8),
            PadOff(3),
            PadOn(4, 0.8),
            PadOff(4),
            Button("BUTTON_DUPLICATE", false),
            Button("BUTTON_SCENE", false),
        ],
        &mut Vec::new(),
    );
    let mut d = doc.borrow_mut();
    let p = d.project();
    assert_eq!(p.scenes.len(), 4);
    assert!(p.scenes[1].patterns.is_empty());
    assert_eq!(p.scenes[0].patterns, [(0, 0)]);
    for scene in [2, 3] {
        let [(group, pattern)] = p.scenes[scene].patterns.as_slice() else { panic!("missing copy") };
        assert_eq!(*group, 0);
        assert_ne!(*pattern, 0);
        let copied = &p.groups[*group].patterns[*pattern];
        assert_eq!(copied.audio, p.groups[0].patterns[0].audio);
        assert_eq!(copied.mods, p.groups[0].patterns[0].mods);
        let timeline = deckard_engine::timeline(p, deckard_engine::Mode::Pattern(*group, *pattern));
        assert_eq!(timeline.events.iter().filter(|event| event.sound == 0).map(|event| event.tick).collect::<Vec<_>>(), [120]);
    }
    assert!(d.undo());
    assert_eq!(d.project().scenes.len(), 3);
    assert!(d.undo());
    assert_eq!(d.project().scenes.len(), 2);
    assert_eq!(d.project().groups[0].patterns.len(), 1);
    assert!(d.redo());
    assert_eq!(d.project().scenes.len(), 3);
    drop(d);
    app.mk3_events(vec![Button("BUTTON_SCENE", true), PadOn(4, 0.8), PadOff(4), Button("BUTTON_SCENE", false)], &mut Vec::new());
    let d = doc.borrow();
    assert_eq!(d.project().scenes.len(), 4);
    assert!(d.project().scenes[3].patterns.is_empty(), "SCENE alone still makes a blank scene");
}

#[test]
fn mk3_song_section_pad_duplicate_uses_link_setting_and_explicit_empty_destination() {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    for linked in [false, true] {
        let mut app = app();
        app.song_view = true;
        app.settings.link_duplicates = linked;
        app.settings.duplicate_patterns = false;
        let doc = app.doc.clone().unwrap();
        {
            let mut d = doc.borrow_mut();
            d.add_scene().unwrap();
            d.add_section(0).unwrap();
            d.add_section(1).unwrap();
            d.set_section_length(0, Some(7680)).unwrap();
        }
        app.mk3_events(
            vec![
                Button("BUTTON_ARRANGE", true),
                Button("BUTTON_ARRANGE", false),
                Button("BUTTON_DUPLICATE", true),
                Button("BUTTON_SCENE", true),
                PadOn(1, 0.8),
                PadOff(1),
                PadOn(2, 0.8),
                PadOff(2),
                PadOn(3, 0.8),
                PadOff(3),
                Button("BUTTON_SCENE", false),
                Button("BUTTON_DUPLICATE", false),
            ],
            &mut Vec::new(),
        );
        let mut d = doc.borrow_mut();
        let p = d.project();
        assert_eq!(p.sections.len(), 3);
        assert_eq!(p.sections[0].scene, Some(0));
        assert_eq!(p.sections[1].scene, Some(1));
        assert_eq!(p.sections[2].length, 7680);
        assert_eq!(p.sections[2].scene, Some(if linked { 0 } else { 2 }));
        assert!(d.undo());
        assert_eq!(d.project().scenes.len(), 2);
        assert_eq!(d.project().sections.len(), 2);
        assert!(d.redo());
        assert_eq!(d.project().sections.len(), 3);
        let reopened = deckard_doc::Document::from_bytes(d.to_bytes().unwrap(), None).unwrap();
        let copy = &reopened.project().sections[2];
        assert_eq!((copy.scene, copy.length), (Some(if linked { 0 } else { 2 }), 7680));
    }
}

#[test]
fn mk3_shift_pattern_clip_duplicate_plays_both_hits_at_the_next_span() {
    use deckard_mk3::Event::Button;
    let (mut app, _temp) = app_with_tone();
    app.surface_step(120, 240, 100);
    app.surface_step(480, 240, 100);
    let doc = app.doc.clone().unwrap();
    let bar = {
        let mut d = doc.borrow_mut();
        let bar = d.project().bar_length();
        d.add_section(0).unwrap();
        d.set_section_length(0, Some(4 * bar)).unwrap();
        assert_eq!(d.insert_as_clip(0, 0, bar).unwrap(), 0);
        d.assign_pattern(0, 0, None).unwrap();
        bar
    };
    app.song_view = true;
    app.clip = Some((0, 0));
    app.mk3_events(
        vec![
            Button("BUTTON_SHIFT", true),
            Button("BUTTON_PATTERN", true),
            Button("BUTTON_SHIFT", false),
            Button("BUTTON_SCREEN_4", true),
            Button("BUTTON_SCREEN_4", false),
            Button("BUTTON_PATTERN", false),
        ],
        &mut Vec::new(),
    );
    let mut d = doc.borrow_mut();
    let p = d.project();
    let group = &p.groups[0];
    assert_eq!(group.patterns.len(), 1);
    assert_eq!(group.clips.iter().map(|clip| clip.position).collect::<Vec<_>>(), [bar, 2 * bar]);
    let timeline = deckard_engine::timeline(p, deckard_engine::Mode::Arrangement);
    assert_eq!(
        timeline.events.iter().filter(|event| event.tick >= bar).map(|event| event.tick).collect::<Vec<_>>(),
        [bar + 120, bar + 480, 2 * bar + 120, 2 * bar + 480]
    );
    assert!(d.undo());
    assert_eq!(d.project().groups[0].clips.len(), 1);
}

fn check_duplicate_group_preset_links(with_events: bool) {
    use crate::{SaveMode, Saved};
    use deckard_doc::{FileItem, Target};
    use deckard_mk3::Event::Button;
    let mut app = app();
    let tmp = tempfile::tempdir().unwrap();
    let doc = app.doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        d.add_group().unwrap();
        d.add_group().unwrap();
        for (g, name) in ["Source", "Old target", "Unrelated"].into_iter().enumerate() {
            d.sampler_only(g, 0).unwrap();
            d.rename(Target::Sound(g, 0), name).unwrap();
            d.add_pattern(g, 0, name).unwrap();
        }
    }
    let link = |app: &mut crate::App, what, name: &str| {
        let d = doc.borrow();
        let info = mxprj::sound_info::SoundInfo::default();
        let bytes = d.file_bytes(what, &info).unwrap();
        let path = tmp.path().join(name);
        std::fs::write(&path, &bytes).unwrap();
        app.saved.insert(what, Saved { id: d.file_item_id(what), path: path.clone(), info, samples: false, preview: false });
        (path, bytes)
    };
    let (source, target, sibling) = (FileItem::Sound(0, 0), FileItem::Sound(1, 0), FileItem::Sound(2, 0));
    let group = FileItem::Group(1);
    let id = doc.borrow().file_item_id(target).unwrap();
    link(&mut app, source, "Source.mxsnd");
    let (old_path, old_bytes) = link(&mut app, target, "Old target.mxsnd");
    link(&mut app, group, "Old kit.mxgrp");
    link(&mut app, sibling, "Unrelated.mxsnd");
    let mut gesture = vec![Button("BUTTON_DUPLICATE", true), Button("BUTTON_GROUP_A", true)];
    if with_events {
        gesture.extend([Button("BUTTON_SCREEN_5", true), Button("BUTTON_SCREEN_5", false)]);
    }
    gesture.extend([Button("BUTTON_GROUP_B", true), Button("BUTTON_DUPLICATE", false)]);
    app.mk3_events(gesture, &mut Vec::new());
    {
        let d = doc.borrow();
        assert_eq!(d.file_item_id(target), Some(id), "replacement reuses the saved slot ID");
        assert_eq!(d.project().groups[1].sounds[0].name, "Source");
        assert_eq!(d.project().groups[1].patterns.len(), usize::from(with_events));
    }
    app.save_item(target, SaveMode::Save);
    assert!(std::fs::read(&old_path).unwrap() == old_bytes, "Save overwrote the old sound preset");
    assert!(app.save_dialog.take().is_some(), "the replacement needs a new path");
    assert!(app.save_again(group).is_none());
    assert!(app.save_again(source).is_some());
    assert!(app.save_again(sibling).is_some());

    link(&mut app, target, "Copied sound.mxsnd");
    link(&mut app, group, "Copied group.mxgrp");
    app.undo();
    assert_eq!(doc.borrow().project().groups[1].sounds[0].name, "Old target");
    assert!(app.save_again(target).is_none());
    assert!(app.save_again(group).is_none());

    link(&mut app, target, "Restored sound.mxsnd");
    link(&mut app, group, "Restored group.mxgrp");
    app.redo();
    assert_eq!(doc.borrow().project().groups[1].sounds[0].name, "Source");
    assert!(app.save_again(target).is_none());
    assert!(app.save_again(group).is_none());
    assert_eq!(std::fs::read(old_path).unwrap(), old_bytes);
}

#[test]
fn mk3_duplicate_group_clears_preset_links_with_events_off() {
    check_duplicate_group_preset_links(false);
}

#[test]
fn mk3_duplicate_group_clears_preset_links_with_events_on() {
    check_duplicate_group_preset_links(true);
}

fn mk3_duplicate_pinned_picker(page: &'static str) -> (crate::App, tempfile::TempDir) {
    use deckard_mk3::Event::{Button, PadOff, PadOn};
    let (mut app, tmp) = app_with_tone();
    let doc = app.doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        d.sampler_only(0, 1).unwrap();
        d.rename(deckard_doc::Target::Sound(0, 1), "Occupied pad").unwrap();
        d.add_pattern(0, 0, "Pattern One").unwrap();
        d.add_pattern(0, 0, "Pattern Two").unwrap();
        d.add_scene().unwrap();
    }
    let out = app.mk3_events(Vec::new(), &mut Vec::new());
    app.mk3_sinks.show(&out);
    let pin_source = [
        Button("BUTTON_DUPLICATE", true),
        PadOn(1, 0.8),
        PadOff(1),
        Button("BUTTON_SCREEN_1", true),
        Button("BUTTON_SCREEN_1", false),
        Button("BUTTON_DUPLICATE", false),
    ];
    app.play_virtual_pads(&pin_source);
    let out = app.mk3_events(pin_source.to_vec(), &mut Vec::new());
    app.mk3_sinks.show(&out);
    let change = [Button(page, true), PadOn(2, 0.8), PadOff(2)];
    app.play_virtual_pads(&change);
    let out = app.mk3_events(change.to_vec(), &mut Vec::new());
    assert_eq!(app.surface.page(), if page == "BUTTON_PATTERN" { "pattern" } else { "scene" });
    assert!(!out.route.play, "{page} must publish a silent page route");
    app.mk3_sinks.show(&out);
    assert_eq!(doc.borrow().project().groups[0].sounds[1].name, "Occupied pad", "{page} must cancel the sound copy");
    assert!(app.mk3_virtual_pads.pending().is_empty(), "{page} selection must be silent");
    (app, tmp)
}

fn check_mk3_duplicate_pin_page_change(page: &'static str) {
    use deckard_mk3::Event::{Button, PadOn};
    let (mut app, _tmp) = mk3_duplicate_pinned_picker(page);
    let release_and_strike = [Button(page, false), PadOn(2, 0.8)];
    app.play_virtual_pads(&release_and_strike);
    app.mk3_events(release_and_strike.to_vec(), &mut Vec::new());
    assert_eq!(app.surface.page(), "control");
    let hits = app.mk3_virtual_pads.pending();
    assert!(matches!(hits.as_slice(), [(0, 1, _, _)]), "{page} release must queue exactly one normal pad 2 hit");
}

#[test]
fn mk3_duplicate_pin_pattern_release_plays_in_the_same_batch() {
    check_mk3_duplicate_pin_page_change("BUTTON_PATTERN");
}

#[test]
fn mk3_duplicate_pin_scene_release_plays_in_the_same_batch() {
    check_mk3_duplicate_pin_page_change("BUTTON_SCENE");
}

#[test]
fn mk3_picker_release_keeps_silent_return_pages_silent() {
    use deckard_mk3::Event::{Button, PadOn};
    for (back_button, song_view, page) in [("BUTTON_STEP", false, "BUTTON_PATTERN"), ("BUTTON_ARRANGE", true, "BUTTON_SCENE")] {
        let mut app = app();
        app.song_view = song_view;
        let out = app.mk3_events(vec![Button(back_button, true), Button(back_button, false)], &mut Vec::new());
        assert!(!out.route.play, "{back_button} establishes a non-playing return page");
        app.mk3_sinks.show(&out);
        let back = app.surface.page();

        let press = [Button(page, true)];
        app.play_virtual_pads(&press);
        let out = app.mk3_events(press.to_vec(), &mut Vec::new());
        assert_ne!(app.surface.page(), back, "{page} opens its own page");
        assert!(!out.route.play);
        app.mk3_sinks.show(&out);

        let release_and_strike = [Button(page, false), PadOn(2, 0.8)];
        app.play_virtual_pads(&release_and_strike);
        app.mk3_events(release_and_strike.to_vec(), &mut Vec::new());
        assert_eq!(app.surface.page(), back);
        assert!(app.mk3_virtual_pads.pending().is_empty(), "{page} returns to a silent page");
    }
}

#[test]
fn mk3_picker_pins_keep_release_and_pad_selection_silent() {
    use deckard_mk3::Event::{Button, PadOn};
    for (button, page) in [("BUTTON_PATTERN", "pattern"), ("BUTTON_SCENE", "scene")] {
        for pin_in_release_batch in [false, true] {
            let mut app = app();
            let out = app.mk3_events(Vec::new(), &mut Vec::new());
            app.mk3_sinks.show(&out);
            let press = [Button(button, true)];
            app.play_virtual_pads(&press);
            let out = app.mk3_events(press.to_vec(), &mut Vec::new());
            app.mk3_sinks.show(&out);
            let pin = [Button("BUTTON_SCREEN_1", true), Button("BUTTON_SCREEN_1", false)];
            let mut release_and_strike = Vec::new();
            if pin_in_release_batch {
                release_and_strike.extend(pin);
            } else {
                app.play_virtual_pads(&pin);
                let out = app.mk3_events(pin.to_vec(), &mut Vec::new());
                app.mk3_sinks.show(&out);
            }
            release_and_strike.extend([Button(button, false), PadOn(2, 0.8)]);
            app.play_virtual_pads(&release_and_strike);
            app.mk3_events(release_and_strike, &mut Vec::new());
            assert_eq!(app.surface.page(), page);
            assert!(app.mk3_virtual_pads.pending().is_empty(), "{page} remains a pinned picker");
        }
    }
}

fn check_mk3_picker_mode_change(page: &'static str, mode: &'static str, mode_first: bool) {
    use deckard_engine::Live;
    use deckard_mk3::Event::{Button, PadOff, PadOn};

    let (mut app, _tmp) = mk3_duplicate_pinned_picker(page);
    let picker_route = app.mk3_sinks.last_route().unwrap();
    assert_eq!(picker_route.resume_on, Some(page));
    let mut batch = [Button(page, false), Button(mode, true), PadOn(2, 0.8)];
    if mode_first {
        batch.swap(0, 1);
    }
    // Both MK3 input paths use Pads before Lua publishes the new map.
    app.mk3_virtual_pads.set_engine(true);
    let mut lives = Vec::new();
    for event in &batch {
        app.mk3_virtual_pads.mk3_button(event);
        if let PadOn(pad, _) = *event {
            lives.extend(app.mk3_virtual_pads.hit(&picker_route, pad, 100));
        }
    }
    assert!(lives.is_empty(), "{batch:?} played from the stale picker map: {lives:?}");

    let out = app.mk3_events(batch.to_vec(), &mut Vec::new());
    app.mk3_sinks.show(&out);
    let route = app.mk3_sinks.last_route().unwrap();
    assert_eq!(app.mk3_virtual_pads.sounding(2), None);
    assert!(app.mk3_virtual_pads.release(2).is_empty(), "the skipped hit has no note to release");
    let end = [Button(mode, false), PadOff(2)];
    app.mk3_virtual_pads.mk3_button(&end[0]);
    app.mk3_events(end.to_vec(), &mut Vec::new());

    let (route, sound, pitch) = if mode == "BUTTON_STEP" {
        assert!(!route.play);
        assert!(app.mk3_virtual_pads.hit(&route, 2, 100).is_empty(), "the published Step map also stays silent");
        assert!(app.mk3_virtual_pads.release(2).is_empty());
        let return_to_pads = Button("BUTTON_PAD_MODE", true);
        app.mk3_virtual_pads.mk3_button(&return_to_pads);
        let out = app.mk3_events(vec![return_to_pads], &mut Vec::new());
        app.mk3_sinks.show(&out);
        (app.mk3_sinks.last_route().unwrap(), 1, 60)
    } else {
        assert!(route.play);
        assert_eq!(crate::mk3_io::pad_notes(&route, 2), [(0, 61)]);
        (route, 0, 61)
    };
    assert_eq!(
        app.mk3_virtual_pads.hit(&route, 2, 100),
        [Live::NoteOn { group: 0, sound, pitch, velocity: 100, length: i64::MAX }],
        "the next playable strike uses the published map"
    );
    // A further mode change does not redirect the release of a note already playing.
    let stop_playing_pads = Button("BUTTON_STEP", true);
    app.mk3_virtual_pads.mk3_button(&stop_playing_pads);
    let out = app.mk3_events(vec![stop_playing_pads], &mut Vec::new());
    app.mk3_sinks.show(&out);
    assert!(!out.route.play);
    assert_eq!(app.mk3_virtual_pads.release(2), [Live::NoteRelease { group: 0, sound, pitch }]);
    assert!(app.mk3_virtual_pads.release(2).is_empty(), "release is sent once");
}

macro_rules! mk3_picker_mode_cases {
    ($($test:ident: $page:literal, $mode:literal, $mode_first:literal;)*) => {
        $(
            #[test]
            fn $test() {
                check_mk3_picker_mode_change($page, $mode, $mode_first);
            }
        )*
    };
}

mk3_picker_mode_cases! {
    mk3_picker_mode_pattern_step_before_release: "BUTTON_PATTERN", "BUTTON_STEP", true;
    mk3_picker_mode_pattern_step_after_release: "BUTTON_PATTERN", "BUTTON_STEP", false;
    mk3_picker_mode_pattern_keyboard_before_release: "BUTTON_PATTERN", "BUTTON_KEYBOARD", true;
    mk3_picker_mode_pattern_keyboard_after_release: "BUTTON_PATTERN", "BUTTON_KEYBOARD", false;
    mk3_picker_mode_scene_step_before_release: "BUTTON_SCENE", "BUTTON_STEP", true;
    mk3_picker_mode_scene_step_after_release: "BUTTON_SCENE", "BUTTON_STEP", false;
    mk3_picker_mode_scene_keyboard_before_release: "BUTTON_SCENE", "BUTTON_KEYBOARD", true;
    mk3_picker_mode_scene_keyboard_after_release: "BUTTON_SCENE", "BUTTON_KEYBOARD", false;
}
