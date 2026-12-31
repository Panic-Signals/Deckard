use crate::{CLIP, Chain, Document, NewModule, PluginPageSpec, TakeSpec};
use deckard_model::{AudioCue, ModPoint, ModTarget, Note, Pattern};

fn project() -> Document {
    let mut doc = Document::new_project().unwrap();
    doc.add_pattern(0, 0, "Pattern 1").unwrap();
    doc
}

fn load_audio(doc: &mut Document, g: usize, s: usize, names: &[&str]) {
    doc.audio_only(g, s).unwrap();
    let specs: Vec<_> = names.iter().map(|name| TakeSpec { file: (*name).into(), frames: 22_050, rate: 44_100, beats: 1.0 }).collect();
    doc.set_takes(g, s, &specs, "Load Loop").unwrap();
}

fn cue(doc: &mut Document, g: usize, p: usize, s: usize, take: usize, offset: i64) {
    doc.set_audio_in(g, s, &[p], Some(take), "Set Cue").unwrap();
    doc.set_audio_offset(g, p, s, offset, "Set Offset").unwrap();
}

fn level(doc: &mut Document, g: usize, p: usize, s: usize, position: i64) {
    doc.set_modulation(Chain::Sound(g, s), &ModTarget { slot: None, field: "level".into() }, p, (0, 960), &[(position, 0.5)]).unwrap();
}

fn points(pattern: &Pattern) -> Vec<(Option<usize>, Option<usize>, &str, i64, f64)> {
    let mut points: Vec<_> = pattern.mods.iter().map(|m: &ModPoint| (m.sound, m.slot, m.field.as_str(), m.position, m.value)).collect();
    points.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)).then(a.3.cmp(&b.3)));
    points
}

fn check_edit(
    doc: &mut Document,
    before: impl Fn(&Document),
    after: impl Fn(&Document),
    from: (usize, usize),
    to: (usize, usize),
    events: bool,
) {
    before(doc);
    assert!(doc.duplicate_sound(from, to, events).unwrap());
    after(doc);
    assert_eq!(doc.undo_label(), Some("Duplicate Sound"));
    assert!(doc.undo());
    before(doc);
    assert!(doc.redo());
    after(doc);
    after(&Document::from_bytes(doc.to_bytes().unwrap(), None).unwrap());
}

#[test]
fn pattern_pad_copy_replaces_cues_and_automation_and_keeps_scene_assignment() {
    let mut doc = project();
    doc.add_pattern_in_slot(0, 0, 17, "Old").unwrap();
    doc.assign_pattern(0, 0, Some(1)).unwrap();
    doc.set_pattern_span(0, 0, 120, 960).unwrap();
    load_audio(&mut doc, 0, 0, &["source.wav"]);
    cue(&mut doc, 0, 0, 0, 0, 120);
    level(&mut doc, 0, 0, 0, 240);
    level(&mut doc, 0, 1, 0, 480);
    let old = doc.project().groups[0].patterns[1].clone();
    let source = doc.project().groups[0].patterns[0].clone();
    let check = |doc: &Document| {
        let target = &doc.project().groups[0].patterns[1];
        assert_eq!(doc.project().scenes[0].patterns, [(0, 1)]);
        assert_eq!(doc.project().groups[0].patterns[0].audio, source.audio);
        assert_eq!((target.slot, target.name.as_str(), target.start, target.length), (17, "Pattern 1", 120, 960));
        assert_eq!(target.audio, source.audio);
        assert_eq!(points(target), points(&source));
    };
    doc.copy_pattern(0, 0, 17).unwrap();
    check(&doc);
    assert!(doc.undo());
    assert_eq!(points(&doc.project().groups[0].patterns[1]), points(&old));
    assert!(doc.redo());
    check(&Document::from_bytes(doc.to_bytes().unwrap(), None).unwrap());
}

#[test]
fn group_copy_includes_patterns_and_scene_assignments_only_with_events() {
    for (with_events, occupied) in [(false, true), (true, false)] {
        let mut doc = project();
        doc.rename(crate::Target::Group(0), "Source kit").unwrap();
        load_audio(&mut doc, 0, 0, &["source.wav"]);
        cue(&mut doc, 0, 0, 0, 0, 120);
        level(&mut doc, 0, 0, 0, 240);
        doc.assign_pattern(0, 0, Some(0)).unwrap();
        if occupied {
            doc.add_group().unwrap();
            doc.add_pattern(1, 0, "Previous").unwrap();
            doc.assign_pattern(0, 1, Some(0)).unwrap();
        }
        let before = doc.root().clone();
        assert!(doc.duplicate_group(0, 1, with_events).unwrap());
        let check = |doc: &Document| {
            let p = doc.project();
            assert_eq!(p.groups[1].name, "Source kit");
            assert_eq!(p.groups[1].sounds[0].slots[0].module, p.groups[0].sounds[0].slots[0].module);
            assert_eq!(p.groups[1].patterns.len(), usize::from(with_events));
            if with_events {
                assert_eq!(p.scenes[0].patterns, [(0, 0), (1, 0)]);
                assert_eq!(p.groups[1].patterns[0].audio, p.groups[0].patterns[0].audio);
                assert_eq!(points(&p.groups[1].patterns[0]), points(&p.groups[0].patterns[0]));
            } else {
                assert_eq!(p.scenes[0].patterns, [(0, 0)]);
            }
        };
        check(&doc);
        assert!(doc.undo());
        assert!(*doc.root() == before, "one undo restores the archive tree");
        assert!(doc.redo());
        check(&Document::from_bytes(doc.to_bytes().unwrap(), None).unwrap());
    }
}

#[test]
fn clip_duplicate_after_source_keeps_independent_cues_and_modulation() {
    let mut doc = project();
    load_audio(&mut doc, 0, 0, &["source.wav"]);
    let c = doc.create_empty_clip(0, 240, 960).unwrap();
    let p = doc.project().groups[0].clips[c].pattern;
    cue(&mut doc, 0, CLIP + p, 0, 0, 120);
    level(&mut doc, 0, CLIP + p, 0, 240);
    let copy = doc.duplicate_clip(0, c).unwrap();
    let check = |doc: &Document| {
        let group = &doc.project().groups[0];
        let clip = group.clips[copy];
        assert_eq!(clip.position, 1200);
        assert_ne!(clip.pattern, p);
        assert_eq!(group.clip_patterns[clip.pattern].audio, group.clip_patterns[p].audio);
        assert_eq!(points(&group.clip_patterns[clip.pattern]), points(&group.clip_patterns[p]));
    };
    check(&doc);
    assert!(doc.undo());
    assert_eq!(doc.project().groups[0].clips.len(), 1);
    assert!(doc.redo());
    check(&Document::from_bytes(doc.to_bytes().unwrap(), None).unwrap());
}

fn plugin_copy_project(source_params: &[u32]) -> Document {
    let mut doc = project();
    for (pad, ids) in [(0, source_params), (1, &[7, 42][..])] {
        let plugin = NewModule::Plugin { id: "V:VST3:INSTR:1".into(), name: format!("Synth {pad}"), chunk: Vec::new() };
        doc.add_slot(0, pad, 0, &plugin).unwrap();
        if !ids.is_empty() {
            let page = PluginPageSpec {
                name: "Controls".into(),
                knobs: ids.iter().map(|&id| (id, String::new())).collect(),
                custom_names: Vec::new(),
            };
            doc.save_plugin_pages(Chain::Sound(0, pad), 0, &[page]).unwrap();
        }
    }
    doc
}

fn check_duplicate_with_missing_plugin_param(in_clip: bool, source_params: &[u32]) {
    let mut doc = plugin_copy_project(source_params);
    let source = Chain::Sound(0, 0);
    let target = Chain::Sound(0, 1);
    let clip_pattern = in_clip.then(|| {
        let clip = doc.create_empty_clip(0, 0, 960).unwrap();
        doc.project().groups[0].clips[clip].pattern
    });
    let p = clip_pattern.map_or(0, |p| CLIP + p);
    let field = ModTarget { slot: Some(0), field: "42".into() };
    doc.set_modulation(target, &field, p, (0, 960), &[(240, 0.25)]).unwrap();
    let check = |doc: &Document, name: &str| {
        let group = &doc.project().groups[0];
        let pattern = clip_pattern.map_or(&group.patterns[0], |p| &group.clip_patterns[p]);
        assert_eq!(points(pattern), [(Some(1), Some(0), "42", 240, 0.25)]);
        assert!(group.sounds[1].modulators.contains(&field));
        assert!(doc.plugin_param_oid(target, 0, 42).is_some());
        assert!(doc.plugin_param_oid(source, 0, 42).is_none());
        assert_eq!(group.sounds[1].slots[0].plugin.as_ref().unwrap().name, name);
    };
    check_edit(&mut doc, |d| check(d, "Synth 1"), |d| check(d, "Synth 0"), (0, 0), (0, 1), in_clip);
}

#[test]
fn sound_duplicate_keeps_pattern_plugin_modulation_for_unsaved_control() {
    check_duplicate_with_missing_plugin_param(false, &[7]);
    check_duplicate_with_missing_plugin_param(false, &[]);
}

#[test]
fn sound_duplicate_keeps_clip_plugin_modulation_for_unsaved_control() {
    check_duplicate_with_missing_plugin_param(true, &[7]);
}

#[test]
fn sound_duplicate_rolls_back_when_a_compatible_plugin_parameter_cannot_be_created() {
    use crate::{Op, Target};
    use mxprj::decode::Value;

    let mut doc = plugin_copy_project(&[]);
    let target = ModTarget { slot: Some(0), field: "42".into() };
    doc.set_modulation(Chain::Sound(0, 1), &target, 0, (0, 960), &[(240, 0.25)]).unwrap();
    // Simulate a source host whose saved-page storage cannot be written.
    let host = doc.owner(Target::ChainModule(Chain::Sound(0, 0), 0)).unwrap();
    let path = doc.field_path(&host, &["parameters", "unknown_48"]).unwrap();
    doc.apply("Remove Page Storage", vec![Op::Set { path, value: Value::Null }]).unwrap();
    let before = doc.root().clone();
    let undo_depth = doc.undo_labels().len();

    assert!(doc.duplicate_sound((0, 0), (0, 1), false).is_err());
    assert!(*doc.root() == before, "the failed copy must restore the sound and its automation");
    assert_eq!(doc.undo_labels().len(), undo_depth);
    assert_eq!(points(&doc.project().groups[0].patterns[0]), [(Some(1), Some(0), "42", 240, 0.25)]);
}

#[test]
fn sound_duplicate_preserves_or_copies_audio_cues_with_take_indices_and_offsets() {
    for occupied in [false, true] {
        for events in [false, true] {
            let mut doc = project();
            load_audio(&mut doc, 0, 0, &["source-a.wav", "source-b.wav"]);
            cue(&mut doc, 0, 0, 0, 1, -60);
            if occupied {
                load_audio(&mut doc, 0, 1, &["old-a.wav", "old-b.wav"]);
                cue(&mut doc, 0, 0, 1, 0, 160);
            }
            load_audio(&mut doc, 0, 2, &["unrelated.wav"]);
            cue(&mut doc, 0, 0, 2, 0, 0);
            let source = AudioCue { sound: 0, take: 1, offset: -60 };
            let old = AudioCue { sound: 1, take: 0, offset: 160 };
            let other = AudioCue { sound: 2, take: 0, offset: 0 };
            let check = |doc: &Document, target: Option<AudioCue>, copied: bool| {
                let group = &doc.project().groups[0];
                assert_eq!(
                    group.patterns[0].audio,
                    [Some(source), target, Some(other)].into_iter().flatten().collect::<Vec<_>>(),
                    "occupied={occupied} +EVENTS={events}"
                );
                let takes = group.sounds[1].audio.as_ref().map(|a| a.takes.iter().map(|t| t.sample.path.as_str()).collect::<Vec<_>>());
                let expected =
                    if copied { Some(vec!["source-a.wav", "source-b.wav"]) } else { occupied.then(|| vec!["old-a.wav", "old-b.wav"]) };
                assert_eq!(takes, expected);
            };
            let target = if events { Some(AudioCue { sound: 1, ..source }) } else { occupied.then_some(old) };
            check_edit(&mut doc, |d| check(d, occupied.then_some(old), false), |d| check(d, target, true), (0, 0), (0, 1), events);
        }
    }
}

#[test]
fn sound_duplicate_preserves_or_copies_sound_modulation() {
    for occupied in [false, true] {
        for events in [false, true] {
            let mut doc = project();
            doc.sampler_only(0, 0).unwrap();
            level(&mut doc, 0, 0, 0, 0);
            if occupied {
                doc.sampler_only(0, 1).unwrap();
                level(&mut doc, 0, 0, 1, 240);
            }
            doc.set_modulation(Chain::Group(0), &ModTarget { slot: None, field: "level".into() }, 0, (0, 960), &[(480, -0.5)]).unwrap();
            let check = |doc: &Document, tick: Option<i64>| {
                let group = &doc.project().groups[0];
                let lane = &group.sounds[1].modulators;
                assert_eq!(lane.len(), usize::from(tick.is_some()));
                let expected = [
                    Some((None, None, "level", 480, -0.5)),
                    Some((Some(0), None, "level", 0, 0.5)),
                    tick.map(|tick| (Some(1), None, "level", tick, 0.5)),
                ];
                assert_eq!(
                    points(&group.patterns[0]),
                    expected.into_iter().flatten().collect::<Vec<_>>(),
                    "occupied={occupied} +EVENTS={events}"
                );
            };
            let target = if events { Some(0) } else { occupied.then_some(240) };
            check_edit(&mut doc, |d| check(d, occupied.then_some(240)), |d| check(d, target), (0, 0), (0, 1), events);
        }
    }
}

#[test]
fn sound_duplicate_rebinds_clip_events_without_copying_source_clip_content() {
    let mut doc = project();
    for (s, sample) in [(0, "source.wav"), (1, "old.wav")] {
        load_audio(&mut doc, 0, s, &[sample]);
    }
    let clip = doc.create_empty_clip(0, 0, 960).unwrap();
    let p = CLIP + doc.project().groups[0].clips[clip].pattern;
    cue(&mut doc, 0, p, 0, 0, -60);
    cue(&mut doc, 0, p, 1, 0, 120);
    level(&mut doc, 0, p, 0, 120);
    level(&mut doc, 0, p, 1, 240);
    let note = Note { sound: 1, position: 240, pitch: 60, length: 120, velocity: 100, probability: 100, ..Note::default() };
    doc.add_note(0, p, note).unwrap();
    let check = |doc: &Document| {
        let pattern = &doc.project().groups[0].clip_patterns[p - CLIP];
        assert_eq!(pattern.notes, [note]);
        assert_eq!(pattern.audio, [AudioCue { sound: 0, take: 0, offset: -60 }, AudioCue { sound: 1, take: 0, offset: 120 }]);
        assert_eq!(points(pattern), [(Some(0), None, "level", 120, 0.5), (Some(1), None, "level", 240, 0.5)]);
    };
    check_edit(&mut doc, check, check, (0, 0), (0, 1), true);
}

#[test]
fn sound_duplicate_copies_cues_and_modulation_to_a_missing_cross_group_pattern_only_when_enabled() {
    for events in [false, true] {
        let mut doc = project();
        let p = doc.add_pattern_in_slot(0, 0, 4, "Source").unwrap();
        load_audio(&mut doc, 0, 0, &["source.wav"]);
        cue(&mut doc, 0, p, 0, 0, 120);
        level(&mut doc, 0, p, 0, 240);
        let g = doc.add_group().unwrap();
        let before = |doc: &Document| assert!(doc.project().groups[g].patterns.is_empty());
        let after = |doc: &Document| {
            let patterns = &doc.project().groups[g].patterns;
            if events {
                assert_eq!(patterns.len(), 1);
                assert_eq!(patterns[0].slot, 4);
                assert_eq!(patterns[0].audio, [AudioCue { sound: 1, take: 0, offset: 120 }]);
                assert_eq!(points(&patterns[0]), [(Some(1), None, "level", 240, 0.5)]);
            } else {
                assert!(patterns.is_empty());
            }
        };
        check_edit(&mut doc, before, after, (0, 0), (g, 1), events);
    }
}

#[test]
fn sound_duplicate_drops_only_incompatible_target_cues_and_lanes() {
    for events in [false, true] {
        let mut doc = project();
        load_audio(&mut doc, 0, 0, &["source.wav"]);
        load_audio(&mut doc, 0, 1, &["old-a.wav", "old-b.wav"]);
        cue(&mut doc, 0, 0, 0, 0, -60);
        cue(&mut doc, 0, 0, 1, 1, 0);
        let source = AudioCue { sound: 0, take: 0, offset: -60 };
        check_edit(
            &mut doc,
            |d| assert_eq!(d.project().groups[0].patterns[0].audio, [source, AudioCue { sound: 1, take: 1, offset: 0 }]),
            |d| {
                let target = events.then_some(AudioCue { sound: 1, ..source });
                assert_eq!(d.project().groups[0].patterns[0].audio, [Some(source), target].into_iter().flatten().collect::<Vec<_>>());
            },
            (0, 0),
            (0, 1),
            events,
        );
        doc.sampler_only(0, 2).unwrap();
        let cutoff = ModTarget { slot: Some(0), field: "cutoff".into() };
        doc.set_modulation(Chain::Sound(0, 2), &cutoff, 0, (0, 960), &[(240, 0.25)]).unwrap();
        level(&mut doc, 0, 0, 2, 360);
        check_edit(
            &mut doc,
            |d| {
                assert_eq!(
                    points(&d.project().groups[0].patterns[0]),
                    [(Some(2), None, "level", 360, 0.5), (Some(2), Some(0), "cutoff", 240, 0.25),]
                )
            },
            |d| {
                let group = &d.project().groups[0];
                assert_eq!(group.patterns[0].audio.iter().any(|c| c.sound == 2), events);
                let expected = if events { vec![] } else { vec![(Some(2), None, "level", 360, 0.5)] };
                assert_eq!(points(&group.patterns[0]), expected);
                assert!(!group.sounds[2].modulators.contains(&cutoff));
            },
            (0, 0),
            (0, 2),
            events,
        );
    }
}

#[test]
fn sound_duplicate_uses_matching_cross_group_slots_after_reopening() {
    for events in [false, true] {
        let mut doc = project();
        let p = doc.add_pattern_in_slot(0, 0, 4, "Source").unwrap();
        let g = doc.add_group().unwrap();
        doc.add_pattern_in_slot(g, 0, 2, "Unrelated").unwrap();
        let q = doc.add_pattern_in_slot(g, 0, 4, "Destination").unwrap();
        load_audio(&mut doc, 0, 0, &["source.wav"]);
        load_audio(&mut doc, g, 1, &["old.wav"]);
        doc.set_pattern_span(0, p, 240, 960).unwrap();
        doc.set_pattern_span(g, q, 480, 1920).unwrap();
        cue(&mut doc, 0, p, 0, 0, -60);
        cue(&mut doc, g, q, 1, 0, 120);
        level(&mut doc, 0, p, 0, 360);
        level(&mut doc, g, q, 1, 840);
        let mut doc = Document::from_bytes(doc.to_bytes().unwrap(), None).unwrap();
        let check = |doc: &Document, offset, position| {
            let group = &doc.project().groups[g];
            let pattern = &group.patterns[q];
            assert_eq!(group.patterns.iter().map(|p| p.slot).collect::<Vec<_>>(), [2, 4]);
            assert_eq!(pattern.audio, [AudioCue { sound: 1, take: 0, offset }]);
            assert_eq!(points(pattern), [(Some(1), None, "level", position, 0.5)]);
            assert_eq!((pattern.start, pattern.length), (480, 1920));
            let timeline = deckard_engine::timeline(doc.project(), deckard_engine::Mode::Pattern(g, q));
            assert!(timeline.events.iter().any(|e| e.sound == 1 && e.cue == Some(deckard_engine::Cue::On(0, offset - 480))));
            let fader = timeline.faders.iter().find(|f| f.sound == Some(1)).unwrap();
            assert_eq!(fader.points, [(position - 480, 0.5)]);
        };
        check_edit(
            &mut doc,
            |d| check(d, 120, 840),
            |d| if events { check(d, 180, 600) } else { check(d, 120, 840) },
            (0, 0),
            (g, 1),
            events,
        );
    }
}

#[test]
fn sound_duplicate_preserves_the_archive_modulation_curve() {
    use crate::Op;
    use crate::notes::items_of;
    use mxprj::decode::Value;

    fn curve_path(doc: &Document, sound: usize) -> Vec<u32> {
        let paths = doc.object_paths();
        let seq = doc.sequence_of(0, 0, sound, &paths).unwrap().2.unwrap();
        let items = doc.field_path(&seq, &["events", "items"]).unwrap();
        let events = doc.obj_by_path(&doc.field_path(&seq, &["events"]).unwrap()).unwrap();
        let rows = items_of(events).unwrap();
        let event = doc.event_obj(&rows[0].event, &paths).unwrap();
        let event_path = paths.get(&event.oid.unwrap()).cloned().unwrap_or_else(|| {
            let at = doc
                .obj_by_path(&items)
                .unwrap()
                .fields
                .iter()
                .position(|(_, v)| matches!(v, Value::Obj(o) if o.get("event").is_some()))
                .unwrap();
            doc.field_path(&[items, vec![at as u32]].concat(), &["event"]).unwrap()
        });
        doc.field_path(&event_path, &["modulation", "b", "v1"]).unwrap()
    }

    for events in [false, true] {
        let mut doc = project();
        for (sound, coefficient) in [(0, 0.25), (1, 0.75)] {
            doc.sampler_only(0, sound).unwrap();
            level(&mut doc, 0, 0, sound, 120);
            let path = curve_path(&doc, sound);
            doc.apply("Set Curve", vec![Op::Set { path, value: Value::Float(coefficient) }]).unwrap();
        }
        let check = |doc: &Document, coefficient| {
            assert_eq!(doc.root().at(&curve_path(doc, 0)), Some(&Value::Float(0.25)));
            assert_eq!(doc.root().at(&curve_path(doc, 1)), Some(&Value::Float(coefficient)));
        };
        check_edit(&mut doc, |d| check(d, 0.75), |d| check(d, if events { 0.25 } else { 0.75 }), (0, 0), (0, 1), events);
    }
}
