use super::*;

#[test]
fn browser_details_look_up_each_selected_key_once() {
    let db = rusqlite::Connection::open_in_memory().unwrap();
    native_index::initialize(&db).unwrap();
    db.execute_batch(
        "INSERT INTO native_installations VALUES ('install','product','fixture','/samples',NULL,1);
         INSERT INTO native_selection VALUES ('product','install');
         WITH RECURSIVE seq(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM seq WHERE i<4096)
         INSERT INTO native_items SELECT 'sample-'||i,'product','sample-'||i,'',json_object('kind','OneShot') FROM seq;",
    )
    .unwrap();
    let keys = (1..=1024).map(|i| format!("sample-{i}")).collect::<Vec<_>>();
    let keys = serde_json::to_string(&keys).unwrap();
    let mut query = db.prepare(native_index::BROWSER_DETAILS_SQL).unwrap();
    let mut rows = query.query(rusqlite::params!["OneShot", keys]).unwrap();
    let mut count = 0;
    while rows.next().unwrap().is_some() {
        count += 1;
    }
    drop(rows);
    assert_eq!(count, 1024);
    let steps = query.get_status(rusqlite::StatementStatus::VmStep);
    assert!(steps < count * 100, "query scanned the catalog repeatedly: {steps} steps for {count} keys");
}

#[test]
fn native_query_only_deserializes_the_selected_product_and_skips_user_tab() {
    let t = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    let mut report = deckard_ni_content::DiscoveryReport::default();
    for name in ["A", "B"] {
        let root = t.path().join(name);
        std::fs::create_dir(&root).unwrap();
        std::fs::write(root.join("Hit.nki"), b"opaque preset").unwrap();
        report.installations.push(deckard_ni_content::Installation::registered("fixture", name, Some(root), None));
    }
    lib.begin_scan(ScanRequest { generation: 1, discovery: report, manual: vec![] }).unwrap();
    while !lib.scan_step(64).unwrap().finished {}
    lib.canonical_paths.clear();
    assert!(lib.query(&Query { kind: Kind::Instrument, user: true, ..Default::default() }).items.is_empty());
    assert!(lib.canonical_paths.is_empty());
    assert_eq!(lib.query(&Query { kind: Kind::Instrument, product: Some("A".into()), ..Default::default() }).items.len(), 1);
    assert_eq!(lib.canonical_paths.len(), 1, "only the selected product's paths should be resolved");
}

#[test]
fn unreadable_factory_ensemble_keeps_its_readable_siblings() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &dir.path().join("db")).unwrap();
    let root = dir.path().join("Library");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Broken.ens"), b"truncated ensemble").unwrap();
    std::fs::write(root.join("Separate.nrkt"), b"standalone").unwrap();
    let installation = deckard_ni_content::Installation::registered("fixture", "Synth", Some(root), None);
    let mut discovery = deckard_ni_content::DiscoveryReport::default();
    discovery.installations.push(installation);
    lib.begin_scan(ScanRequest { generation: 1, discovery, manual: vec![] }).unwrap();
    let progress = loop {
        let p = lib.scan_step(64).unwrap();
        if p.finished {
            break p;
        }
    };
    let rows = lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items;
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Separate"]);
    assert!(progress.issues.iter().any(|issue| issue.contains("Broken.ens")));
}

#[test]
#[ignore = "requires installed Prism, Spark and Reaktor Factory Selection"]
fn local_factory_snapshot_rows_without_maschine() {
    let root = std::path::PathBuf::from(std::env::var_os("DECKARD_REAKTOR_LIBRARY_ROOT").expect("installed library root"));
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &dir.path().join("db")).unwrap();
    let mut discovery = deckard_ni_content::DiscoveryReport::default();
    for product in ["Prism", "Reaktor Spark R2", "Reaktor Factory Selection R2"] {
        discovery.installations.push(deckard_ni_content::Installation::registered("fixture", product, Some(root.join(product)), None));
    }
    lib.begin_scan(ScanRequest { generation: 1, discovery, manual: vec![] }).unwrap();
    while !lib.scan_step(64).unwrap().finished {}
    for (product, kind, expected) in [
        ("Prism", Kind::Instrument, 349),
        ("Prism", Kind::Effect, 50),
        ("Spark", Kind::Instrument, 190),
        ("Reaktor", Kind::Instrument, 415),
    ] {
        let rows = lib.query(&Query { kind, product: Some(product.into()), ..Default::default() }).items;
        assert_eq!(rows.len(), expected, "{product} {kind:?}");
        let mut keys = std::collections::HashSet::new();
        for row in rows {
            assert!(keys.insert(row.favorite_key()));
            assert!(row.uuid.is_some());
            if product == "Reaktor" {
                assert_eq!(row.bank.get(1).map(|s| s.as_str()), row.path.file_stem().and_then(|s| s.to_str()));
            }
        }
    }
}

#[test]
fn factory_snapshot_migrates_only_the_matching_old_favorite() {
    let dir = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &dir.path().join("db")).unwrap();
    let source = dir.path().join("Rack.ens");
    let bare = native_index::key("product", "Rack.ens");
    lib.own.set_favorite(&source, true).unwrap();
    lib.own.set_favorite_key(&bare, true).unwrap();
    let mut keys = Vec::new();
    for program in 0..2 {
        let reference = deckard_ni_content::metadata::ReaktorSnapshotRef {
            selector: [program as u8 + 1; 16],
            bank: 0,
            program,
            offset: 100,
            size: 200,
        };
        let uuid = reference.uuid();
        let key = format!("{bare}#{uuid}");
        if program == 1 {
            lib.own.set_favorite_key(&format!("{}#{uuid}", source.display()), true).unwrap();
        }
        let item = Item {
            name: "Twin".into(),
            path: source.clone(),
            uuid: Some(uuid),
            reaktor_snapshot: Some(reference),
            native_key: Some(key.clone()),
            ..Default::default()
        };
        native_index::stage(&lib.own.db, "product", "test", &item).unwrap();
        keys.push(key);
    }
    native_index::publish(&lib.own.db, "product", &mut Default::default()).unwrap();
    let favorites = lib.own.favorite_keys();
    assert!(!favorites.contains(&keys[0]));
    assert!(favorites.contains(&keys[1]));
}
