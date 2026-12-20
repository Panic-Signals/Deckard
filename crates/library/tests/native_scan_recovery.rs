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
