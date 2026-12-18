use super::find::cards;
use super::plan::{Record, Stamp};
use super::store::*;
use std::path::PathBuf;

#[test]
fn what_the_sync_remembers_comes_back_as_it_was() {
    let s = Store {
        units: vec![Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "ab12".into() }],
        plugins_folder: Some(PathBuf::from("/Users/a/Linux plug-ins")),
        libraries_to_card: true,
        sample_folders: vec![PathBuf::from("/Volumes/music/Waves")],
        libraries: vec!["Deep Matter".into()],
        kinds: vec!["groups".into(), "samples".into()],
        pictures: true,
        projects: vec![PathBuf::from("/Users/a/Song.mxprj")],
        plugins: vec![PathBuf::from("/Users/a/Linux plug-ins/Surge XT.vst3")],
        records: vec![Record {
            desktop: PathBuf::from("/Users/a/Song.mxprj"),
            card: "Native Instruments/Maschine 3/Projects/Song.mxprj".into(),
            at: Stamp { size: 9, modified: 7 },
        }],
        left: vec![("Native Instruments/Maschine 3/Projects/Old.mxprj".into(), Stamp { size: 3, modified: 4 })],
    };
    let dir = tempfile::tempdir().unwrap();
    s.save(dir.path()).unwrap();
    assert_eq!(Store::load(dir.path()), s);
    assert_eq!(Store::load(&dir.path().join("none")), Store::default(), "none saved yet");
    assert_eq!(Store::from_json("not json"), Store::default());
}

#[test]
fn a_volume_is_a_maschine_card_when_it_has_both_folders() {
    let v = tempfile::tempdir().unwrap();
    let (card, other) = (v.path().join("DECKARD PLUS"), v.path().join("Photos"));
    for d in [card.join("Native Instruments"), card.join("DECKARD"), other.join("Native Instruments")] {
        std::fs::create_dir_all(d).unwrap();
    }
    assert_eq!(cards(&[card.clone(), other]), [card]);
}

/// Saved before kinds, "My Maschine content" ticked: what it held is ticked now.
#[test]
fn an_old_choice_of_my_content_becomes_its_kinds() {
    let s = Store::from_json(r#"{"user_content": true}"#);
    assert_eq!(s.kinds, ["groups", "sounds", "samples", "recordings", "exports", "presets"]);
    assert!(!s.pictures);
    assert!(Store::from_json(r#"{"user_content": false}"#).kinds.is_empty());
}

/// Sync all: everything found ticked.
#[test]
fn sync_all_ticks_everything() {
    use super::desk::Library;
    let look = super::Look {
        libraries: vec![Library { name: "Deep Matter".into(), path: "/L/Deep Matter".into(), size: 1 }],
        plugins: vec![PathBuf::from("/P/Surge XT.vst3")],
        projects: vec![(PathBuf::from("/U/Projects/Song.mxprj"), Stamp::default())],
        survey: Err(String::new()),
    };
    let mut s = Store::default();
    s.tick_all(&look);
    assert_eq!(s.kinds, ["groups", "sounds", "samples", "recordings", "exports", "presets", "other"]);
    assert!(s.pictures);
    assert_eq!(s.projects, [PathBuf::from("/U/Projects/Song.mxprj")]);
    assert_eq!(s.libraries, ["Deep Matter"]);
    assert_eq!(s.plugins, [PathBuf::from("/P/Surge XT.vst3")]);
}
