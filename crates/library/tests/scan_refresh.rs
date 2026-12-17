use deckard_library::{Item, Kind, Library, Query, ScanProgress, ScanRequest, user::Root};
use deckard_ni_content::{DiscoveryReport, Installation};
use std::path::Path;

fn request(root: &Path) -> ScanRequest {
    ScanRequest {
        generation: 1,
        discovery: DiscoveryReport {
            installations: vec![Installation::registered("fixture", "Expansion", Some(root.into()), None)],
            complete_sources: vec!["fixture".into()],
            ..Default::default()
        },
        manual: vec![],
    }
}

fn refresh(lib: &mut Library, request: ScanRequest, force: bool) -> usize {
    if force {
        lib.begin_scan(request).unwrap();
    } else if let Some(progress) = lib.begin_scan_if_changed(request).unwrap() {
        assert!(progress.finished && progress.unchanged);
        return progress.processed;
    }
    loop {
        let progress = lib.scan_step(64).unwrap();
        assert!(progress.issues.is_empty(), "{:?}", progress.issues);
        if progress.finished {
            return progress.processed;
        }
    }
}

#[test]
fn unchanged_libraries_skip_scanning_after_reopen_but_explicit_refresh_walks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    drop(lib);

    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
    assert_eq!(lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items.len(), 1);
    assert_eq!(refresh(&mut lib, request(&root), true), 1);
}

fn write_empty_ensemble(path: &Path) {
    // A readable NISound v1 root with an empty child list.
    let mut bytes = [0; 68];
    bytes[..8].copy_from_slice(&68u64.to_le_bytes());
    bytes[8..24].copy_from_slice(b"\x01\0\0\0hsin\x01\0\0\0\0\0\0\0");
    bytes[40..48].copy_from_slice(&20u64.to_le_bytes());
    bytes[48..56].copy_from_slice(b"DSINv\0\0\0");
    bytes[56..64].copy_from_slice(&1u32.to_le_bytes().repeat(2));
    std::fs::write(path, bytes).unwrap();
}

fn finish_scan(lib: &mut Library) -> ScanProgress {
    loop {
        let progress = lib.scan_step(64).unwrap();
        if progress.finished {
            return progress;
        }
    }
}

#[test]
fn a_tagged_wave_with_a_truncated_chunk_keeps_its_warning_and_allows_reuse() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    let sample = root.join("Hit.wav");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.bank = vec!["Expansion".into()];
    info.set_prop("\\@devicetypeflags", "4");
    deckard_library::testing::tagged_wav(&sample, &info);
    let valid = std::fs::read(&sample).unwrap();
    let mut malformed = valid.clone();
    if !malformed.len().is_multiple_of(2) {
        malformed.push(0);
    }
    // The sample's metadata is usable, but a trailing chunk claims bytes beyond EOF.
    malformed.extend(b"JUNK\x10\0\0\0");
    let riff_size = (malformed.len() - 8) as u32;
    malformed[4..8].copy_from_slice(&riff_size.to_le_bytes());
    std::fs::write(&sample, malformed).unwrap();
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(None, &index).unwrap();

    assert!(lib.begin_scan_if_changed(request(&root)).unwrap().is_none());
    let scanned = finish_scan(&mut lib);
    assert_eq!(scanned.processed, 1);
    assert_eq!(lib.query(&Query::default()).items[0].path, sample);
    assert_eq!(scanned.issues.len(), 1);
    assert!(scanned.issues[0].contains("Hit.wav: truncated chunk"));

    let cached = lib.begin_scan_if_changed(request(&root)).unwrap().expect("the first unchanged check should reuse the index");
    assert!(cached.unchanged);
    assert_eq!(cached.processed, 0);
    assert_eq!(cached.issues, scanned.issues);
    drop(lib);

    let mut lib = Library::new(None, &index).unwrap();
    let cached = lib.begin_scan_if_changed(request(&root)).unwrap().expect("the warning should survive restart");
    assert_eq!(cached.issues, scanned.issues);
    lib.begin_scan(request(&root)).unwrap();
    let refreshed = finish_scan(&mut lib);
    assert_eq!(refreshed.processed, 1);
    assert_eq!(refreshed.issues, scanned.issues);

    std::fs::write(&sample, valid).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
}

#[test]
fn a_user_preset_read_failure_retries_automatically_after_reopen() {
    use std::sync::atomic::{AtomicBool, Ordering};

    static FAIL_ONCE: AtomicBool = AtomicBool::new(true);
    fn read(path: &Path) -> std::io::Result<Option<Item>> {
        if path.file_stem().unwrap() == "Lead" && FAIL_ONCE.swap(false, Ordering::Relaxed) {
            return Err(std::io::Error::other("transient read failure"));
        }
        let name = std::fs::read_to_string(path)?;
        Ok((!name.is_empty()).then_some(Item { name, kind: Kind::Instrument, ..Default::default() }))
    }

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("User");
    std::fs::create_dir(&root).unwrap();
    for (file, content) in [("Lead.nksf", "Lead"), ("Bass.nksf", "Bass"), ("Unsupported.nksf", "")] {
        std::fs::write(root.join(file), content).unwrap();
    }
    let index = dir.path().join("library.db3");
    let open = || {
        let mut lib = Library::new(None, &index).unwrap();
        lib.set_reader(read);
        lib
    };
    let request = || ScanRequest {
        generation: 1,
        discovery: DiscoveryReport::default(),
        manual: vec![Root { path: root.clone(), factory: false, product: None }],
    };
    let query = Query { kind: Kind::Instrument, user: true, ..Default::default() };
    let mut lib = open();
    assert!(lib.begin_scan_if_changed(request()).unwrap().is_none());
    let first = finish_scan(&mut lib);
    let items = lib.query(&query).items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].name, "Bass");
    drop(lib);

    let mut lib = open();
    assert!(lib.begin_scan_if_changed(request()).unwrap().is_none(), "must retry the failed read");
    assert_eq!(first.issues.len(), 1);
    assert!(first.issues[0].contains("Lead.nksf"));
    let retried = finish_scan(&mut lib);
    assert!(retried.issues.is_empty());
    let items = lib.query(&query).items;
    assert_eq!(items.len(), 2);
    assert!(items.iter().any(|item| item.name == "Lead"));
    let cached = lib.begin_scan_if_changed(request()).unwrap().expect("unsupported preset should not prevent reuse");
    assert!(cached.unchanged && cached.issues.is_empty());
    assert_eq!(cached.processed, 0);
}

#[test]
fn an_ensemble_without_snapshots_keeps_its_warning_without_repeating_the_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let ensemble = root.join("Empty.ens");
    write_empty_ensemble(&ensemble);
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(None, &index).unwrap();

    assert!(lib.begin_scan_if_changed(request(&root)).unwrap().is_none());
    let scanned = finish_scan(&mut lib);
    assert_eq!(scanned.processed, 1);
    assert_eq!(scanned.issues.len(), 1);
    assert!(scanned.issues[0].contains("ensemble has no supported snapshot bank"));
    let cached = lib.begin_scan_if_changed(request(&root)).unwrap().expect("unchanged ensemble should not trigger another scan");
    assert!(cached.finished && cached.unchanged);
    assert_eq!(cached.processed, 0);
    assert_eq!(cached.issues, scanned.issues);
    drop(lib);

    let mut lib = Library::new(None, &index).unwrap();
    let cached = lib.begin_scan_if_changed(request(&root)).unwrap().expect("the warning should survive a restart");
    assert!(cached.finished && cached.unchanged);
    assert_eq!(cached.issues, scanned.issues);
    std::fs::remove_file(ensemble).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    let cached = lib.begin_scan_if_changed(request(&root)).unwrap().unwrap();
    assert!(cached.unchanged && cached.issues.is_empty());
}

#[test]
fn a_failed_ensemble_read_still_requires_a_retry() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    write_empty_ensemble(&root.join("Empty.ens"));
    let incomplete = root.join("Incomplete.ens");
    std::fs::write(&incomplete, []).unwrap();
    let mut lib = Library::new(None, &dir.path().join("library.db3")).unwrap();

    assert!(lib.begin_scan_if_changed(request(&root)).unwrap().is_none());
    let scanned = finish_scan(&mut lib);
    assert_eq!(scanned.issues.len(), 2);
    assert!(scanned.issues.iter().any(|issue| issue.contains("Incomplete.ens")));
    assert!(lib.begin_scan_if_changed(request(&root)).unwrap().is_none());
    std::fs::remove_file(incomplete).unwrap();
    assert_eq!(finish_scan(&mut lib).issues.len(), 1);
}

#[test]
fn starring_a_preset_updates_the_browser_without_rescanning() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let mut lib = Library::new(None, &dir.path().join("library.db3")).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    lib.prepare_browser_catalogs().unwrap();

    let query = Query { kind: Kind::Instrument, ..Default::default() };
    let item = lib.query(&query).items.remove(0);
    lib.set_favorite_item(&item, true);
    assert!(lib.query(&query).items[0].favorite);
    assert!(!lib.browser_catalogs_current());
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
}

#[test]
fn unstarring_a_preset_keeps_the_completed_scan_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let index = dir.path().join("library.db3");
    let query = Query { kind: Kind::Instrument, ..Default::default() };
    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    let item = lib.query(&query).items.remove(0);
    lib.set_favorite_item(&item, true);
    assert!(lib.query(&query).items[0].favorite);
    assert_eq!(refresh(&mut lib, request(&root), true), 1);

    lib.set_favorite_item(&item, false);
    drop(lib);
    let mut lib = Library::new(None, &index).unwrap();
    assert!(!lib.query(&query).items[0].favorite);
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
}

#[test]
fn favorite_writes_between_batches_keep_the_completed_scan_reusable() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    let query = Query { kind: Kind::Instrument, ..Default::default() };
    let item = lib.query(&query).items.remove(0);

    lib.begin_scan(request(&root)).unwrap();
    assert!(!lib.scan_step(1).unwrap().finished);
    let mut writer = Library::new(None, &index).unwrap();
    writer.set_favorite_item(&item, true);
    loop {
        let progress = lib.scan_step(64).unwrap();
        assert!(progress.issues.is_empty(), "{:?}", progress.issues);
        if progress.finished {
            assert_eq!(progress.processed, 1);
            break;
        }
    }

    assert_eq!(refresh(&mut lib, request(&root), false), 0);
    assert!(lib.query(&query).items[0].favorite);
}

#[test]
fn removing_an_index_row_triggers_repair_even_when_files_are_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);

    let writer = rusqlite::Connection::open(index).unwrap();
    assert_eq!(writer.execute("DELETE FROM native_items", []).unwrap(), 1);
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    assert_eq!(lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items.len(), 1);
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
}

#[test]
fn nested_additions_removals_and_in_place_edits_trigger_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    let bank = root.join("Bank");
    std::fs::create_dir_all(&bank).unwrap();
    let old = bank.join("Old.nki");
    std::fs::write(&old, b"opaque").unwrap();
    let mut lib = Library::new(None, &dir.path().join("library.db3")).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);

    let new = bank.join("New.nki");
    std::fs::write(&new, b"opaque").unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 2);
    std::fs::write(&new, b"edited without changing the directory").unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 2);
    std::fs::remove_file(old).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);

    let items = lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].path, new);
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
}

#[test]
fn canceled_walk_does_not_certify_an_incomplete_index() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("First.nki"), b"opaque").unwrap();
    let index = dir.path().join("library.db3");
    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);

    lib.begin_scan(request(&root)).unwrap();
    assert!(!lib.scan_step(1).unwrap().finished);
    lib.cancel_scan().unwrap();
    drop(lib);
    let mut lib = Library::new(None, &index).unwrap();
    assert_eq!(refresh(&mut lib, request(&root), false), 1);
    assert_eq!(refresh(&mut lib, request(&root), false), 0);
}

#[test]
fn a_new_manual_folder_is_indexed_and_its_unchanged_files_are_reused() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("User");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Hit.wav"), b"RIFF\x04\0\0\0WAVE").unwrap();
    let mut lib = Library::new(None, &dir.path().join("library.db3")).unwrap();
    let mut request = ScanRequest { generation: 1, discovery: Default::default(), manual: vec![] };
    assert_eq!(refresh(&mut lib, request.clone(), false), 0);
    request.manual.push(deckard_library::user::Root { path: root, factory: false, product: None });
    assert_eq!(refresh(&mut lib, request.clone(), false), 1);
    assert_eq!(refresh(&mut lib, request, false), 0);
    assert_eq!(lib.query(&Query { user: true, ..Default::default() }).items[0].name, "Hit");
}

#[cfg(target_os = "linux")]
#[test]
fn a_new_wine_registration_is_discovered_and_indexed_automatically() {
    use deckard_ni_content::{DiscoveryRequest, discover};
    use std::{fs, os::unix::fs::symlink};
    let dir = tempfile::tempdir().unwrap();
    let prefix = dir.path().join("prefix");
    let drive = dir.path().join("drive");
    let root = drive.join("Expansion");
    fs::create_dir_all(prefix.join("dosdevices")).unwrap();
    fs::create_dir_all(&root).unwrap();
    symlink(&drive, prefix.join("dosdevices/c:")).unwrap();
    fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let registry = prefix.join("system.reg");
    fs::write(&registry, "WINE REGISTRY Version 2\n").unwrap();
    let discovery = DiscoveryRequest { explicit_wine_prefixes: vec![prefix], home: dir.path().join("home"), ..Default::default() };
    let request = || ScanRequest { generation: 1, discovery: discover(&discovery), manual: vec![] };
    let mut lib = Library::new(None, &dir.path().join("library.db3")).unwrap();
    assert_eq!(refresh(&mut lib, request(), false), 0);

    fs::write(
        &registry,
        r#"WINE REGISTRY Version 2
[Software\\Native Instruments\\Expansion] 1
"ContentDir"="C:\\Expansion"
"#,
    )
    .unwrap();
    assert_eq!(refresh(&mut lib, request(), false), 1);
    assert_eq!(refresh(&mut lib, request(), false), 0);
    assert_eq!(lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items[0].name, "Preset");
}
