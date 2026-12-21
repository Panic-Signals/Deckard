//! Replay the audit's picker and search checks against a refreshed Deckard index.
use deckard_library::{BrowserContext, FilterSelection, Kind, Library, Query};
use rusqlite::{Connection, OpenFlags};
use std::collections::BTreeSet;

#[test]
#[ignore = "requires a refreshed index with the audited Factory libraries"]
fn audited_factory_searches_and_banks() {
    let source = std::env::var_os("DECKARD_BROWSER_TEST_INDEX").expect("path to the refreshed Deckard library.db3");
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("index.db");
    // Include committed WAL data, and keep the running application's index read-only.
    let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]).unwrap();
    let library = Library::new(None, &copy).unwrap();
    let catalog = |kind| library.ready_browser_catalog(BrowserContext { kind, user: false }).expect("finished Browser refresh");
    for (kind, search, expected) in [
        (Kind::Instrument, "Agent Provocateur", 1),
        (Kind::Instrument, "7 Smurfs", 0),
        (Kind::Instrument, "Bassilicum", 0),
        (Kind::OneShot, "Goldy Retro C4", 0),
    ] {
        let q = Query { text: search.into(), ..Default::default() };
        assert_eq!(catalog(kind).project(&Default::default(), &q).results.items.len(), expected, "{search}");
    }
    let instruments = catalog(Kind::Instrument);
    let products = instruments.project(&Default::default(), &Default::default()).products;
    for (product, present, absent) in [
        ("Reaktor", "Carbon 2", &["Spiral", "Limelite"][..]),
        (
            "Massive X",
            "Massive X Library",
            &[
                "Massive X 1.0 Library",
                "Massive X 1.1 Library",
                "Massive X 1.2 Library",
                "Massive X 1.3 Library",
                "Massive X 1.4 Library",
                "Patch and Play",
            ][..],
        ),
    ] {
        let key = products.iter().find(|p| p.label == product).unwrap().key.clone();
        let selection = FilterSelection { product: Some(key), ..Default::default() };
        let filtered = instruments.project(&selection, &Default::default());
        let banks: BTreeSet<_> = filtered.banks[0].iter().map(|b| b.label.as_str()).collect();
        assert!(banks.contains(present), "{product}: {present}");
        for name in absent {
            assert!(!banks.contains(name), "{product}: {name}");
        }
    }
}

#[test]
#[ignore = "requires a refreshed index with both Reaktor Factory installations"]
fn matching_reaktor_snapshots_are_listed_once() {
    let source = std::env::var_os("DECKARD_BROWSER_TEST_INDEX").expect("path to the refreshed Deckard library.db3");
    let dir = tempfile::tempdir().unwrap();
    let copy = dir.path().join("index.db");
    let db = Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    db.execute("VACUUM INTO ?1", [copy.to_str().unwrap()]).unwrap();
    let library = Library::new(None, &copy).unwrap();
    let catalog = library.ready_browser_catalog(BrowserContext { kind: Kind::Instrument, user: false }).unwrap();
    let selection = FilterSelection { product: Some("Reaktor".into()), ..Default::default() };
    let browser = catalog.project(&selection, &Default::default());
    for (bank, expected) in [("Carbon 2", 86), ("Lazerbass", 198), ("Newscool", 70), ("Space Drone", 61)] {
        let choice = browser.banks[0].iter().find(|choice| choice.label == bank).unwrap();
        assert_eq!(choice.count, expected, "{bank}");
    }
}
