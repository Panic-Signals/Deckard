use super::*;

fn item(name: &str, paths: &[&[&str]], characters: &[&str]) -> Item {
    Item {
        kind: Kind::Instrument,
        name: name.into(),
        path: format!("{name}.nksf").into(),
        types: paths.iter().map(|path| strings(path)).collect(),
        characters: strings(characters),
        ..Default::default()
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).into()).collect()
}

fn catalog(items: Vec<Item>) -> (tempfile::TempDir, Library) {
    let temp = tempfile::tempdir().unwrap();
    let mut library = Library::new(None, &temp.path().join("db")).unwrap();
    for item in items {
        library.add_entry(item);
    }
    (temp, library)
}

const INSTRUMENTS: BrowserContext = BrowserContext { kind: Kind::Instrument, user: false };

fn names(projection: &BrowserProjection) -> Vec<&str> {
    projection.results.items.iter().map(|item| item.name.as_str()).collect()
}

fn labels(choices: &[FacetChoice]) -> Vec<(&str, usize)> {
    choices.iter().map(|choice| (choice.label.as_str(), choice.count)).collect()
}

#[test]
fn absent_product_does_not_hide_unfiltered_destination() {
    let (_temp, mut library) = catalog(vec![
        Item { product: Some("MASSIVE".into()), ..item("Bass", &[&["Bass"]], &[]) },
        Item { kind: Kind::Effect, product: Some("RAUM".into()), ..item("Hall", &[&["Reverb"]], &[]) },
        Item { kind: Kind::Effect, ..item("Unclassified", &[], &[]) },
    ]);
    let instrument = library.resolve_browser(INSTRUMENTS, &FilterSelection::default(), &Query::default());
    let selection = FilterSelection { product: Some(instrument.products[0].key.clone()), ..Default::default() };
    let effects = library.resolve_browser(BrowserContext { kind: Kind::Effect, user: false }, &selection, &Query::default());
    assert_eq!(effects.effective.product, None);
    assert_eq!(labels(&effects.products), [("RAUM", 1)]);
    assert_eq!(names(&effects), ["Hall", "Unclassified"]);
}

#[test]
fn type_paths_use_full_identity_and_or_prefix_matches() {
    let (_temp, mut library) = catalog(vec![
        item("A", &[&["Bass", "Synth", "Bright"], &["Lead", "Synth"]], &["Analog", "Digital", "Analog"]),
        item("B", &[&["Bass", "Synth", "Dark"]], &["Digital"]),
        item("C", &[&["Lead", "Synth"]], &["Clean"]),
        item("D", &[&["Lead", "Acoustic"]], &["Analog"]),
        item("E", &[], &["Analog"]),
    ]);
    let selection = FilterSelection {
        types: [
            (vec![], strings(&["Bass", "Lead"]).into_iter().collect()),
            (strings(&["Bass"]), strings(&["Synth"]).into_iter().collect()),
            (strings(&["Lead"]), strings(&["Synth"]).into_iter().collect()),
        ]
        .into(),
        characters: strings(&["Analog", "Digital"]).into_iter().collect(),
        ..Default::default()
    };
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(projected.effective.types, [strings(&["Bass", "Synth"]), strings(&["Lead", "Synth"])]);
    assert_eq!(projected.effective.characters, selection.characters);
    assert_eq!(projected.types.len(), 3);
    assert_eq!(labels(&projected.types[0].choices), [("Bass", 2), ("Lead", 3)]);
    assert_eq!(projected.types[1].parent, ["Bass"]);
    assert_eq!(labels(&projected.types[1].choices), [("Synth", 2)]);
    assert_eq!(projected.types[2].parent, ["Lead"]);
    assert_eq!(labels(&projected.types[2].choices), [("Acoustic", 1), ("Synth", 2)]);
    assert_eq!(labels(&projected.characters), [("Analog", 1), ("Clean", 1), ("Digital", 2)]);
    assert_eq!(names(&projected), ["A", "B"]);
}

#[test]
fn missing_child_does_not_broaden_its_eligible_sibling() {
    let (_temp, mut library) = catalog(vec![item("A", &[&["Bass", "Analog"]], &[]), item("D", &[&["Bass", "Digital"]], &[])]);
    let mut selection = FilterSelection {
        types: [
            (vec![], strings(&["Bass"]).into_iter().collect()),
            (strings(&["Bass"]), strings(&["Analog", "Acoustic"]).into_iter().collect()),
        ]
        .into(),
        ..Default::default()
    };
    let analog = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(analog.effective.types, [strings(&["Bass", "Analog"])]);
    assert_eq!(names(&analog), ["A"]);
    selection.types.get_mut(&strings(&["Bass"])).unwrap().remove("Analog");
    let bass = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(bass.effective.types, [strings(&["Bass"])]);
    assert_eq!(names(&bass), ["A", "D"]);
}

#[test]
fn same_labels_do_not_merge_unrelated_products_or_banks() {
    let manual = |name, vendor: &str, product: &str, bank| Item {
        vendor: vendor.into(),
        product: Some(product.into()),
        bank: strings(&[product, bank, "Sub"]),
        ..item(name, &[], &[])
    };
    let (_temp, mut library) = catalog(vec![
        manual("Acme A", "Acme", "Piano", "Factory"),
        manual("Acme B", "ACME", "PIANO", "Other"),
        manual("Roadie", "Roadie", "Piano", "Factory"),
    ]);
    let mut selection = FilterSelection::default();
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(projected.products.len(), 2);
    let acme = projected.products.iter().find(|product| product.count == 2).unwrap();
    let roadie = projected.products.iter().find(|product| product.count == 1).unwrap();
    selection.product = Some(acme.key.clone());
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(names(&projected), ["Acme A", "Acme B"]);
    let factory = projected.banks[0][0].key.clone();
    let other = projected.banks[0][1].key.clone();
    selection.banks.insert(acme.key.clone(), vec![factory.clone()]);
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(names(&projected), ["Acme A"]);
    let factory_sub = projected.banks[1][0].key.clone();
    selection.banks.insert(acme.key.clone(), vec![other.clone(), factory_sub]);
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(projected.effective.bank, [other]);
    assert_eq!(names(&projected), ["Acme B"]);
    selection.product = Some(roadie.key.clone());
    selection.banks.insert(roadie.key.clone(), vec![factory]);
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert!(projected.effective.bank.is_empty());
    assert_eq!(labels(&projected.banks[0]), [("Factory", 1)]);
    assert_eq!(names(&projected), ["Roadie"]);
}

#[test]
fn search_and_favorites_do_not_erase_eligible_filters() {
    let bass = Item { product: Some("MASSIVE".into()), bank: strings(&["MASSIVE", "Factory"]), ..item("Bass", &[&["Bass"]], &["Analog"]) };
    let (_temp, mut library) = catalog(vec![bass, item("Lead", &[&["Lead"]], &["Digital"]), item("Untagged", &[], &[])]);
    library.set_favorite(std::path::Path::new("Lead.nksf"), true);
    let unfiltered = library.resolve_browser(INSTRUMENTS, &FilterSelection::default(), &Query::default());
    let product = unfiltered.products[0].key.clone();
    let mut selection = FilterSelection {
        product: Some(product.clone()),
        types: [(vec![], strings(&["Bass"]).into_iter().collect())].into(),
        characters: strings(&["Analog"]).into_iter().collect(),
        ..Default::default()
    };
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    let bank = projected.banks[0][0].key.clone();
    selection.banks.insert(product, vec![bank]);
    let expected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    for query in [Query { text: "Lead".into(), ..Default::default() }, Query { favorites: true, ..Default::default() }] {
        let projected = library.resolve_browser(INSTRUMENTS, &selection, &query);
        assert_eq!(projected.effective, expected.effective);
        assert_eq!(projected.products, expected.products);
        assert_eq!(projected.banks, expected.banks);
        assert_eq!(projected.types, expected.types);
        assert_eq!(projected.characters, expected.characters);
        assert!(names(&projected).is_empty());
    }
}

#[test]
fn third_type_level_replaces_character_control_for_sounds() {
    let (_temp, mut library) = catalog(vec![
        Item { kind: Kind::Sound, ..item("Electric", &[&["Instruments", "Bass", "Electric"]], &[]) },
        Item { kind: Kind::Sound, ..item("Acoustic", &[&["Instruments", "Bass", "Acoustic"]], &["Analog"]) },
    ]);
    let selection = FilterSelection {
        types: [
            (vec![], strings(&["Instruments"]).into_iter().collect()),
            (strings(&["Instruments"]), strings(&["Bass"]).into_iter().collect()),
            (strings(&["Instruments", "Bass"]), strings(&["Electric"]).into_iter().collect()),
        ]
        .into(),
        characters: strings(&["Analog"]).into_iter().collect(),
        ..Default::default()
    };
    let projected = library.resolve_browser(BrowserContext { kind: Kind::Sound, user: false }, &selection, &Query::default());
    assert_eq!(projected.effective.types, [strings(&["Instruments", "Bass", "Electric"])]);
    assert_eq!(labels(&projected.types[2].choices), [("Acoustic", 1), ("Electric", 1)]);
    assert!(projected.characters.is_empty());
    assert!(projected.effective.characters.is_empty());
    assert_eq!(names(&projected), ["Electric"]);
}

#[test]
fn native_browser_product_spans_installations_and_preserves_bank_metadata() {
    let temp = tempfile::tempdir().unwrap();
    let mut library = Library::new(None, &temp.path().join("db")).unwrap();
    let mut report = deckard_ni_content::DiscoveryReport::default();
    for (owner, product, preset) in [("Expansion A", "Massive", "A"), ("Expansion B", "MASSIVE", "B"), ("Reaktor", "Reaktor", "C")] {
        let root = temp.path().join(owner);
        std::fs::create_dir(&root).unwrap();
        let path = root.join(format!("{preset}.nki"));
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.set_prop("\\@devicetypeflags", "1");
        info.name = preset.into();
        info.bank = strings(&[product, owner]);
        let data = mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16]);
        std::fs::write(path, data).unwrap();
        report.installations.push(deckard_ni_content::Installation::registered("fixture", owner, Some(root), None));
    }
    library.begin_scan(ScanRequest { generation: 1, discovery: report, manual: vec![] }).unwrap();
    while !library.scan_step(64).unwrap().finished {}

    let mut selection = FilterSelection::default();
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    let massive = projected.products.iter().find(|product| product.label.eq_ignore_ascii_case("Massive")).unwrap();
    assert_eq!(massive.count, 2);
    assert_eq!(projected.products.len(), 2);
    selection.product = Some(massive.key.clone());
    let projected = library.resolve_browser(INSTRUMENTS, &selection, &Query::default());
    assert_eq!(names(&projected), ["A", "B"]);
    assert_eq!(labels(&projected.banks[0]), [("Expansion A", 1), ("Expansion B", 1)]);
    assert_eq!(projected.results.items[0].bank, ["Massive", "Expansion A"]);
    assert_ne!(projected.results.items[0].favorite_key(), projected.results.items[1].favorite_key());
}

#[test]
fn warm_all_product_all_reuses_the_merged_rows() {
    let (_temp, mut library) = catalog(vec![Item { product: Some("Piano".into()), ..item("Keys", &[], &[]) }, item("Untagged", &[], &[])]);
    let native = Item { kind: Kind::Instrument, native_key: Some("native".into()), ..item("Zap", &[], &[]) };
    library
        .own
        .db
        .execute_batch(
            "INSERT INTO native_installations VALUES('i','p','fixture','/native',NULL,1);
        INSERT INTO native_selection VALUES('p','i')",
        )
        .unwrap();
    library
        .own
        .db
        .execute("INSERT INTO native_items VALUES('native','p','Zap.nksf','f',?1)", [serde_json::to_string(&native).unwrap()])
        .unwrap();
    use std::sync::atomic::{AtomicUsize, Ordering};
    static STATEMENTS: AtomicUsize = AtomicUsize::new(0);
    library.own.db.trace_v2(
        rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
        Some(|_| {
            STATEMENTS.fetch_add(1, Ordering::Relaxed);
        }),
    );
    let all = FilterSelection::default();
    let scope = Query::default();
    let first = library.resolve_browser(INSTRUMENTS, &all, &scope);
    assert_eq!(names(&first), ["Keys", "Untagged", "Zap"]);
    assert!(STATEMENTS.swap(0, Ordering::Relaxed) > 0);
    library.canonical_paths.clear();
    let piano = FilterSelection { product: Some(first.products[0].key.clone()), ..Default::default() };
    let second = library.resolve_browser(INSTRUMENTS, &piano, &scope);
    let last = library.resolve_browser(INSTRUMENTS, &all, &scope);
    assert_eq!(names(&second), ["Keys"]);
    assert_eq!(first, last);
    assert_eq!(STATEMENTS.load(Ordering::Relaxed), 0, "warm edits must not read native headers, details or ownership");
    assert!(library.canonical_paths.is_empty(), "warm edits must not canonicalize a source path");
    assert!(std::ptr::eq(&first.results.items[0], &second.results.items[0]));
}

#[test]
fn committed_local_edits_replace_warm_snapshots_and_preserve_published_rows() {
    let (temp, mut library) = catalog(vec![]);
    let path = temp.path().join("Hit.wav");
    std::fs::write(&path, []).unwrap();
    let context = BrowserContext { kind: Kind::OneShot, user: true };
    let all = FilterSelection::default();
    let scope = Query::default();
    let empty = library.resolve_browser(context, &all, &scope);
    library.add_saved(&path);
    let listed = library.resolve_browser(context, &all, &scope);
    assert_eq!(names(&listed), ["Hit"]);
    library.set_favorite_item(&listed.results.items[0], true);
    let starred = library.resolve_browser(context, &all, &Query { favorites: true, ..Default::default() });
    assert_eq!(names(&starred), ["Hit"]);
    let visibility = library.browser_visibility_generation();
    library.set_favorite_item(&starred.results.items[0], false);
    assert_eq!(library.browser_visibility_generation(), visibility, "favoriting does not remove a library item");
    assert!(library.resolve_browser(context, &all, &Query { favorites: true, ..Default::default() }).results.items.is_empty());
    assert_eq!(names(&library.resolve_browser(context, &all, &scope)), ["Hit"]);
    library.forget(temp.path());
    assert_eq!(empty, library.resolve_browser(context, &all, &scope));
    assert!(!listed.results.items[0].favorite);
    assert!(starred.results.items[0].favorite);
}

#[test]
fn staging_and_cancel_keep_the_complete_generation_until_native_publication() {
    let (temp, mut library) = catalog(vec![]);
    let root = temp.path().join("Factory");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("First.nki"), b"opaque preset").unwrap();
    let mut discovery = deckard_ni_content::DiscoveryReport::default();
    discovery.installations.push(deckard_ni_content::Installation::registered("fixture", "A", Some(root.clone()), None));
    let request = ScanRequest { generation: 1, discovery, manual: vec![] };
    library.begin_scan(request.clone()).unwrap();
    let before = library.browser_generation();
    let snapshot = library.browser_snapshot(INSTRUMENTS);
    assert!(snapshot.project(&FilterSelection::default(), &Query::default()).results.items.is_empty());
    assert_eq!(library.scan_step(1).unwrap().processed, 1);
    assert_eq!(library.browser_generation(), before);
    library.cancel_scan().unwrap();
    assert_eq!(library.browser_generation(), before);
    library.begin_scan(request.clone()).unwrap();
    assert_eq!(library.browser_generation(), before);
    while !library.scan_step(8).unwrap().finished {}
    assert!(library.browser_generation() > before);
    let listed = library.resolve_browser(INSTRUMENTS, &FilterSelection::default(), &Query::default());
    assert_eq!(names(&listed), ["First"]);
    let published = library.browser_generation();
    library.begin_scan(request.clone()).unwrap();
    while !library.scan_step(8).unwrap().finished {}
    assert_eq!(library.browser_generation(), published, "revalidating identical native content should keep warm catalogs");

    std::fs::remove_file(root.join("First.nki")).unwrap();
    library.begin_scan(request).unwrap();
    while !library.scan_step(8).unwrap().finished {}
    assert!(library.browser_visibility_generation() > published);
    assert!(library.resolve_browser(INSTRUMENTS, &FilterSelection::default(), &Query::default()).results.items.is_empty());
}

#[test]
fn refresh_reloads_optional_maschine_rows_on_a_warm_context() {
    let temp = tempfile::tempdir().unwrap();
    let path = testing::fixture(temp.path());
    let mut lib = Library::new(Some(path.clone()), &temp.path().join("own")).unwrap();
    let context = BrowserContext { kind: Kind::Loop, user: false };
    let before = lib.resolve_browser(context, &FilterSelection::default(), &Query::default());
    assert_eq!(before.results.items.len(), 3);
    rusqlite::Connection::open(path).unwrap().execute("UPDATE k_content_path SET state=4 WHERE alias='Deep Matter'", []).unwrap();
    lib.begin_scan(ScanRequest { generation: 1, discovery: Default::default(), manual: vec![] }).unwrap();
    let refreshed = lib.resolve_browser(context, &FilterSelection::default(), &Query::default());
    assert!(refreshed.results.items.is_empty());
    assert_eq!(before.results.items.len(), 3);
}

#[test]
fn refresh_checks_external_commits_without_discarding_an_unchanged_maschine_context() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("own");
    let mut lib = Library::new(Some(testing::fixture(temp.path())), &path).unwrap();
    let request = ScanRequest { generation: 1, discovery: Default::default(), manual: vec![] };
    let current = lib.browser_generation();
    let before = lib.resolve_browser(INSTRUMENTS, &FilterSelection::default(), &Query::default());
    lib.begin_scan(request.clone()).unwrap();
    assert_eq!(lib.browser_generation(), current, "ordinary scans leave unchanged Maschine data available");
    let mut external = Library::new(None, &path).unwrap();
    external.add_entry(item("New preset", &[], &[]));
    lib.begin_scan(request).unwrap();
    let after = lib.resolve_browser(INSTRUMENTS, &FilterSelection::default(), &Query::default());
    assert_eq!(after.results.items.len(), before.results.items.len() + 1);
    assert!(names(&after).contains(&"New preset"));
}

#[test]
fn scoped_counts_and_equal_name_order_use_the_first_eligible_merged_row() {
    let entry = |path: &str, product: &str, bank: &str, vendor: &str| Item {
        path: path.into(),
        vendor: vendor.into(),
        product: Some(product.into()),
        bank: strings(&[bank, "Factory"]),
        ..item("Keys", &[&["Piano"], &["piano"]], &["Soft", "soft"])
    };
    let (_temp, mut lib) = catalog(vec![
        entry("z.nksf", "Libraries", "BANK", "A"),
        entry("b.nksf", "LIBRARIES", "Bank", "A"),
        entry("a.nksf", "Libraries", "Excluded", "B"),
    ]);
    let scope = Query { products: strings(&["Bank", "bank"]), vendor: Some("a".into()), ..Default::default() };
    let snapshot = lib.browser_snapshot(INSTRUMENTS);
    let filtered = snapshot.project(&Default::default(), &scope);
    assert_eq!(labels(&filtered.products), [("LIBRARIES", 2)]);
    assert_eq!(labels(&filtered.types[0].choices), [("Piano", 2), ("piano", 2)]);
    assert_eq!(labels(&filtered.characters), [("Soft", 2), ("soft", 2)]);
    assert_eq!(filtered.results.items.iter().map(|item| item.path.to_str().unwrap()).collect::<Vec<_>>(), ["b.nksf", "z.nksf"]);
    let unfiltered = snapshot.project(&Default::default(), &Default::default());
    assert_eq!(labels(&unfiltered.products), [("Libraries", 3)]);
}

#[test]
fn failed_favorite_write_rolls_back_both_override_tables() {
    let (_temp, mut library) = catalog(vec![item("Key", &[], &[])]);
    let key = "Key.nksf";
    library.set_favorite_key(key, false);
    let before = library.browser_generation();
    library
        .own
        .db
        .execute_batch(
            "CREATE TRIGGER reject_override BEFORE DELETE ON not_favorites
        BEGIN SELECT RAISE(FAIL,'cannot remove suppression'); END",
        )
        .unwrap();
    library.set_favorite_key(key, true);
    assert!(!library.own.favorite_keys().contains(key));
    assert!(library.own.not_favorite_keys().contains(key));
    assert_eq!(library.browser_generation(), before);
}

#[test]
fn a_locked_catalog_read_retries_without_a_generation_change() {
    let (temp, mut library) = catalog(vec![item("Factory", &[], &[]), Item { user: true, ..item("User", &[], &[]) }]);
    // Keep covering filesystems where WAL is unavailable.
    library.own.db.query_row("PRAGMA journal_mode = DELETE", [], |row| row.get::<_, String>(0)).unwrap();
    library.own.db.busy_timeout(std::time::Duration::ZERO).unwrap();
    let writer = rusqlite::Connection::open(temp.path().join("db")).unwrap();
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let user = BrowserContext { user: true, ..INSTRUMENTS };
    let generation = library.browser_generation();
    assert!(library.try_browser_snapshot(INSTRUMENTS).is_err());
    assert!(library.try_browser_snapshot(user).is_err());
    writer.execute_batch("ROLLBACK").unwrap();
    assert_eq!(library.browser_generation(), generation);
    for (context, name) in [(INSTRUMENTS, "Factory"), (user, "User")] {
        let snapshot = library.try_browser_snapshot(context).unwrap();
        assert_eq!(names(&snapshot.project(&FilterSelection::default(), &Query::default())), [name]);
    }
}

#[test]
fn explicit_vendor_scope_normalizes_known_aliases_without_matching_unknowns() {
    let (_temp, mut library) = catalog(vec![
        Item { vendor: "NATIVE INSTRUMENTS GmbH".into(), ..item("Keys", &[], &[]) },
        Item { vendor: "Native Instruments".into(), ..item("Lead", &[], &[]) },
        Item { vendor: "Native Insturments".into(), ..item("Strings", &[], &[]) },
        item("Unknown", &[], &[]),
    ]);
    let query = Query { kind: Kind::Instrument, vendor: Some(" native  instruments ".into()), ..Default::default() };
    let projected = library.resolve_browser(INSTRUMENTS, &Default::default(), &query);
    assert_eq!(names(&projected), ["Keys", "Lead", "Strings"]);
    let rows = library.query(&query);
    assert_eq!(rows.items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), names(&projected));
}

#[test]
fn vendor_scope_infers_only_within_one_installation_and_browser_product() {
    let (temp, mut library) = catalog(vec![]);
    let mut discovery = deckard_ni_content::DiscoveryReport::default();
    for (owner, product, preset, vendor) in [
        ("Expansion A", "Massive", "Tagged bass", "Acme"),
        ("Expansion A", "MASSIVE", "Tagged lead", " ACME "),
        ("Expansion A", "Massive", "Untagged bass", ""),
        ("Expansion A", "FM8", "Other product", ""),
        ("Expansion B", "Massive", "Other installation", ""),
        ("Expansion C", "Massive", "Tagged clash A", "Acme"),
        ("Expansion C", "Massive", "Tagged clash B", "Roadie"),
        ("Expansion C", "Massive", "Ambiguous vendor", ""),
    ] {
        let root = temp.path().join(owner);
        if !root.exists() {
            std::fs::create_dir(&root).unwrap();
            discovery.installations.push(deckard_ni_content::Installation::registered("fixture", owner, Some(root.clone()), None));
        }
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.set_prop("\\@devicetypeflags", "1");
        info.name = preset.into();
        info.vendor = vendor.into();
        info.bank = strings(&[product, owner]);
        let data = mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16]);
        std::fs::write(root.join(format!("{preset}.nki")), data).unwrap();
    }
    library.begin_scan(ScanRequest { generation: 1, discovery, manual: vec![] }).unwrap();
    while !library.scan_step(64).unwrap().finished {}

    let scope = Query { vendor: Some("acme".into()), ..Default::default() };
    let projected = library.resolve_browser(INSTRUMENTS, &Default::default(), &scope);
    assert_eq!(names(&projected), ["Tagged bass", "Tagged clash A", "Tagged lead", "Untagged bass"]);
    let absent_product =
        Query { kind: Kind::Instrument, product: Some("Other".into()), vendor: Some(" Acme  ".into()), ..Default::default() };
    assert_eq!(library.query(&absent_product).products, ["MASSIVE", "Massive"]);
    let all = library.resolve_browser(INSTRUMENTS, &Default::default(), &Query::default());
    assert_eq!(all.results.items.len(), 8);
}

#[test]
fn vendor_choices_precede_product_and_hide_only_incompatible_descendants() {
    let preset = |name, vendor: &str, bank, ty, character| Item {
        vendor: vendor.into(),
        product: Some("Piano".into()),
        bank: strings(&["Piano", bank]),
        ..item(name, &[&[ty]], &[character])
    };
    let (_temp, mut library) = catalog(vec![
        preset("Berlin", "Native Instruments GmbH", "Berlin", "Keys", "Warm"),
        preset("Baltic", " native instruments ", "Baltic", "Keys", "Bright"),
        preset("Upright", "Roadie", "Vintage", "Acoustic", "Clean"),
        item("Unknown", &[], &[]),
    ]);
    let mut selection = FilterSelection::default();
    let scope = Query::default();
    let all = library.resolve_browser(INSTRUMENTS, &selection, &scope);
    assert_eq!(labels(&all.vendors), [("Native Instruments", 2), ("Roadie", 1)]);
    assert_eq!(labels(&all.products), [("Piano", 2), ("Piano", 1)]);
    assert_eq!(names(&all), ["Baltic", "Berlin", "Unknown", "Upright"]);

    selection.vendor = Some("NATIVE INSTRUMENTS GmbH".into());
    selection.product = Some(all.products[0].key.clone());
    selection.banks.insert(all.products[0].key.clone(), vec!["Berlin".into()]);
    selection.types.insert(Vec::new(), ["Keys".into()].into());
    selection.characters.insert("Warm".into());
    let native = library.resolve_browser(INSTRUMENTS, &selection, &scope);
    assert_eq!(native.effective.vendor.as_deref(), Some("native instruments"));
    assert_eq!(native.vendors, all.vendors);
    assert_eq!(labels(&native.products), [("Piano", 2)]);
    assert_eq!(names(&native), ["Berlin"]);

    selection.vendor = Some("roadie".into());
    let roadie = library.resolve_browser(INSTRUMENTS, &selection, &scope);
    assert_eq!(labels(&roadie.products), [("Piano", 1)]);
    assert_eq!(roadie.effective.product, None);
    assert!(roadie.effective.bank.is_empty());
    assert!(roadie.effective.types.is_empty());
    assert!(roadie.effective.characters.is_empty());
    assert_eq!(names(&roadie), ["Upright"]);

    selection.vendor = None;
    let cleared = library.resolve_browser(INSTRUMENTS, &selection, &scope);
    assert_eq!(cleared.effective, EffectiveFilters { vendor: None, ..native.effective });
    assert_eq!(names(&cleared), ["Berlin"]);
}
