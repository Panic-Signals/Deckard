use crate::{Chain, Document, TakeSpec};
use deckard_model::{MidiEvent, MidiKind, ModTarget, Note, PPQ};

#[test]
fn unique_scene_copies_only_shared_patterns_and_keeps_other_slots_and_sections() {
    let mut d = Document::new_project().unwrap();
    d.add_group().unwrap();
    d.add_group().unwrap();
    let note = Note { pitch: 60, velocity: 100, probability: 100, length: PPQ, ..Note::default() };
    for g in 0..3 {
        d.add_pattern(g, 0, "Pattern 1").unwrap();
        d.edit_notes("Notes", g, 0, &[], &[note]).unwrap();
        d.assign_pattern(0, g, Some(0)).unwrap();
    }
    let other = d.duplicate_scene(0).unwrap();
    d.assign_pattern(other, 2, None).unwrap();
    let third = d.add_scene().unwrap();
    let later = d.add_pattern_in_slot(0, 0, 5, "Pattern 1 (1)").unwrap();
    d.assign_pattern(third, 0, Some(later)).unwrap();
    d.assign_pattern(third, 1, Some(0)).unwrap();
    for s in [0, other, third, 0] {
        d.add_section(s).unwrap();
    }
    let before = d.project().clone();
    assert_eq!(before.scenes[other].patterns, [(0, 0), (1, 0)]);
    d.make_scene_unique(0).unwrap();
    let p = d.project();
    assert_eq!(p.scenes[0].patterns, [(0, 2), (1, 1), (2, 0)]);
    assert_eq!(p.groups[2].patterns, before.groups[2].patterns);
    assert_eq!(p.groups[0].patterns[later], before.groups[0].patterns[later]);
    let steps = d.undo_labels().len();
    d.make_scene_unique(0).unwrap();
    assert_eq!(d.undo_labels().len(), steps);
    assert!(d.undo());
    assert_eq!(d.project(), &before);
    assert!(d.redo());

    for (g, copy) in [(0, 2), (1, 1)] {
        let changed = Note { pitch: 72, ..note };
        d.edit_notes("Transpose", g, copy, &[note], &[changed]).unwrap();
        assert_eq!(d.project().groups[g].patterns[copy].notes, [changed]);
        assert_eq!(d.project().groups[g].patterns[0], before.groups[g].patterns[0]);
    }
    let reopened = Document::from_bytes(d.to_bytes().unwrap(), None).unwrap();
    let p = reopened.project();
    assert_eq!(p.scenes[0].patterns, [(0, 2), (1, 1), (2, 0)]);
    assert_eq!(p.scenes[1..], before.scenes[1..]);
    assert_eq!(p.groups[0].patterns[2].name, "Pattern 1 (2)");
    assert_eq!(p.groups[1].patterns[1].name, "Pattern 1 (1)");
    assert_eq!(p.groups[0].patterns[0].name, "Pattern 1");
    assert_eq!(p.sections, before.sections);
    for (g, copy) in [(0, 2), (1, 1)] {
        assert_eq!(p.groups[g].patterns[copy].notes[0].pitch, 72);
        assert_eq!(p.groups[g].patterns[0].notes, [note]);
    }
}

#[test]
fn unique_scene_keeps_independent_audio_midi_and_modulation() {
    let mut d = Document::new_project().unwrap();
    d.add_pattern(0, 0, "Loop").unwrap();
    d.set_pattern_span(0, 0, 120, 4 * PPQ).unwrap();
    d.set_length_auto(0, 0, false);
    d.audio_only(0, 1).unwrap();
    let take = TakeSpec { file: "loop.wav".into(), frames: 96000, rate: 48000, beats: 4.0 };
    d.add_take(0, 1, &take, "Take").unwrap();
    d.set_audio_in(0, 1, &[0], Some(0), "Audio").unwrap();
    d.set_audio_offset(0, 0, 1, 240, "Offset").unwrap();
    let midi = MidiEvent { sound: 0, position: 480, kind: MidiKind::PitchBend(8000) };
    d.edit_midi("Bend", 0, 0, &[], &[midi]).unwrap();
    let level = ModTarget { slot: None, field: "level".into() };
    for chain in [Chain::Group(0), Chain::Sound(0, 0)] {
        d.set_modulation(chain, &level, 0, (0, PPQ), &[(240, 0.5)]).unwrap();
    }
    d.assign_pattern(0, 0, Some(0)).unwrap();
    let other = d.duplicate_scene(0).unwrap();
    let original = d.project().groups[0].patterns[0].clone();
    d.make_scene_unique(other).unwrap();
    let copy = &d.project().groups[0].patterns[1];
    assert_eq!(copy.audio, original.audio);
    assert_eq!(copy.midi, [midi]);
    assert_eq!(copy.mods, original.mods);
    assert_eq!((copy.start, copy.length), (120, 4 * PPQ));
    assert!(!d.length_is_auto(0, 1));
    d.set_audio_offset(0, 1, 1, 360, "Offset").unwrap();
    d.edit_midi("Delete", 0, 1, &[midi], &[]).unwrap();
    for chain in [Chain::Group(0), Chain::Sound(0, 0)] {
        d.clear_pattern_modulation(chain, 1).unwrap();
    }
    let reopened = Document::from_bytes(d.to_bytes().unwrap(), None).unwrap();
    let patterns = &reopened.project().groups[0].patterns;
    assert_eq!(patterns[0], original);
    assert_eq!(patterns[1].audio[0].offset, 360);
    assert!(patterns[1].midi.is_empty());
    assert!(patterns[1].mods.is_empty());
}
