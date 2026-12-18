use super::find::cards;
use super::plan::{Record, Stamp};
use super::store::*;
use std::path::PathBuf;

#[test]
fn what_the_sync_remembers_comes_back_as_it_was() {
    let s = Store {
        units: vec![Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "ab12".into() }],
        plugins_folder: Some(PathBuf::from("/Users/a/Linux plug-ins")),
        libraries: vec!["Deep Matter".into()],
        user_content: true,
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
