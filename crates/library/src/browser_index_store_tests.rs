use super::*;
use rusqlite::Connection;

#[test]
fn committed_browser_reads_do_not_block_the_scanner_writer() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::new(None, &dir.path().join("library.db3")).unwrap();
    lib.own.db.busy_timeout(std::time::Duration::ZERO).unwrap();
    let reader = lib.browser_catalog_reader().unwrap();
    let snapshot = reader.own.db.unchecked_transaction().unwrap();
    let revision = source_revision(&snapshot).unwrap();

    lib.own.db.execute_batch("BEGIN IMMEDIATE; INSERT INTO favorites VALUES ('preset'); COMMIT;").unwrap();
    assert_eq!(source_revision(&snapshot).unwrap(), revision);
    snapshot.commit().unwrap();
    assert!(source_revision(&reader.own.db).unwrap() > revision);
}

#[test]
fn metadata_refresh_preserves_the_prepared_catalog_until_the_preset_moves() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    let install = deckard_ni_content::Installation::registered("fixture", "Synth", Some(dir.path().into()), None);
    let owner = install.product_id.clone();
    crate::native_index::catalog(&lib.own.db, &deckard_ni_content::DiscoveryReport { installations: vec![install], ..Default::default() })
        .unwrap();
    let mut aliases = Default::default();
    let mut item = crate::Item {
        kind: Kind::Instrument,
        name: "Preset".into(),
        product: Some("Synth".into()),
        path: dir.path().join("preset.nksf"),
        native_key: Some(crate::native_index::key(&owner, "preset.nksf")),
        ..Default::default()
    };
    crate::native_index::stage(&lib.own.db, &owner, "old fingerprint", &item).unwrap();
    assert_eq!(crate::native_index::publish(&lib.own.db, &owner, &mut aliases).unwrap(), (true, false));
    lib.prepare_browser_catalogs().unwrap();

    crate::native_index::stage(&lib.own.db, &owner, "same metadata", &item).unwrap();
    assert_eq!(crate::native_index::publish(&lib.own.db, &owner, &mut aliases).unwrap(), (false, false));
    assert!(lib.browser_catalogs_current());

    item.author = "Updated author".into();
    crate::native_index::stage(&lib.own.db, &owner, "new fingerprint", &item).unwrap();
    assert_eq!(crate::native_index::publish(&lib.own.db, &owner, &mut aliases).unwrap(), (true, false));
    drop(lib);
    let lib = Library::new(None, &path).unwrap();
    let context = BrowserContext { kind: Kind::Instrument, user: false };
    assert!(matches!(lib.usable_browser_catalog(context), Some((_, false))));

    item.path = dir.path().join("moved.nksf");
    crate::native_index::stage(&lib.own.db, &owner, "moved fingerprint", &item).unwrap();
    assert_eq!(crate::native_index::publish(&lib.own.db, &owner, &mut aliases).unwrap(), (true, true));
    assert!(lib.usable_browser_catalog(context).is_none());
}

#[test]
fn prepared_browser_catalogs_reopen_and_reject_revoked_or_damaged_rows() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let root = dir.path().join("sounds");
    std::fs::create_dir(&root).unwrap();
    let context = crate::BrowserContext { kind: crate::Kind::OneShot, user: true };
    let query = crate::Query { kind: context.kind, user: true, ..Default::default() };
    let mut lib = crate::Library::new(None, &path).unwrap();
    lib.add_entry(crate::Item { kind: context.kind, user: true, name: "First".into(), path: root.join("first.wav"), ..Default::default() });
    let expectation = lib.try_browser_snapshot(context).unwrap().project(&Default::default(), &query);
    lib.prepare_browser_catalogs().unwrap();
    drop(lib);
    let mut lib = crate::Library::new(None, &path).unwrap();
    assert_eq!(lib.ready_browser_catalog(context).unwrap().project(&Default::default(), &query), expectation);
    lib.own.db.execute("UPDATE browser_ready_catalogs SET payload = X'00'", []).unwrap();
    assert!(lib.ready_browser_catalog(context).is_none());
    lib.prepare_browser_catalogs().unwrap();
    assert!(lib.ready_browser_catalog(context).is_some());
    lib.forget(&root);
    drop(lib);
    let lib = crate::Library::new(None, &path).unwrap();
    assert!(lib.ready_browser_catalog(context).is_none());
}

#[test]
fn source_revision_tracks_commits_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let lib = crate::Library::new(None, &path).unwrap();
    let initial = source_revision(&lib.own.db).unwrap();
    lib.own.db.execute("INSERT INTO favorites VALUES ('test')", []).unwrap();
    let added = source_revision(&lib.own.db).unwrap();
    assert!(added > initial);
    {
        let txn = lib.own.db.unchecked_transaction().unwrap();
        txn.execute("DELETE FROM favorites WHERE path = 'test'", []).unwrap();
        assert!(source_revision(&txn).unwrap() > added);
    }
    assert_eq!(source_revision(&lib.own.db).unwrap(), added);
    Connection::open(&path).unwrap().execute("DELETE FROM favorites WHERE path = 'test'", []).unwrap();
    drop(lib);
    let reopened = crate::Library::new(None, &path).unwrap();
    assert!(source_revision(&reopened.own.db).unwrap() > added);
}

#[test]
fn unchanged_native_discovery_and_publication_keep_prepared_catalogs_current() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("instrument");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nfm8"), b"empty fixture").unwrap();
    let mut lib = crate::Library::new(None, &dir.path().join("library.db")).unwrap();
    let installation = deckard_ni_content::Installation::registered("fixture", "FM8", Some(root), None);
    let discovery = deckard_ni_content::DiscoveryReport {
        installations: vec![installation],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    };
    let scan = |lib: &mut Library| {
        lib.begin_scan(crate::ScanRequest { generation: 1, discovery: discovery.clone(), manual: vec![] }).unwrap();
        while !lib.scan_step(64).unwrap().finished {}
    };
    scan(&mut lib);
    lib.prepare_browser_catalogs().unwrap();
    assert!(lib.browser_catalogs_current());
    scan(&mut lib);
    assert!(lib.browser_catalogs_current());
    let report = deckard_ni_content::DiscoveryReport { complete_sources: vec!["fixture".into()], ..Default::default() };
    lib.begin_scan(crate::ScanRequest { generation: 2, discovery: report, manual: vec![] }).unwrap();
    assert!(!lib.browser_catalogs_current());
    assert!(lib.usable_browser_catalog(BrowserContext { kind: Kind::Instrument, user: false }).is_none());
}

#[test]
fn reopen_serves_last_complete_native_generation_after_addition_but_rejects_removal() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let root = dir.path().join("FM8");
    std::fs::create_dir(&root).unwrap();
    let original = root.join("First.nfm8");
    std::fs::write(&original, b"fixture").unwrap();
    let installation = deckard_ni_content::Installation::registered("fixture", "FM8", Some(root.clone()), None);
    let discovery = deckard_ni_content::DiscoveryReport {
        installations: vec![installation],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    };
    let scan = |lib: &mut Library| {
        lib.begin_scan(crate::ScanRequest { generation: 1, discovery: discovery.clone(), manual: vec![] }).unwrap();
        while !lib.scan_step(64).unwrap().finished {}
    };
    let context = BrowserContext { kind: Kind::Instrument, user: false };
    let q = crate::Query { kind: context.kind, ..Default::default() };
    let mut lib = Library::new(None, &path).unwrap();
    scan(&mut lib);
    lib.prepare_browser_catalogs().unwrap();
    std::fs::write(root.join("Second.nfm8"), b"fixture").unwrap();
    scan(&mut lib);
    drop(lib);

    let mut lib = Library::new(None, &path).unwrap();
    assert!(!lib.browser_catalogs_current());
    let (previous, current) = lib.usable_browser_catalog(context).expect("additions leave the previous generation usable");
    assert!(!current);
    assert_eq!(previous.project(&Default::default(), &q).results.items.len(), 1);
    lib.prepare_browser_catalogs().unwrap();
    let (replacement, current) = lib.usable_browser_catalog(context).unwrap();
    assert!(current);
    assert_eq!(replacement.project(&Default::default(), &q).results.items.len(), 2);

    std::fs::remove_file(original).unwrap();
    scan(&mut lib);
    drop(lib);
    let lib = Library::new(None, &path).unwrap();
    assert!(lib.usable_browser_catalog(context).is_none());
}

#[test]
fn migrating_without_revocation_history_rejects_an_older_payload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let context = BrowserContext { kind: Kind::Instrument, user: false };
    let mut lib = Library::new(None, &path).unwrap();
    lib.prepare_browser_catalogs().unwrap();
    lib.own.db.execute("INSERT INTO native_items VALUES ('native-key', 'product', 'One.nfm8', 'fingerprint', '{}')", []).unwrap();
    assert!(lib.usable_browser_catalog(context).is_some());
    lib.own.db.execute_batch("DROP TABLE browser_visibility_floor").unwrap();
    drop(lib);
    let lib = Library::new(None, &path).unwrap();
    assert!(lib.usable_browser_catalog(context).is_none());
}

#[test]
fn progressive_startup_stops_at_a_source_change_between_contexts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let mut lib = Library::new(None, &path).unwrap();
    lib.prepare_browser_catalogs().unwrap();
    let writer = Connection::open(path).unwrap();
    let first = BrowserContext { kind: Kind::Instrument, user: false };
    let second = BrowserContext { kind: Kind::Loop, user: false };
    let mut visited = Vec::new();
    assert!(!lib.visit_ready_browser_catalogs([first, second], |context, _| {
        visited.push(context);
        writer.execute("INSERT INTO favorites VALUES ('changed')", []).unwrap();
        true
    }));
    assert_eq!(visited, [first]);
}

#[test]
fn nested_pending_presets_refresh_in_readers_and_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let ni = crate::testing::fixture(dir.path());
    let index = dir.path().join("library.db3");
    let root = dir.path().join("Third Party");
    let nested = root.join("Bank/Presets");
    std::fs::create_dir_all(&nested).unwrap();
    let db = Connection::open(&ni).unwrap();
    db.execute("INSERT INTO k_content_path VALUES(3, ?1, 2, 'Synth', 2)", [root.to_str().unwrap()]).unwrap();
    drop(db);
    let context = BrowserContext { kind: Kind::Instrument, user: false };
    let names = |catalog: crate::BrowserCatalog| {
        catalog.project(&Default::default(), &Default::default()).results.items.iter().map(|i| i.name.clone()).collect::<Vec<_>>()
    };
    std::fs::write(nested.join("First.nki"), []).unwrap();
    let mut lib = Library::new(Some(ni.clone()), &index).unwrap();
    let mut reader = lib.browser_catalog_reader().unwrap();
    assert_eq!(names(reader.try_browser_snapshot(context).unwrap()), ["First"]);
    lib.prepare_browser_catalogs().unwrap();
    assert_eq!(names(reader.ready_browser_catalog(context).unwrap()), ["First"]);

    std::fs::rename(nested.join("First.nki"), nested.join("Second.nki")).unwrap();
    lib.begin_scan(crate::ScanRequest { generation: 1, discovery: Default::default(), manual: vec![] }).unwrap();
    while !lib.scan_step(64).unwrap().finished {}
    assert!(reader.usable_browser_catalog(context).is_none());
    reader.refresh_external_sources().unwrap();
    assert_eq!(names(reader.try_browser_snapshot(context).unwrap()), ["Second"]);
    reader.prepare_browser_catalogs().unwrap();
    drop(reader);
    drop(lib);
    let still_current = Library::new(Some(ni.clone()), &index).unwrap();
    assert_eq!(names(still_current.ready_browser_catalog(context).unwrap()), ["Second"]);
    drop(still_current);

    std::fs::remove_file(nested.join("Second.nki")).unwrap();
    std::fs::create_dir(nested.join("New Bank")).unwrap();
    std::fs::write(nested.join("New Bank/Third.nki"), []).unwrap();
    let mut reopened = Library::new(Some(ni), &index).unwrap();
    assert!(reopened.usable_browser_catalog(context).is_none());
    assert_eq!(names(reopened.try_browser_snapshot(context).unwrap()), ["Third"]);
}

#[test]
fn broken_optional_pending_schema_keeps_the_user_catalog_available() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("library.db3");
    let path = dir.path().join("Mine.wav");
    let mut lib = Library::new(None, &index).unwrap();
    lib.add_saved(&path);
    drop(lib);
    let ni = dir.path().join("komplete.db3");
    Connection::open(&ni).unwrap().execute("CREATE TABLE k_content_path(state INTEGER)", []).unwrap();
    let mut lib = Library::new(Some(ni), &index).unwrap();
    assert!(lib.ni_error.is_some());
    lib.begin_scan(crate::ScanRequest { generation: 1, discovery: Default::default(), manual: vec![] }).unwrap();
    while !lib.scan_step(64).unwrap().finished {}
    let mut reader = lib.browser_catalog_reader().unwrap();
    let context = BrowserContext { kind: Kind::OneShot, user: true };
    let rows = reader.try_browser_snapshot(context).unwrap().project(&Default::default(), &Default::default());
    assert_eq!(rows.results.items[0].path, path);
    assert!(reader.ni_error.is_some());
}

#[cfg(unix)]
#[test]
fn pending_directory_names_can_contain_non_utf8_bytes() {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt};
    let dir = tempfile::tempdir().unwrap();
    let ni = crate::testing::fixture(dir.path());
    let root = dir.path().join("Pending");
    std::fs::create_dir(&root).unwrap();
    match std::fs::create_dir(root.join(OsStr::from_bytes(b"bank-\xff"))) {
        Ok(()) => {}
        // Some filesystems reject names that are not valid UTF-8.
        Err(err) if matches!(err.raw_os_error(), Some(libc::EILSEQ | libc::EINVAL)) => return,
        Err(err) => panic!("creating non-UTF-8 directory: {err}"),
    }
    Connection::open(&ni).unwrap().execute("INSERT INTO k_content_path VALUES(3, ?1, 2, 'Synth', 2)", [root.to_str().unwrap()]).unwrap();
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(Some(ni.clone()), &index).unwrap();
    lib.prepare_browser_catalogs().unwrap();
    drop(lib);
    let reopened = Library::new(Some(ni), &index).unwrap();
    assert!(reopened.browser_catalogs_current());
}

/// The index is rebuilt from the files, so a commit needn't wait for the drive: on a slow
/// USB stick (the Maschine+), each did, and scanning held up everything else written to it.
#[test]
fn commits_dont_wait_for_the_drive() {
    let dir = tempfile::tempdir().unwrap();
    let lib = Library::new(None, &dir.path().join("library.db3")).unwrap();
    let reader = lib.browser_catalog_reader().unwrap();
    for db in [&lib.own.db, &reader.own.db] {
        let level: i64 = db.pragma_query_value(None, "synchronous", |r| r.get(0)).unwrap();
        assert_eq!(level, 1, "NORMAL");
    }
}
