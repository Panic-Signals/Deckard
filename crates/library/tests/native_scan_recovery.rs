//! Scans that meet files they can't read, or files that arrive while they run.
use deckard_library::{user::Root, *};
use deckard_ni_content::{DiscoveryReport, Installation};
use std::path::Path;

fn report(root: &Path) -> DiscoveryReport {
    DiscoveryReport {
        installations: vec![Installation::registered("fixture", "Expansion", Some(root.into()), None)],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    }
}

fn scan(lib: &mut Library, discovery: DiscoveryReport, manual: Vec<Root>) -> ScanProgress {
    lib.begin_scan(ScanRequest { generation: 1, discovery, manual }).unwrap();
    loop {
        let progress = lib.scan_step(2).unwrap();
        if progress.finished {
            return progress;
        }
    }
}

#[cfg(unix)]
fn presets(lib: &mut Library) -> Vec<String> {
    lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items.into_iter().map(|item| item.name).collect()
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
}

/// Root reads everything, so a file can't be made unreadable for it.
#[cfg(unix)]
fn is_root() -> bool {
    unsafe { libc::geteuid() == 0 }
}

#[cfg(unix)]
#[test]
fn an_unreadable_file_does_not_hide_the_rest_of_its_library() {
    if is_root() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    for name in ["Good.nki", "Locked.nki"] {
        std::fs::write(root.join(name), b"opaque").unwrap();
    }
    set_mode(&root.join("Locked.nki"), 0o000);
    std::os::unix::fs::symlink(t.path().join("nowhere.nki"), root.join("Dangling.nki")).unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    let progress = scan(&mut lib, report(&root), vec![]);
    assert_eq!(presets(&mut lib), ["Good"]);
    assert!(progress.issues.iter().any(|issue| issue.contains("Locked.nki")), "{:?}", progress.issues);
    set_mode(&root.join("Locked.nki"), 0o644);
    scan(&mut lib, report(&root), vec![]);
    assert_eq!(presets(&mut lib), ["Good", "Locked"]);
}

#[cfg(unix)]
#[test]
fn indexed_presets_stay_while_their_folder_cannot_be_read() {
    if is_root() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    let locked = root.join("Locked");
    std::fs::create_dir_all(&locked).unwrap();
    std::fs::write(locked.join("Inside.nki"), b"opaque").unwrap();
    std::fs::write(root.join("Old.nki"), b"opaque").unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    set_mode(&locked, 0o000);
    std::fs::remove_file(root.join("Old.nki")).unwrap();
    std::fs::write(root.join("New.nki"), b"opaque").unwrap();
    scan(&mut lib, report(&root), vec![]);
    set_mode(&locked, 0o755);
    // What was read is up to date; only what couldn't be looked at is kept from before.
    assert_eq!(presets(&mut lib), ["Inside", "New"]);
}

#[test]
fn a_file_saved_behind_a_running_scan_stays_listed() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("User");
    std::fs::create_dir(&root).unwrap();
    for name in ["A.wav", "B.wav", "C.wav"] {
        std::fs::write(root.join(name), b"RIFF\x04\0\0\0WAVE").unwrap();
    }
    let manual = vec![Root { path: root.clone(), factory: false, product: None }];
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    lib.begin_scan(ScanRequest { generation: 1, discovery: Default::default(), manual: manual.clone() }).unwrap();
    // Four entries: the three files, then the end of the folder. The root isn't finished yet.
    lib.scan_step(4).unwrap();
    let saved = root.join("Saved.wav");
    std::fs::write(&saved, b"RIFF\x04\0\0\0WAVE").unwrap();
    lib.add_saved(&saved);
    while !lib.scan_step(64).unwrap().finished {}
    let names = |lib: &mut Library| -> Vec<String> {
        lib.query(&Query { user: true, ..Default::default() }).items.into_iter().map(|item| item.name).collect()
    };
    assert_eq!(names(&mut lib), ["A", "B", "C", "Saved"]);
    // The next scan judges it like any other file.
    std::fs::remove_file(&saved).unwrap();
    scan(&mut lib, Default::default(), manual);
    assert_eq!(names(&mut lib), ["A", "B", "C"]);
}

#[test]
fn refresh_hides_a_disconnected_sample_folder_until_it_returns() {
    let t = tempfile::tempdir().unwrap();
    let removable = t.path().join("Samples");
    let local = t.path().join("Samples-local");
    let offline = t.path().join("Offline");
    for (root, file) in [(&removable, "External.wav"), (&local, "Local.wav")] {
        std::fs::create_dir(root).unwrap();
        std::fs::write(root.join(file), b"RIFF\x04\0\0\0WAVE").unwrap();
    }
    let manual: Vec<_> = [&removable, &local].into_iter().map(|path| Root { path: path.clone(), factory: true, product: None }).collect();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    let context = BrowserContext { kind: Kind::OneShot, user: false };
    let query = Query { kind: context.kind, ..Default::default() };
    let names = |lib: &mut Library| -> Vec<String> {
        lib.prepare_browser_catalogs().unwrap();
        lib.ready_browser_catalog(context)
            .unwrap()
            .project(&FilterSelection::default(), &query)
            .results
            .items
            .iter()
            .map(|item| item.name.clone())
            .collect()
    };
    scan(&mut lib, Default::default(), manual.clone());
    assert_eq!(names(&mut lib), ["External", "Local"]);

    // Keep both settings entries while simulating an unplug and a reconnect.
    std::fs::rename(&removable, &offline).unwrap();
    let progress = scan(&mut lib, Default::default(), manual.clone());
    assert_eq!(names(&mut lib), ["Local"]);
    assert_eq!(progress.issues.len(), 1);
    assert!(progress.issues[0].contains(&*removable.to_string_lossy()));

    std::fs::rename(&offline, &removable).unwrap();
    let progress = scan(&mut lib, Default::default(), manual);
    assert!(progress.issues.is_empty());
    assert_eq!(names(&mut lib), ["External", "Local"]);
}

#[test]
fn an_empty_manual_path_keeps_both_sample_folders_in_the_browser() {
    let t = tempfile::tempdir().unwrap();
    let first = sample_folder(t.path(), "First folder", "First.wav");
    let second = sample_folder(t.path(), "Second folder", "Second.wav");
    let empty = Root { path: Default::default(), factory: true, product: None };
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, Default::default(), vec![first, second, empty.clone()]);
    assert_eq!(factory_sample_names(&mut lib), ["First", "Second"]);
    lib.scan(&[empty]).unwrap();
    lib.forget(Path::new(""));
    assert_eq!(factory_sample_names(&mut lib), ["First", "Second"]);
}

#[test]
fn refresh_hides_maschine_rows_from_a_disconnected_configured_folder() {
    dual_index_refresh(|root| root.into(), false, |_, _| {}, &["Local"]);
}

#[cfg(unix)]
#[test]
fn refresh_hides_maschine_rows_when_a_configured_symlink_loses_its_target() {
    dual_index_refresh(
        |root| {
            let alias = root.with_file_name("Alias");
            std::os::unix::fs::symlink(root, &alias).unwrap();
            alias
        },
        false,
        |_, _| {},
        &["Local"],
    );
}

#[cfg(unix)]
#[test]
fn refresh_resolves_the_accessible_parent_of_a_missing_configured_folder() {
    dual_index_refresh(
        |root| {
            let parent = root.parent().unwrap();
            let alias = parent.join("Alias");
            std::os::unix::fs::symlink(parent, &alias).unwrap();
            alias.join(root.file_name().unwrap())
        },
        true,
        |_, _| {},
        &["Local"],
    );
}

#[test]
fn refresh_hides_absent_maschine_rows_under_an_empty_mount_directory() {
    dual_index_refresh(|root| root.into(), false, |root, _| std::fs::create_dir(root).unwrap(), &["Local"]);
}

#[cfg(unix)]
#[test]
fn refresh_preserves_maschine_rows_under_an_unreadable_subtree() {
    if is_root() {
        return;
    }
    dual_index_refresh(
        |root| root.into(),
        false,
        |root, _| {
            let bank = root.join("Bank");
            std::fs::create_dir_all(&bank).unwrap();
            set_mode(&bank, 0o000);
        },
        &["External", "Local"],
    );
}

fn dual_index_refresh(
    configure: impl FnOnce(&Path) -> std::path::PathBuf,
    start_without_resolved_root: bool,
    leave_behind: impl Fn(&Path, &Path),
    expected_offline: &[&str],
) {
    let t = tempfile::tempdir().unwrap();
    let removable = sample_folder(t.path(), "Samples/Bank", "External.wav").path.parent().unwrap().to_path_buf();
    let local = sample_folder(t.path(), "Samples-local", "Local.wav");
    let manual = vec![Root { path: configure(&removable), factory: true, product: None }, local.clone()];
    let offline = t.path().join("Offline");
    let ni_path = maschine_samples(t.path(), &removable, None);
    let original_ni = std::fs::read(&ni_path).unwrap();
    let index = t.path().join("db");
    let mut lib = Library::new(Some(ni_path.clone()), &index).unwrap();
    let mut reader = lib.browser_catalog_reader().unwrap();

    let initial = if start_without_resolved_root { vec![local.clone()] } else { manual.clone() };
    scan(&mut lib, Default::default(), initial);
    assert_eq!(factory_sample_names(&mut reader), ["External", "Local"]);
    lib = Library::new(Some(ni_path.clone()), &index).unwrap();

    std::fs::rename(&removable, &offline).unwrap();
    leave_behind(&removable, &offline);
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, expected_offline);

    if removable.is_dir() {
        #[cfg(unix)]
        if removable.join("Bank").is_dir() {
            set_mode(&removable.join("Bank"), 0o755);
        }
        std::fs::rename(&removable, t.path().join("Placeholder")).unwrap();
    }
    std::fs::rename(&offline, &removable).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["External", "Local"]);

    std::fs::rename(&removable, &offline).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    assert_eq!(factory_sample_names(&mut reader), ["Local"]);
    // Removing the folder from the scan request releases its Maschine rows.
    scan(&mut lib, Default::default(), vec![local]);
    assert_eq!(factory_sample_names(&mut reader), ["External", "Local"]);

    // The marker alone must invalidate the cached catalog even with no local rows left to prune.
    scan(&mut lib, Default::default(), manual);
    assert!(reader.usable_browser_catalog(BrowserContext { kind: Kind::OneShot, user: false }).is_none());
    assert_eq!(factory_sample_names(&mut reader), ["Local"]);
    assert_eq!(std::fs::read(ni_path).unwrap(), original_ni);
}

#[cfg(unix)]
#[test]
fn refresh_tracks_maschines_dangling_and_retargeted_directory_alias() {
    use std::{fs, os::unix::fs::symlink};

    let t = tempfile::tempdir().unwrap();
    let removable = sample_folder(t.path(), "Samples/Bank", "External.wav").path.parent().unwrap().to_path_buf();
    let local = sample_folder(t.path(), "Samples-local", "Local.wav");
    let other = sample_folder(t.path(), "Other", "Unrelated.wav");
    let alternate = sample_folder(t.path(), "Alternate/Bank", "External.wav").path.parent().unwrap().to_path_buf();
    let alias = t.path().join("Alias");
    let offline = t.path().join("Offline");
    // Use a relative target and two links so the missing Bank resolves through both.
    let link = t.path().join("Link");
    symlink("Samples", &link).unwrap();
    symlink("Link", &alias).unwrap();
    let manual = vec![Root { path: removable.clone(), factory: true, product: None }, local];
    let ni_path = maschine_samples(t.path(), &alias, Some(&other.path.join("Unrelated.wav")));
    let original_ni = fs::read(&ni_path).unwrap();
    let index = t.path().join("db");
    let mut lib = Library::new(Some(ni_path.clone()), &index).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    let mut reader = lib.browser_catalog_reader().unwrap();
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);

    fs::rename(&removable, &offline).unwrap();
    // Refresh from a cold process to rule out reliance on transient query caches.
    let mut lib = Library::new(Some(ni_path.clone()), &index).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);

    fs::remove_file(&link).unwrap();
    symlink(&alternate, &link).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);
    assert_eq!(alias.join("Bank/External.wav").canonicalize().unwrap(), alternate.join("Bank/External.wav").canonicalize().unwrap());

    fs::remove_file(&link).unwrap();
    symlink("Samples", &link).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);

    fs::rename(&offline, &removable).unwrap();
    scan(&mut lib, Default::default(), manual);
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);
    assert_eq!(fs::read(ni_path).unwrap(), original_ni);
}

#[cfg(unix)]
#[test]
fn refresh_hides_disconnected_nested_sample_links_in_deckard_index() {
    nested_link_recovery(false);
}

#[cfg(unix)]
#[test]
fn refresh_hides_disconnected_nested_sample_links_in_maschine_index() {
    nested_link_recovery(true);
}

#[cfg(unix)]
fn nested_link_recovery(with_maschine: bool) {
    use std::{fs, os::unix::fs::symlink};

    let t = tempfile::tempdir().unwrap();
    let samples = sample_folder(t.path(), "Samples", "Local.wav");
    let disk = sample_folder(t.path(), "Mount/Disk", "External.wav").path;
    let bank = samples.path.join("Bank");
    symlink(&disk, &bank).unwrap();
    let other = sample_folder(t.path(), "Other", "Unrelated.wav");
    let ni_path = with_maschine.then(|| maschine_samples(t.path(), &samples.path, Some(&other.path.join("Unrelated.wav"))));
    let original_ni = ni_path.as_ref().map(|path| fs::read(path).unwrap());
    let mut lib = Library::new(ni_path.clone(), &t.path().join("db")).unwrap();
    if !with_maschine {
        // Seed an existing Deckard entry outside the configured Samples root.
        scan(&mut lib, Default::default(), vec![other]);
    }
    let mut reader = lib.browser_catalog_reader().unwrap();
    let manual = vec![samples];
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);

    let mount = disk.parent().unwrap();
    if !is_root() {
        set_mode(mount, 0o000);
        let progress = scan(&mut lib, Default::default(), manual.clone());
        set_mode(mount, 0o755);
        assert!(progress.issues.iter().any(|issue| issue.contains("Bank")));
        check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);
    }

    let offline = disk.with_file_name("Offline");
    fs::rename(&disk, &offline).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);

    if let Some(ni_path) = &ni_path
        && !is_root()
    {
        // The target returns during a Maschine outage but is still inaccessible.
        fs::rename(&offline, &disk).unwrap();
        let offline_index = ni_path.with_extension("offline");
        fs::rename(ni_path, &offline_index).unwrap();
        set_mode(mount, 0o000);
        scan(&mut lib, Default::default(), manual.clone());
        fs::rename(&offline_index, ni_path).unwrap();
        let progress = scan(&mut lib, Default::default(), manual.clone());
        set_mode(mount, 0o755);
        assert!(progress.issues.iter().any(|issue| issue.contains("Bank")));
        check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);
    } else {
        fs::rename(&offline, &disk).unwrap();
    }

    let progress = scan(&mut lib, Default::default(), manual);
    assert!(progress.issues.is_empty(), "{:?}", progress.issues);
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);
    assert_eq!(ni_path.map(|path| fs::read(path).unwrap()), original_ni);
}

#[cfg(unix)]
#[test]
fn refresh_keeps_previously_hidden_samples_hidden_during_partial_recovery() {
    partial_recovery(false);
}

#[cfg(unix)]
#[test]
fn refresh_keeps_samples_hidden_through_a_maschine_index_outage() {
    partial_recovery(true);
}

#[cfg(unix)]
fn partial_recovery(interrupt_index: bool) {
    use std::fs;

    if is_root() {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let removable = sample_folder(t.path(), "Samples/Bank", "External.wav").path.parent().unwrap().to_path_buf();
    let local = sample_folder(t.path(), "Samples-local", "Local.wav");
    let other = sample_folder(t.path(), "Other", "Unrelated.wav");
    let offline = t.path().join("Offline");
    let manual = vec![Root { path: removable.clone(), factory: true, product: None }, local];
    let ni_path = maschine_samples(t.path(), &removable, Some(&other.path.join("Unrelated.wav")));
    let original_ni = fs::read(&ni_path).unwrap();
    let mut lib = Library::new(Some(ni_path.clone()), &t.path().join("db")).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    let mut reader = lib.browser_catalog_reader().unwrap();
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);

    fs::rename(&removable, &offline).unwrap();
    scan(&mut lib, Default::default(), manual.clone());
    check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);

    let bank = removable.join("Bank");
    fs::create_dir_all(&bank).unwrap();
    set_mode(&bank, 0o000);
    if interrupt_index {
        let offline_index = t.path().join("offline.db");
        fs::rename(&ni_path, &offline_index).unwrap();
        scan(&mut lib, Default::default(), manual.clone());
        let query = Query { kind: Kind::OneShot, ..Default::default() };
        assert_eq!(lib.query(&query).items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), ["Local"]);
        fs::rename(&offline_index, &ni_path).unwrap();
    }
    let partial = scan(&mut lib, Default::default(), manual.clone());
    set_mode(&bank, 0o755);
    assert!(partial.issues.iter().any(|issue| issue.contains("Bank")));
    check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);

    // Even a second uncertain walk must keep the same visibility.
    set_mode(&bank, 0o000);
    scan(&mut lib, Default::default(), manual.clone());
    set_mode(&bank, 0o755);
    check_sample_names(&mut lib, &mut reader, &["Local", "Unrelated"]);

    fs::copy(offline.join("Bank/External.wav"), bank.join("External.wav")).unwrap();
    scan(&mut lib, Default::default(), manual);
    check_sample_names(&mut lib, &mut reader, &["External", "Local", "Unrelated"]);
    assert_eq!(fs::read(ni_path).unwrap(), original_ni);
}

fn maschine_samples(dir: &Path, root: &Path, unrelated: Option<&Path>) -> std::path::PathBuf {
    let path = testing::fixture(dir);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("UPDATE k_content_path SET path=?1 WHERE id=1", [root.to_str().unwrap()]).unwrap();
    db.execute(
        "UPDATE k_sound_info SET file_name=?1, name='External', content_path_id=1 WHERE id=20",
        [root.join("Bank/External.wav").to_str().unwrap()],
    )
    .unwrap();
    if let Some(unrelated) = unrelated {
        db.execute(
            "INSERT INTO k_sound_info (id, name, file_name, content_path_id) VALUES (21, 'Unrelated', ?1, 2)",
            [unrelated.to_str().unwrap()],
        )
        .unwrap();
    }
    db.execute(
        "INSERT INTO p_sound_info_Oneshot_2 SELECT id,name,NULL,NULL,NULL,content_path_id,NULL FROM k_sound_info WHERE id IN (20, 21)",
        [],
    )
    .unwrap();
    path
}

#[track_caller]
fn check_sample_names(lib: &mut Library, reader: &mut Library, expected: &[&str]) {
    assert_eq!(factory_sample_names(reader), expected);
    let query = Query { kind: Kind::OneShot, ..Default::default() };
    assert_eq!(lib.query(&query).items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), expected);
}

fn sample_folder(dir: &Path, folder: &str, file: &str) -> Root {
    let path = dir.join(folder);
    std::fs::create_dir_all(&path).unwrap();
    std::fs::write(path.join(file), b"RIFF\x04\0\0\0WAVE").unwrap();
    Root { path, factory: true, product: None }
}

fn factory_sample_names(lib: &mut Library) -> Vec<String> {
    let context = BrowserContext { kind: Kind::OneShot, user: false };
    let query = Query { kind: context.kind, ..Default::default() };
    lib.prepare_browser_catalogs().unwrap();
    lib.ready_browser_catalog(context)
        .unwrap()
        .project(&FilterSelection::default(), &query)
        .results
        .items
        .iter()
        .map(|item| item.name.clone())
        .collect()
}
