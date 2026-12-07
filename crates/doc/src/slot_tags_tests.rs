use crate::{Chain, Document, NewModule};

/// A preset loaded into a slot is tagged as Maschine tags it, and the project reads the
/// tags back, written out and read in again too.
#[test]
fn a_slots_tags_name_the_library_its_preset_came_from() {
    let mut d = Document::new_project().unwrap();
    d.add_group().unwrap();
    let kontakt = NewModule::Plugin {
        id: "Native Instruments:VST3:INSTR:5653544E694B377B6B6F6E74616B7420".into(),
        name: "Kontakt 7".into(),
        chunk: Vec::new(),
    };
    d.add_slot(0, 0, 0, &kontakt).unwrap();
    assert_eq!(d.slot_banks(Chain::Sound(0, 0)), [Vec::<String>::new()], "a new slot has none");
    let bank = vec!["Session Guitarist - Electric Sunburst".to_string(), String::new()];
    d.set_slot_tags(Chain::Sound(0, 0), 0, "Bonfire", "Native Instruments", &bank).unwrap();
    assert_eq!(d.slot_banks(Chain::Sound(0, 0)), [["Session Guitarist - Electric Sunburst"]]);
    assert_eq!(d.project().groups[0].sounds[0].slots[0].name, "Kontakt 7", "the slot keeps the plug-in's name");

    let again = Document::from_bytes(d.to_bytes().unwrap(), None).unwrap();
    assert_eq!(again.slot_banks(Chain::Sound(0, 0)), [["Session Guitarist - Electric Sunburst"]]);

    d.undo();
    assert_eq!(d.slot_banks(Chain::Sound(0, 0)), [Vec::<String>::new()], "one undo step");
}
