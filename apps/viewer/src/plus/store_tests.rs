use super::desk::Library;
use super::find::cards;
use super::plan::{Past, Record, Stamp};
use super::store::*;
use std::path::PathBuf;

fn song(modified: u64) -> Past {
    Past {
        records: vec![Record {
            desktop: PathBuf::from("/Users/a/Song.mxprj"),
            card: "Native Instruments/Maschine 3/Projects/Song.mxprj".into(),
            at: Stamp { size: 9, modified },
        }],
        left: vec![("Native Instruments/Maschine 3/Projects/Old.mxprj".into(), Stamp { size: 3, modified: 4 })],
    }
}

#[test]
fn what_the_sync_remembers_comes_back_as_it_was() {
    let s = Store {
        units: vec![Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "ab12".into() }],
        plugins_folder: Some(PathBuf::from("/Users/a/Linux plug-ins")),
        libraries_to_stick: true,
        sample_folders: vec![PathBuf::from("/Volumes/music/Waves")],
        libraries: vec!["Deep Matter".into()],
        kinds: vec!["groups".into(), "samples".into()],
        pictures: true,
        projects: vec![PathBuf::from("/Users/a/Song.mxprj")],
        plugins: vec![PathBuf::from("/Users/a/Linux plug-ins/Surge XT.vst3")],
        cards: [("c1".to_string(), song(7)), ("c2".to_string(), song(8))].into(),
        speed: 4_200_000,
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
    let look = super::Look {
        libraries: vec![Library { name: "Deep Matter".into(), path: "/L/Deep Matter".into(), size: 1, ..Default::default() }],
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

/// The first time, everything small is ticked and no library; choices made are left alone.
#[test]
fn a_first_sync_starts_with_the_persons_own_things() {
    let look = super::Look {
        libraries: vec![Library { name: "Deep Matter".into(), ..Default::default() }],
        plugins: vec!["/p/Surge XT.vst3".into()],
        projects: vec![("/Song.mxprj".into(), Stamp { size: 1, modified: 1 })],
        survey: Err(String::new()),
    };
    let mut s = Store::default();
    assert!(!s.chosen());
    s.tick_first(&look);
    assert_eq!(s.kinds, ["groups", "sounds", "samples", "recordings", "presets"]);
    assert_eq!(s.projects, [PathBuf::from("/Song.mxprj")]);
    assert_eq!(s.plugins, [PathBuf::from("/p/Surge XT.vst3")]);
    assert!(s.pictures && s.libraries.is_empty() && s.chosen());
    let again = Store::from_json(&Store { speed: 5_000_000, ..s.clone() }.to_json());
    assert_eq!((again.speed, again.projects), (5_000_000, s.projects));
}

/// Everything ticked leaves out what nothing on the Maschine+ plays.
#[test]
fn ticking_everything_leaves_out_what_cannot_play_there() {
    let library = |name: &str, shelf| Library { name: name.into(), shelf, ..Default::default() };
    let look = super::Look {
        libraries: vec![library("Moebius Library", super::desk::Shelf::None), library("Monark", super::desk::Shelf::Reaktor)],
        plugins: Vec::new(),
        projects: Vec::new(),
        survey: Err(String::new()),
    };
    let mut s = Store::default();
    s.tick_all(&look);
    assert_eq!(s.libraries, ["Monark"]);
}

/// What one card's sync left says nothing of another's. What was kept before cards were
/// told apart goes to the first one synced, and to no other.
#[test]
fn each_card_is_remembered_by_itself() {
    let mut s = Store::from_json(
        r#"{"records": [{"desktop": "/Users/a/Song.mxprj", "card": "Native Instruments/Maschine 3/Projects/Song.mxprj",
            "size": 9, "modified": 7}],
            "left": [{"card": "Native Instruments/Maschine 3/Projects/Old.mxprj", "size": 3, "modified": 4}]}"#,
    );
    assert!(s.chosen());
    assert_eq!(Store::past(&s.cards, None), song(7));
    assert_eq!(Store::past(&s.cards, Some("c1")), song(7));
    s.synced("c1".into(), song(8));
    assert_eq!(Store::past(&s.cards, Some("c1")), song(8));
    assert_eq!(Store::past(&s.cards, Some("c2")), Past::default());
    assert_eq!(Store::past(&s.cards, None), Past::default());
}

/// The desktop's Tablet View announces its panels as DECKARD services too: they're no
/// Maschine+ to pair with.
#[test]
fn only_a_maschine_is_found() {
    let service = |name: &str, txt: &[(&str, &str)]| {
        mdns_sd::ServiceInfo::new("_deckard._tcp.local.", name, "x.local.", "192.168.1.9", 80, txt).unwrap().as_resolved_service()
    };
    assert_eq!(super::find::unit(&service("Jam", &[])), None);
    let found = super::find::unit(&service("DECKARD on deckard-plus", &[("path", "/_deckard/")])).unwrap();
    assert_eq!((found.name.as_str(), found.address.as_str()), ("DECKARD on deckard-plus", "192.168.1.9"));
}

/// New libraries go to the SD card unless the USB stick is chosen: writing a new image to
/// the stick erases what was synced there. The old setting, the stick unless the card was
/// chosen, is left behind.
#[test]
fn libraries_go_to_the_sd_card_unless_the_stick_is_chosen() {
    assert!(!Store::default().libraries_to_stick);
    assert!(!Store::from_json(r#"{"libraries_to_card": false}"#).libraries_to_stick);
    let stick = Store { libraries_to_stick: true, ..Store::default() };
    assert!(Store::from_json(&stick.to_json()).libraries_to_stick);
}
