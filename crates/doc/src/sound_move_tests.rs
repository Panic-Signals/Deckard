//! Moving a sound within its group: everything of it goes with it, and undo and a
//! save and reload agree.
use crate::{Document, Target, channel::SoundRoute};
use deckard_model::{AudioDest, AudioSource, Color, Note, ScSource, lfo::Lfo};

fn note(sound: usize, position: i64) -> Note {
    Note { ratchet: Default::default(), expr: None, sound, position, length: 120, pitch: 60, velocity: 100, probability: 100 }
}

#[test]
fn sound_move_keeps_names_notes_routes_and_undo() {
    let mut d = Document::new_project().unwrap();
    d.add_group().unwrap();
    d.rename(Target::Sound(0, 0), "Kick").unwrap();
    d.rename(Target::Sound(0, 1), "Snare").unwrap();
    d.set_color(&[Target::Sound(0, 0)], Color::Palette(3)).unwrap();
    d.set_level(Target::Sound(0, 1), 0.5).unwrap();
    d.add_pattern(0, 0, "Beat").unwrap();
    d.edit_notes("Notes", 0, 0, &[], &[note(0, 0), note(0, 480), note(1, 240), note(2, 720)]).unwrap();
    // Its own routing, and others' to it.
    d.set_sound_route(0, 0, SoundRoute::Output(AudioDest::Group(1))).unwrap();
    d.set_sound_route(1, 0, SoundRoute::AudioIn(AudioSource::Sound(0, 0))).unwrap();
    d.set_sound_route(1, 1, SoundRoute::Aux(0, AudioDest::Sound(0, 1))).unwrap();
    d.set_sidechain(1, 2, 1, Some(ScSource::Sound(0, 0))).unwrap();
    d.set_lfo(Lfo { trigger: Some((0, 0)), ..Lfo::new(1) }).unwrap();
    d.set_lfo(Lfo { trigger: Some((1, 0)), ..Lfo::new(2) }).unwrap();
    let original = d.project().clone();
    let ids = d.sound_ids(0);

    d.swap_sounds(0, 0, 1).unwrap();
    let p = d.project();
    // What the move should make of the project: the two sounds in each other's
    // places, and every mention of either following it.
    let mut want = original.clone();
    want.groups[0].sounds.swap(0, 1);
    for n in &mut want.groups[0].patterns[0].notes {
        n.sound = [1, 0, 2][n.sound];
    }
    want.groups[0].patterns[0].notes.sort_by_key(|n| (n.position, n.sound));
    want.groups[1].sounds[0].channel.audio_in = AudioSource::Sound(0, 1);
    want.groups[1].sounds[1].channel.aux_dest[0] = AudioDest::Sound(0, 0);
    want.groups[1].sounds[2].channel.sidechain = vec![(1, ScSource::Sound(0, 1))];
    want.lfos[0].trigger = Some((0, 1));
    let mut got = p.clone();
    got.groups[0].patterns[0].notes.sort_by_key(|n| (n.position, n.sound));
    assert_eq!(got.groups[0].sounds[1].name, "Kick");
    assert_eq!(got.groups[0].sounds[1].color, Color::Palette(3));
    assert_eq!(got.groups[0].sounds[1].channel.dest, AudioDest::Group(1), "its routing with it");
    assert_eq!(got.groups[0].sounds[0].name, "Snare");
    assert_eq!(got.lfos[1].trigger, Some((1, 0)), "another group's stays");
    assert_eq!(got, want);
    assert_eq!(d.sound_ids(0)[..3], [ids[1], ids[0], ids[2]]);
    assert_eq!(d.undo_label(), Some("Move Sound"));

    let saved = Document::from_bytes(d.to_bytes().unwrap(), None).unwrap();
    assert_eq!(saved.project(), d.project());
    assert!(d.undo());
    assert_eq!(d.project(), &original);
    assert!(d.redo());
    d.swap_sounds(0, 1, 0).unwrap();
    assert_eq!(d.project(), &original);
}

#[test]
fn sound_move_rejects_missing_slots_and_same_slot_is_no_edit() {
    let mut d = Document::new_project().unwrap();
    let revision = d.revision();
    assert!(d.swap_sounds(0, 0, 99).is_err());
    assert!(d.swap_sounds(9, 0, 1).is_err());
    d.swap_sounds(0, 2, 2).unwrap();
    assert_eq!(d.revision(), revision);
}
