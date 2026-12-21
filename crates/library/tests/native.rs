use deckard_library::{user::Root, *};
use deckard_ni_content::{DiscoveryReport, Installation};
use std::path::Path;
fn native_one_shot(path: &Path) {
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.bank = vec!["Expansion".into()];
    info.set_prop("\\@devicetypeflags", "4");
    testing::tagged_wav(path, &info);
}
fn report(root: &Path) -> DiscoveryReport {
    DiscoveryReport {
        installations: vec![Installation::registered("fixture", "Expansion", Some(root.into()), None)],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    }
}
fn scan(lib: &mut Library, r: DiscoveryReport, manual: Vec<Root>) {
    lib.begin_scan(ScanRequest { generation: 1, discovery: r, manual }).unwrap();
    for _ in 0..1000 {
        if lib.scan_step(2).unwrap().finished {
            return;
        }
    }
    panic!("scan did not finish");
}
#[test]
fn native_manual_merge_migration_and_root_move() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Libraries/Expansion Library");
    std::fs::create_dir_all(&root).unwrap();
    let p = root.join("Hit.wav");
    native_one_shot(&p);
    let db = t.path().join("index.db");
    let mut lib = Library::new(None, &db).unwrap();
    let manual = Root { path: t.path().join("Libraries"), factory: true, product: Some("Libraries".into()) };
    lib.scan(&[manual.clone()]).unwrap();
    lib.set_favorite(&p, true);
    scan(&mut lib, report(&root), vec![manual]);
    let q = Query::default();
    let r = lib.query(&q);
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.items[0].product.as_deref(), Some("Expansion"));
    assert!(r.items[0].favorite);
    let key = r.items[0].favorite_key();
    let new = t.path().join("Relocated");
    std::fs::rename(&root, &new).unwrap();
    scan(&mut lib, report(&new), vec![]);
    let r = lib.query(&q);
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.items[0].favorite_key(), key);
    assert!(r.items[0].favorite);
    lib.set_favorite_item(&r.items[0], false);
    drop(lib);
    let mut lib = Library::new(None, &db).unwrap();
    scan(&mut lib, report(&new), vec![]);
    assert!(!lib.query(&q).items[0].favorite);
}
#[test]
fn cancelled_scan_keeps_published_rows_and_unavailable_preserves_cache() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Old.nki"), b"opaque").unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let q = Query { kind: Kind::Instrument, ..Default::default() };
    assert_eq!(lib.query(&q).items.len(), 1);
    std::fs::write(root.join("New.nki"), b"opaque").unwrap();
    lib.begin_scan(ScanRequest { generation: 2, discovery: report(&root), manual: vec![] }).unwrap();
    lib.scan_step(1).unwrap();
    lib.cancel_scan().unwrap();
    assert_eq!(lib.query(&q).items.len(), 1);
    let moved = t.path().join("offline");
    std::fs::rename(&root, &moved).unwrap();
    scan(&mut lib, report(&root), vec![]);
    assert!(lib.query(&q).items.is_empty());
    std::fs::rename(moved, &root).unwrap();
    scan(&mut lib, report(&root), vec![]);
    assert_eq!(lib.query(&q).items.len(), 2);
}
#[test]
fn saved_user_override_and_forget_do_not_destroy_native() {
    let t = tempfile::tempdir().unwrap();
    native_one_shot(&t.path().join("Hit.wav"));
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(t.path()), vec![]);
    lib.add_saved(&t.path().join("Hit.wav"));
    assert!(lib.query(&Query::default()).items.is_empty());
    assert_eq!(lib.query(&Query { user: true, ..Default::default() }).items.len(), 1);
    lib.forget(t.path());
    assert_eq!(lib.query(&Query::default()).items.len(), 1);
}
#[test]
fn native_tags_feed_facets_and_changed_size_invalidates_cache() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Kit".into();
    info.set_tags(&[vec!["Kits".into(), "Percussion".into()]], &["Acoustic".into()]);
    let path = root.join("Kit.mxgrp");
    std::fs::write(&path, mxprj::container::new_file(*b"MAS2", b"archive", "test", &info, &mut || [0; 16])).unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let q = Query { kind: Kind::Group, ..Default::default() };
    let r = lib.query(&q);
    assert_eq!(r.types, vec![("Kits".into(), 1)]);
    assert_eq!(r.characters, vec![("Acoustic".into(), 1)]);
    let r = lib.query(&Query { types: vec!["Kits".into()], ..q.clone() });
    assert_eq!(r.types, vec![("Percussion".into(), 1)]);
    info.author = "Updated author".into();
    std::fs::write(&path, mxprj::container::new_file(*b"MAS2", b"archive", "test", &info, &mut || [0; 16])).unwrap();
    scan(&mut lib, report(&root), vec![]);
    assert_eq!(lib.query(&q).items[0].author, "Updated author");
}
#[test]
fn failed_provider_retains_entries_but_complete_absence_retires_them() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Hit.nki"), b"opaque").unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let q = Query { kind: Kind::Instrument, ..Default::default() };
    scan(&mut lib, DiscoveryReport::default(), vec![]);
    assert_eq!(lib.query(&q).items.len(), 1);
    scan(&mut lib, DiscoveryReport { complete_sources: vec!["fixture".into()], ..Default::default() }, vec![]);
    assert!(lib.query(&q).items.is_empty());
}
#[test]
fn reopening_with_an_offline_provider_hides_cached_presets_until_reconnected() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    let unplugged = t.path().join("Offline");
    let db = t.path().join("index.db");
    std::fs::create_dir(&root).unwrap();
    native_one_shot(&root.join("Kick.wav"));
    let mut lib = Library::new(None, &db).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let item = lib.query(&Query::default()).items.remove(0);
    lib.set_favorite_item(&item, true);
    lib.prepare_browser_catalogs().unwrap();
    drop(lib);

    std::fs::rename(&root, &unplugged).unwrap();
    let mut lib = Library::new(None, &db).unwrap();
    assert!(lib.usable_browser_catalog(Default::default()).is_none(), "startup must reject the cached online catalog");
    let partial = DiscoveryReport { sources: Some(vec!["fixture".into()]), ..Default::default() };
    scan(&mut lib, partial, vec![]);
    assert!(lib.query(&Query::default()).items.is_empty());

    std::fs::rename(unplugged, &root).unwrap();
    scan(&mut lib, report(&root), vec![]);
    assert!(lib.query(&Query::default()).items[0].favorite);
}
#[cfg(unix)]
#[test]
fn native_walk_handles_deep_folders_symlink_cycles_and_skips_previews() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    let deep = root.join("a/b/c/d/e/f/g/h/i/j/k");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("Deep.nki"), b"opaque").unwrap();
    std::os::unix::fs::symlink(&root, deep.join("cycle")).unwrap();
    std::fs::create_dir(root.join(".previews")).unwrap();
    std::fs::write(root.join(".previews/skip.wav"), b"RIFF\x04\0\0\0WAVE").unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    assert_eq!(lib.query(&Query { kind: Kind::Instrument, ..Default::default() }).items.len(), 1);
    assert!(lib.query(&Query::default()).items.is_empty());
}
#[test]
fn saved_override_survives_overlapping_manual_refresh() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Libraries/Expansion");
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("Hit.wav");
    native_one_shot(&path);
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    let manual = vec![Root { path: t.path().join("Libraries"), factory: true, product: Some("Libraries".into()) }];
    scan(&mut lib, report(&root), manual.clone());
    lib.add_saved(&path);
    scan(&mut lib, report(&root), manual);
    assert_eq!(lib.query(&Query { user: true, ..Default::default() }).items.len(), 1);
    assert!(lib.query(&Query::default()).items.is_empty());
}
#[test]
fn migrated_suppression_can_be_favorited_again() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("Hit.wav");
    native_one_shot(&path);
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    lib.set_favorite(&path, false);
    scan(&mut lib, report(t.path()), vec![]);
    let item = lib.query(&Query::default()).items.remove(0);
    assert!(!item.favorite);
    lib.set_favorite_item(&item, true);
    assert!(lib.query(&Query::default()).items[0].favorite);
}
#[test]
fn concurrent_scanners_do_not_publish_each_others_staging() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    for name in ["A.nki", "B.nki", "C.nki"] {
        std::fs::write(root.join(name), b"opaque").unwrap();
    }
    let db = t.path().join("db");
    let mut a = Library::new(None, &db).unwrap();
    let mut b = Library::new(None, &db).unwrap();
    a.begin_scan(ScanRequest { generation: 1, discovery: report(&root), manual: vec![] }).unwrap();
    a.scan_step(1).unwrap();
    b.begin_scan(ScanRequest { generation: 2, discovery: report(&root), manual: vec![] }).unwrap();
    while !a.scan_step(64).unwrap().finished {}
    assert_eq!(a.query(&Query { kind: Kind::Instrument, ..Default::default() }).items.len(), 3);
}
#[test]
fn confirmed_uninstall_releases_manual_root() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    native_one_shot(&root.join("Hit.wav"));
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    scan(
        &mut lib,
        DiscoveryReport { complete_sources: vec!["fixture".into()], ..Default::default() },
        vec![Root { path: root, factory: true, product: Some("Manual".into()) }],
    );
    assert_eq!(lib.query(&Query::default()).items[0].product.as_deref(), Some("Manual"));
}
#[cfg(unix)]
#[test]
fn manual_alias_cannot_override_registered_product() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    native_one_shot(&root.join("Hit.wav"));
    let alias = t.path().join("Alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![Root { path: alias, factory: true, product: Some("Wrong".into()) }]);
    let r = lib.query(&Query::default());
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.items[0].product.as_deref(), Some("Expansion"));
}
#[test]
fn unchanged_uppercase_manual_presets_are_not_reparsed() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static READS: AtomicUsize = AtomicUsize::new(0);
    fn read(p: &Path) -> std::io::Result<Option<Item>> {
        READS.fetch_add(1, Ordering::SeqCst);
        Ok(Some(Item { path: p.into(), name: "Preset".into(), kind: Kind::Instrument, user: true, ..Default::default() }))
    }
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("User");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Lead.NKSF"), b"opaque").unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    lib.set_reader(read);
    let roots = vec![Root { path: root, factory: false, product: None }];
    scan(&mut lib, DiscoveryReport::default(), roots.clone());
    assert_eq!(READS.load(Ordering::SeqCst), 1);
    scan(&mut lib, DiscoveryReport::default(), roots);
    assert_eq!(READS.load(Ordering::SeqCst), 1);
    assert_eq!(lib.query(&Query { kind: Kind::Instrument, user: true, ..Default::default() }).items.len(), 1);
}
#[test]
fn removed_provider_retires_items_without_erasing_favorites() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    native_one_shot(&root.join("Hit.wav"));
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let item = lib.query(&Query::default()).items.remove(0);
    lib.set_favorite_item(&item, true);
    scan(&mut lib, DiscoveryReport { sources: Some(vec![]), ..Default::default() }, vec![]);
    assert!(lib.query(&Query::default()).items.is_empty());
    scan(&mut lib, report(&root), vec![]);
    assert!(lib.query(&Query::default()).items[0].favorite);
}
#[test]
fn unreadable_scan_marks_cached_entries_unavailable() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    native_one_shot(&root.join("Hit.wav"));
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    let r = report(&root);
    scan(&mut lib, r.clone(), vec![]);
    let original = lib.resolve_browser(Default::default(), &Default::default(), &Query::default());
    assert_eq!(original.results.items.len(), 1);
    let before = lib.browser_visibility_generation();
    std::fs::rename(&root, t.path().join("moved")).unwrap();
    std::fs::write(&root, b"no longer a directory").unwrap();
    scan(&mut lib, r, vec![]);
    assert!(lib.query(&Query::default()).items.is_empty());
    assert!(lib.browser_visibility_generation() > before);
    assert!(lib.resolve_browser(Default::default(), &Default::default(), &Query::default()).results.items.is_empty());
}
#[test]
fn forgetting_a_manual_folder_cancels_its_pending_walk() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Manual");
    std::fs::create_dir(&root).unwrap();
    for name in ["A.wav", "B.wav", "C.wav"] {
        std::fs::write(root.join(name), b"RIFF\x04\0\0\0WAVE").unwrap();
    }
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    lib.begin_scan(ScanRequest {
        generation: 1,
        discovery: Default::default(),
        manual: vec![Root { path: root.clone(), factory: true, product: Some("Manual".into()) }],
    })
    .unwrap();
    lib.scan_step(1).unwrap();
    lib.forget(&root);
    while !lib.scan_step(64).unwrap().finished {}
    assert!(lib.query(&Query::default()).items.is_empty());
}
#[cfg(unix)]
#[test]
fn legacy_alias_favorite_migrates_and_does_not_leave_a_stale_row_after_move() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    native_one_shot(&root.join("Hit.wav"));
    let alias = t.path().join("Alias");
    std::os::unix::fs::symlink(&root, &alias).unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    lib.scan(&[Root { path: alias.clone(), factory: true, product: Some("Wrong".into()) }]).unwrap();
    lib.set_favorite(&alias.join("Hit.wav"), true);
    scan(&mut lib, report(&root), vec![]);
    let r = lib.query(&Query::default());
    assert_eq!(r.items.len(), 1);
    assert!(r.items[0].favorite);
    let moved = t.path().join("Moved");
    std::fs::rename(root, &moved).unwrap();
    scan(&mut lib, report(&moved), vec![]);
    assert_eq!(lib.query(&Query::default()).items.len(), 1);
    assert!(lib.query(&Query::default()).items[0].favorite);
}
#[cfg(unix)]
fn shared_manual_folder(dir: &Path) -> (Library, DiscoveryReport, Root) {
    let shared = dir.join("Shared");
    std::fs::create_dir(&shared).unwrap();
    let shared_hit = shared.join("Shared hit.wav");
    // One mono, signed 16-bit PCM frame at 44.1 kHz.
    std::fs::write(&shared_hit, b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\x44\xac\0\0\x88\x58\x01\0\x02\0\x10\0data\x02\0\0\0\0\x40")
        .unwrap();
    let manual = Root { path: shared.clone(), factory: true, product: Some("Shared".into()) };
    let mut discovery = DiscoveryReport { complete_sources: vec!["fixture".into()], ..Default::default() };
    for (product, name) in [("First", "First hit.wav"), ("Second", "Second hit.wav")] {
        let root = dir.join(product);
        std::fs::create_dir(&root).unwrap();
        native_one_shot(&root.join(name));
        std::os::unix::fs::symlink(&root, shared.join(product)).unwrap();
        discovery.installations.push(Installation::registered("fixture", product, Some(root), None));
    }

    let mut lib = Library::new(None, &dir.join("db")).unwrap();
    scan(&mut lib, DiscoveryReport::default(), vec![manual.clone()]);
    assert_eq!(lib.query(&Query::default()).items.len(), 3);
    for path in [shared.join("First/First hit.wav"), shared.join("Second/Second hit.wav"), shared_hit] {
        lib.set_favorite(&path, true);
    }
    (lib, discovery, manual)
}

#[cfg(unix)]
#[test]
fn a_shared_manual_folder_keeps_its_samples_and_migrates_both_libraries() {
    let t = tempfile::tempdir().unwrap();
    let (mut lib, discovery, manual) = shared_manual_folder(t.path());
    let shared_hit = manual.path.join("Shared hit.wav");
    scan(&mut lib, discovery, vec![manual]);

    let r = lib.query(&Query::default());
    assert_eq!(r.items.len(), 3);
    for (name, path, native) in [
        ("First hit", t.path().join("First/First hit.wav"), true),
        ("Second hit", t.path().join("Second/Second hit.wav"), true),
        ("Shared hit", shared_hit, false),
    ] {
        let item = r.items.iter().find(|i| i.name == name).unwrap();
        assert_eq!(item.path, path);
        assert_eq!(item.native_key.is_some(), native);
        assert!(item.favorite);
    }
}

#[cfg(unix)]
#[test]
fn shared_folder_with_a_native_hard_link_twin() {
    let t = tempfile::tempdir().unwrap();
    let (mut lib, discovery, manual) = shared_manual_folder(t.path());
    let second = t.path().join("Second/Second hit.wav");
    let twin = t.path().join("First/Twin.wav");
    std::fs::hard_link(&second, &twin).unwrap();
    scan(&mut lib, discovery, vec![manual]);
    let second = native_sample(&mut lib, &second);
    let twin = native_sample(&mut lib, &twin);
    assert_ne!(second.native_key, twin.native_key);
    assert!(second.favorite);
    assert!(!twin.favorite);
}

#[cfg(unix)]
#[test]
fn favorite_uses_the_link_target_at_each_native_publication() {
    let t = tempfile::tempdir().unwrap();
    let (mut lib, discovery, manual) = shared_manual_folder(t.path());
    let a = t.path().join("First/Moving A.wav");
    let b = t.path().join("Second/Moving B.wav");
    native_one_shot(&a);
    native_one_shot(&b);
    let alias = manual.path.join("Moving.wav");
    let routes = t.path().join("Routes");
    std::fs::create_dir(&routes).unwrap();
    let target = routes.join("Target");
    std::os::unix::fs::symlink("../First/Moving A.wav", &target).unwrap();
    std::os::unix::fs::symlink("../Routes/Target", &alias).unwrap();
    lib.set_favorite(&alias, true);

    let routes_dir = std::fs::File::open(&routes).unwrap();
    let modified = routes_dir.metadata().unwrap().modified().unwrap();
    let first = discovery.installations[0].id.clone();
    let second = discovery.installations[1].id.clone();
    lib.begin_scan(ScanRequest { generation: 2, discovery: discovery.clone(), manual: vec![manual.clone()] }).unwrap();
    await_two_file_publication(&mut lib, &first);
    assert!(native_sample(&mut lib, &a).favorite);

    // The Preferences folder is untouched, and the changed directory keeps its old mtime.
    let replacement = routes.join("Replacement");
    std::os::unix::fs::symlink("../Second/Moving B.wav", &replacement).unwrap();
    std::fs::rename(replacement, target).unwrap();
    routes_dir.set_modified(modified).unwrap();
    assert_eq!(routes_dir.metadata().unwrap().modified().unwrap(), modified);
    await_two_file_publication(&mut lib, &second);
    let at_publication = native_sample(&mut lib, &b).favorite;
    assert!((0..1000).any(|_| lib.scan_step(64).unwrap().finished));
    scan(&mut lib, discovery, vec![manual]);
    assert_eq!([at_publication, native_sample(&mut lib, &b).favorite], [true, true], "favorite at publication and after a full rescan");
}

#[cfg(unix)]
fn await_two_file_publication(lib: &mut Library, product: &str) {
    assert!((0..1000).any(|_| {
        let progress = lib.scan_step(1).unwrap();
        assert!(!progress.finished);
        progress.product_status.get(product).is_some_and(|status| status == "Indexed (2 files)")
    }));
}

#[cfg(unix)]
#[test]
fn an_alias_restored_between_libraries_keeps_its_native_favorite() {
    restored_alias_keeps_native_favorite(false);
}

#[cfg(unix)]
#[test]
fn a_retargeted_alias_restored_between_libraries_keeps_its_native_favorite() {
    restored_alias_keeps_native_favorite(true);
}

#[cfg(unix)]
fn restored_alias_keeps_native_favorite(redirected: bool) {
    let t = tempfile::tempdir().unwrap();
    let (mut lib, discovery, manual) = shared_manual_folder(t.path());
    let link = manual.path.join("Second");
    let hidden = t.path().join("Offline link");
    std::fs::rename(&link, &hidden).unwrap();
    if redirected {
        let mirror = t.path().join("Mirror");
        std::fs::create_dir(&mirror).unwrap();
        std::fs::copy(t.path().join("Second/Second hit.wav"), mirror.join("Second hit.wav")).unwrap();
        std::os::unix::fs::symlink(mirror, &link).unwrap();
    }
    let first = &discovery.installations[0].id;
    lib.begin_scan(ScanRequest { generation: 2, discovery: discovery.clone(), manual: vec![manual.clone()] }).unwrap();
    assert!((0..1000).any(|_| {
        let progress = lib.scan_step(1).unwrap();
        progress.product_status.get(first).is_some_and(|status| status == "Indexed (1 files)")
    }));
    std::fs::rename(hidden, link).unwrap();
    assert!((0..1000).any(|_| lib.scan_step(2).unwrap().finished));

    let path = t.path().join("Second/Second hit.wav");
    let after_restore = native_sample(&mut lib, &path).favorite;
    scan(&mut lib, discovery.clone(), vec![manual.clone()]);
    let item = native_sample(&mut lib, &path);
    assert_eq!([after_restore, item.favorite], [true, true], "favorite after restore and after a full rescan");
    lib.set_favorite_item(&item, false);
    scan(&mut lib, discovery, vec![manual]);
    assert!(!native_sample(&mut lib, &path).favorite);
}

#[cfg(unix)]
#[test]
fn a_symlink_to_a_separate_hard_link_does_not_transfer_a_favorite() {
    let t = tempfile::tempdir().unwrap();
    let (mut lib, discovery, manual) = shared_manual_folder(t.path());
    let path = t.path().join("Second/Second hit.wav");
    let mirror = t.path().join("Mirror");
    std::fs::create_dir(&mirror).unwrap();
    std::fs::hard_link(&path, mirror.join("Second hit.wav")).unwrap();
    let link = manual.path.join("Second");
    std::fs::rename(&link, t.path().join("Offline link")).unwrap();
    std::os::unix::fs::symlink(mirror, link).unwrap();
    scan(&mut lib, discovery, vec![manual]);
    assert!(!native_sample(&mut lib, &path).favorite);
}

#[cfg(unix)]
fn native_sample(lib: &mut Library, path: &Path) -> Item {
    lib.query(&Query::default()).items.into_iter().find(|item| item.path == path && item.native_key.is_some()).unwrap()
}

#[test]
fn optional_maschine_uuid_survives_native_enrichment() {
    let t = tempfile::tempdir().unwrap();
    let ni = testing::fixture(t.path());
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("Sound.mxsnd");
    testing::tagged_file(&path, "Native sound", &[], &[]);
    let db = rusqlite::Connection::open(&ni).unwrap();
    db.execute_batch("ALTER TABLE k_sound_info ADD COLUMN uuid TEXT;ALTER TABLE k_content_path ADD COLUMN upid TEXT;").unwrap();
    db.execute("UPDATE k_sound_info SET file_name=?1,uuid='reference-uuid' WHERE id=30", [path.to_string_lossy()]).unwrap();
    db.execute("UPDATE k_content_path SET path=?1,upid='product-upid' WHERE id=1", [root.to_string_lossy()]).unwrap();
    drop(db);
    let mut lib = Library::new(Some(ni), &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let r = lib.query(&Query { kind: Kind::Sound, ..Default::default() });
    assert_eq!(r.items.len(), 1);
    assert_eq!(r.items[0].uuid.as_deref(), Some("reference-uuid"));
    assert_eq!(r.items[0].preview_subpath.as_deref(), Some(Path::new("product-upid")));
    assert!(r.items[0].native_key.is_some());
    std::fs::rename(&root, t.path().join("Offline")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    assert!(
        lib.query(&Query { kind: Kind::Sound, ..Default::default() }).items.is_empty(),
        "optional NI rows must not revive unavailable native content"
    );
}

#[test]
fn optional_product_tags_fill_only_empty_fields_and_refresh_cached_presets() {
    use deckard_ni_content::{PresetDatabase, PresetPathStyle};
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Massive");
    std::fs::create_dir(&root).unwrap();
    let a = root.join("Tagged.nmsv");
    let b = root.join("No match.nmsv");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.set_prop("\\@devicetypeflags", "1");
    info.name = "Tagged".into();
    info.set_tags(&[vec!["Embedded".into()]], &[]);
    std::fs::write(&a, mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16])).unwrap();
    std::fs::write(&b, mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16])).unwrap();
    let db_path = t.path().join("preset-cache");
    let db = rusqlite::Connection::open(&db_path).unwrap();
    db.execute_batch(
        "CREATE TABLE NIPresetMgrTable (DocPath TEXT, KP_Type TEXT, KP_SubType TEXT, KP_Mode TEXT);
        CREATE TABLE KP_Type (EnumName TEXT);
        CREATE TABLE KP_SubType (EnumName TEXT);
        CREATE TABLE KP_Mode (EnumName TEXT);
        INSERT INTO KP_Type VALUES ('Bass');
        INSERT INTO KP_Mode VALUES ('Dry'), ('Synthetic'), ('Processed');",
    )
    .unwrap();
    db.execute("INSERT INTO NIPresetMgrTable VALUES (?1,'{0Bass}','','{0Dry}')", [a.to_str().unwrap()]).unwrap();
    db.execute("INSERT INTO NIPresetMgrTable VALUES (?1,'{0Bass}','','{0Synthetic}')", [t.path().join("No match.nmsv").to_str().unwrap()])
        .unwrap();
    let mut report = report(&root);
    let preset_database = PresetDatabase { file: db_path, paths: PresetPathStyle::Native, extension: "nmsv" };
    let mut lib = Library::new(None, &t.path().join("index")).unwrap();
    let query = Query { kind: Kind::Instrument, ..Default::default() };
    scan(&mut lib, report.clone(), vec![]);
    assert!(lib.query(&query).characters.is_empty());

    report.installations[0].preset_databases.push(preset_database);
    scan(&mut lib, report.clone(), vec![]);
    let items = lib.query(&query).items;
    let tagged = items.iter().find(|i| i.path == a).unwrap();
    assert_eq!(tagged.types, [vec!["Embedded"]]);
    assert_eq!(tagged.characters, ["Dry"]);
    let key = tagged.favorite_key();
    assert!(items.iter().find(|i| i.path == b).unwrap().characters.is_empty());
    db.execute("UPDATE NIPresetMgrTable SET KP_Mode='{0Processed}' WHERE DocPath=?1", [a.to_str().unwrap()]).unwrap();
    scan(&mut lib, report.clone(), vec![]);
    let results = lib.query(&query);
    assert_eq!(results.characters, [("Processed".into(), 1)]);
    assert_eq!(results.items.iter().find(|i| i.path == a).unwrap().favorite_key(), key);
    // An alias cannot re-enable an ambiguous raw path discarded by the database parser.
    db.execute("INSERT INTO NIPresetMgrTable VALUES (?1,'{0Bass}','','{0Synthetic}')", [a.to_str().unwrap()]).unwrap();
    let alias = format!("{}/./Tagged.nmsv", root.display());
    db.execute("INSERT INTO NIPresetMgrTable VALUES (?1,'{0Bass}','','{0Dry}')", [alias]).unwrap();
    scan(&mut lib, report.clone(), vec![]);
    assert!(lib.query(&query).characters.is_empty());
    report.installations[0].preset_databases.clear();
    scan(&mut lib, report, vec![]);
    assert!(lib.query(&query).characters.is_empty());
}

#[test]
fn native_factory_audio_requires_browser_metadata_and_uses_its_product() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Plugin");
    let manual_root = t.path().join("Manual");
    std::fs::create_dir(&root).unwrap();
    std::fs::create_dir(&manual_root).unwrap();
    let bongo = root.join("Bongo.wav");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.bank = vec!["Maschine".into(), "Maschine 2.0 Library".into()];
    info.set_tags(&[vec!["Drums".into(), "Bongo".into()]], &[]);
    testing::tagged_wav(&bongo, &info);
    let mut loop_info = mxprj::sound_info::SoundInfo::default();
    loop_info.set_prop("\\@devicetypeflags", "8");
    loop_info.bank = vec!["Expansion".into()];
    testing::tagged_wav(&root.join("Tagged loop.wav"), &loop_info);
    let mut unbanked = mxprj::sound_info::SoundInfo::default();
    testing::tagged_wav(&root.join("Internal tuning tone.wav"), &unbanked);
    unbanked.set_tags(&[vec![" ".into()]], &[" ".into()]);
    testing::tagged_wav(&root.join("Blank tags.wav"), &unbanked);
    for p in [root.join("Cabinet IR.wav"), root.join("Demo 120bpm.wav"), manual_root.join("My untagged hit.wav")] {
        std::fs::write(p, b"RIFF\x04\0\0\0WAVE").unwrap();
    }
    std::fs::write(root.join("Effect.nksfx"), b"RIFF\x04\0\0\0NIKS").unwrap();
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![Root { path: manual_root, factory: true, product: Some("Manual".into()) }]);

    let r = lib.query(&Query::default());
    assert_eq!(r.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["Bongo", "My untagged hit"]);
    assert_eq!(r.products, ["Manual", "Maschine"]);
    let q = Query { product: Some("Maschine".into()), ..Default::default() };
    let r = lib.query(&q);
    assert_eq!(r.items[0].path, bongo);
    assert_eq!(r.items[0].bank, ["Maschine", "Maschine 2.0 Library"]);
    assert_eq!(r.types, [("Drums".into(), 1)]);
    assert_eq!(r.products, ["Manual", "Maschine"]);
    assert!(lib.query(&Query { product: Some("Expansion".into()), ..Default::default() }).items.is_empty());
    let r = lib.query(&Query { kind: Kind::Loop, ..Default::default() });
    assert_eq!(r.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["Tagged loop"]);
    assert_eq!(r.products, ["Expansion"]);
    assert_eq!(r.items[0].bank, ["Expansion"]);
    assert_eq!(lib.query(&Query { kind: Kind::Effect, ..Default::default() }).items.len(), 1);
}

#[test]
fn factory_nks_modes_fill_missing_characters_without_admitting_extra_audio() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Library");
    std::fs::create_dir(&root).unwrap();
    let write = |name: &str, form: &[u8; 4], description: &[u8]| {
        let mut chunk = 1u32.to_le_bytes().to_vec();
        chunk.extend(description);
        let mut body = form.to_vec();
        body.extend(b"NISI");
        body.extend((chunk.len() as u32).to_le_bytes());
        body.extend(&chunk);
        if chunk.len() % 2 == 1 {
            body.push(0);
        }
        let mut file = b"RIFF".to_vec();
        file.extend((body.len() as u32).to_le_bytes());
        file.extend(body);
        std::fs::write(root.join(name), file).unwrap();
    };
    write("Lead.nksf", b"NIKS", b"\x82\xaacharacters\x91\xa6Bright\xa5modes\x92\xa6Bright\xa9Synthetic");
    write("Hit.wav", b"WAVE", b"\x83\xa9bankchain\x91\xa9Expansion\xaadeviceType\xa7ONESHOT\xa5modes\x91\xa8Acoustic");
    write("Resource.wav", b"WAVE", b"\x81\xa5modes\x91\xa8Acoustic");
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let presets = lib.query(&Query { kind: Kind::Instrument, ..Default::default() });
    assert_eq!(presets.items[0].characters, ["Bright"]);
    let samples = lib.query(&Query::default());
    assert_eq!(samples.items.len(), 1);
    assert_eq!(samples.items[0].characters, ["Acoustic"]);
}

#[test]
fn native_category_uses_sample_taxonomy_before_filename_tempo_and_preset_device_flags() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    for (name, flags, levels) in [
        ("Beat", "0", ["Loops", "Drums"]),
        ("Hit[120]", "0", ["Drums", "Kick"]),
        ("Hat phrase", "8", ["Drums", "Hi-Hat Closed"]),
        ("Closed hat", "8", ["Drums", "Hihat Closed"]),
        ("Tagged audio", "2", ["Drums", "Kick"]),
        ("Shuffle", "8", ["Drums", "Percussion"]),
    ] {
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.bank = vec!["Expansion".into()];
        info.set_prop("\\@devicetypeflags", flags);
        info.set_tags(&[levels.map(str::to_owned).to_vec()], &[]);
        testing::tagged_wav(&root.join(format!("{name}.wav")), &info);
    }
    let mut preset = mxprj::sound_info::SoundInfo::default();
    preset.set_prop("\\@devicetypeflags", "2");
    let bytes = mxprj::container::new_file(*b"SLOT", b"fixture", "test", &preset, &mut || [0; 16]);
    std::fs::write(root.join("Delay.nfm8"), bytes).unwrap();

    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let mut names = |kind| lib.query(&Query { kind, ..Default::default() }).items.into_iter().map(|i| i.name).collect::<Vec<_>>();
    assert_eq!(names(Kind::Effect), ["Delay"]);
    assert_eq!(names(Kind::Loop), ["Beat", "Hat phrase"]);
    assert_eq!(names(Kind::OneShot), ["Closed hat", "Hit[120]", "Shuffle", "Tagged audio"]);
}

#[test]
fn factory_audio_preserves_empty_product_and_bank_slots() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    for (name, slots) in [("A", ["", "Drums", "Kit A"]), ("B", ["Machine", "", "Kit B"])] {
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.set_prop("\\@devicetypeflags", "8");
        info.bank = slots.map(str::to_owned).to_vec();
        testing::tagged_wav(&root.join(format!("{name}.wav")), &info);
    }
    let db_path = t.path().join("db");
    let mut lib = Library::new(None, &db_path).unwrap();
    scan(&mut lib, report(&root), vec![]);
    // Simulate the cached result of a scan that promoted "Drums" into the empty Product slot.
    let db = rusqlite::Connection::open(db_path).unwrap();
    let updated = db
        .execute(
            "UPDATE native_items SET fingerprint=replace(fingerprint, ':browser-sample-v2', ':browser-sample-v1'),
         item=json_set(item, '$.product', 'Drums', '$.bank', json_array('Drums', 'Kit A')) WHERE path=?1",
            [root.join("A.wav").to_str().unwrap()],
        )
        .unwrap();
    assert_eq!(updated, 1);
    scan(&mut lib, report(&root), vec![]);
    let rows = lib.query(&Query { kind: Kind::Loop, ..Default::default() }).items;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].product.as_deref(), Some("Expansion"));
    assert_eq!(rows[0].browser_bank().collect::<Vec<_>>(), ["Drums", "Kit A"]);
    assert_eq!(rows[1].bank, ["Machine", "", "Kit B"]);
    assert!(rows[1].browser_bank().next().is_none());
}

#[test]
fn expansion_presets_use_plugin_products_without_changing_installation_ownership() {
    let t = tempfile::tempdir().unwrap();
    let expansion = t.path().join("Expansion");
    let effect = t.path().join("Guitar Rig 7");
    std::fs::create_dir(&expansion).unwrap();
    std::fs::create_dir(&effect).unwrap();
    for (file, library, bank) in [
        ("Bass.nmsv", "Massive", "Expansion"),
        ("Kit.nbkt", "Battery", "Expansion"),
        ("Lead.nrkt", "Monark", "Expansion"),
        ("Keys.nrkt", "Prism", "Expansion"),
        ("No tags.nmsv", "", ""),
        ("Unknown.nrkt", "Unrecognized legacy label", ""),
    ] {
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.set_prop("\\@devicetypeflags", "1");
        info.name = file.split_once('.').unwrap().0.into();
        info.bank = [library, bank].into_iter().filter(|s| !s.is_empty()).map(str::to_owned).collect();
        let mut data = mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16]);
        if file == "Lead.nrkt" || file == "Keys.nrkt" {
            let locator: Vec<_> = format!("file://{library}.ens").encode_utf16().collect();
            data.extend_from_slice(&(locator.len() as u32).to_le_bytes());
            data.extend(locator.into_iter().flat_map(u16::to_le_bytes));
        }
        std::fs::write(expansion.join(file), data).unwrap();
    }
    // NKS plug-in identity can be present without a NISI description.
    let nks = |path: &Path, plid: &[u8]| {
        let mut data = b"RIFF\0\0\0\0NIKSPLID".to_vec();
        data.extend_from_slice(&(plid.len() as u32 + 4).to_le_bytes());
        data.extend_from_slice(&1u32.to_le_bytes());
        data.extend_from_slice(plid);
        let size = (data.len() - 8) as u32;
        data[4..8].copy_from_slice(&size.to_le_bytes());
        std::fs::write(path, data).unwrap();
    };
    nks(&expansion.join("Preset.nksf"), b"\x81\xaapluginName\xa5FM8+X");

    // Keep the Native Access name used by artwork when PLID files give an unprefixed name.
    let ozone = t.path().join("Ozone");
    std::fs::create_dir(&ozone).unwrap();
    nks(&ozone.join("EQ.nksfx"), b"\x82\xaapluginName\xb2Ozone 12 Equalizer\xacpluginVendor\xa7iZotope");
    std::fs::write(effect.join("Legacy rack.ngrr"), b"opaque").unwrap();
    let mut discovery = report(&expansion);
    discovery.installations.push(Installation::registered("fixture", "Guitar Rig 7", Some(effect), None));
    discovery.installations.push(Installation::registered("fixture", "iZotope-Ozone 12 Equalizer", Some(ozone), None));
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, discovery.clone(), vec![]);

    let q = Query { kind: Kind::Instrument, ..Default::default() };
    let r = lib.query(&q);
    assert_eq!(r.products, ["Battery", "Expansion", "FM8+X", "Massive", "Monark", "Prism"]);
    let bass = r.items.iter().find(|i| i.name == "Bass").unwrap();
    assert_eq!(bass.bank, ["Massive", "Expansion"]);
    assert!(bass.favorite_key().contains("ni:expansion"));
    lib.set_favorite_item(bass, true);
    scan(&mut lib, discovery, vec![]);
    let massive = lib.query(&Query { product: Some("Massive".into()), ..q });
    assert_eq!(massive.items.len(), 2);
    assert!(massive.items[0].favorite);
    assert!(massive.items[1].bank.is_empty());
    assert_eq!(lib.query(&Query { kind: Kind::Effect, ..Default::default() }).products, ["Guitar Rig 7", "iZotope-Ozone 12 Equalizer"]);
}

#[test]
fn bank_facets_follow_product_and_parent_without_hiding_siblings() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    for (name, bank) in [
        ("Lead.nmsv", vec!["Massive", "Expansion", "Leads"]),
        ("Bass.nmsv", vec!["Massive", "Expansion", "Basses"]),
        ("Keys.nmsv", vec!["Massive", "Factory"]),
        ("Plain.nmsv", vec!["Massive"]),
        ("Kit.nbkt", vec!["Battery", "Other Bank"]),
    ] {
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.set_prop("\\@devicetypeflags", "1");
        info.name = name.split_once('.').unwrap().0.into();
        info.bank = bank.into_iter().map(str::to_owned).collect();
        std::fs::write(root.join(name), mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16])).unwrap();
    }
    let mut lib = Library::new(None, &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let mut q = Query { kind: Kind::Instrument, ..Default::default() };
    assert!(lib.query(&q).bank_choices[0].is_empty());
    q.product = Some("Massive".into());
    let all = lib.query(&q);
    assert_eq!(all.items.len(), 4, "unbanked presets appear under All Banks");
    assert_eq!(all.bank_choices[0], ["Expansion", "Factory"]);
    assert!(all.bank_choices[1].is_empty());
    q.browser_bank = vec!["Expansion".into(), "Leads".into()];
    q.text = "Lead".into();
    let r = lib.query(&q);
    assert_eq!(r.bank_choices[0], ["Expansion", "Factory"]);
    assert_eq!(r.bank_choices[1], ["Basses", "Leads"]);
    assert_eq!(r.items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["Lead"]);
    q.browser_bank.clear();
    q.text.clear();
    q.bank = vec!["Massive".into(), "Expansion".into(), "Basses".into()];
    assert_eq!(lib.query(&q).items[0].name, "Bass", "legacy saved searches still use the raw chain");
}

#[test]
fn selected_product_does_not_revive_old_groups_from_optional_maschine_index() {
    let t = tempfile::tempdir().unwrap();
    let ni = testing::fixture(t.path());
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("Preset.nmsv");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.set_prop("\\@devicetypeflags", "1");
    info.name = "Preset".into();
    info.bank = vec!["Massive".into(), "Expansion".into()];
    std::fs::write(&path, mxprj::container::new_file(*b"INST", b"opaque", "test", &info, &mut || [0; 16])).unwrap();
    let db = rusqlite::Connection::open(&ni).unwrap();
    db.execute("UPDATE k_content_path SET path=?1 WHERE id=1", [root.to_string_lossy()]).unwrap();
    db.execute("INSERT INTO k_sound_info VALUES (40, 'Old preset', '', 0, 1, ?1, 0)", [path.to_string_lossy()]).unwrap();
    db.execute_batch("INSERT INTO p_sound_info_Instrument_2 VALUES (40, 'Old preset', 'Expansion', NULL, NULL, 1, NULL)").unwrap();
    drop(db);

    let mut lib = Library::new(Some(ni), &t.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    for (product, count) in [("Massive", 1), ("Expansion", 0)] {
        let r = lib.query(&Query { kind: Kind::Instrument, product: Some(product.into()), ..Default::default() });
        assert_eq!(r.products, ["Massive"]);
        assert_eq!(r.items.len(), count);
    }
}

#[test]
fn optional_rows_keep_exact_snapshots_and_skip_native_container_placeholders() {
    let dir = tempfile::tempdir().unwrap();
    let ni = testing::fixture(dir.path());
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("Legacy.ens");
    std::fs::write(&path, b"unsupported factory version").unwrap();
    let db = rusqlite::Connection::open(&ni).unwrap();
    db.execute_batch("ALTER TABLE k_sound_info ADD COLUMN uuid TEXT; ALTER TABLE k_content_path ADD COLUMN upid TEXT").unwrap();
    db.execute("UPDATE k_content_path SET path=?1 WHERE id=1", [root.to_string_lossy()]).unwrap();
    for (id, name, uuid) in [(40, "Container", None), (41, "Exact", Some("6d63bc67-8fd2-9fb4-786f-75f05c168407"))] {
        db.execute(
            "INSERT INTO k_sound_info VALUES (?1, ?2, '', 0, 1, ?3, 0, ?4)",
            rusqlite::params![id, name, path.to_string_lossy(), uuid],
        )
        .unwrap();
        db.execute("INSERT INTO p_sound_info_Instrument_2 VALUES (?1, ?2, 'Expansion', NULL, NULL, 1, NULL)", rusqlite::params![id, name])
            .unwrap();
    }
    drop(db);
    let mut lib = Library::new(Some(ni), &dir.path().join("db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let rows = lib.query(&Query { kind: Kind::Instrument, product: Some("Expansion".into()), ..Default::default() }).items;
    assert_eq!(rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), ["Exact"]);
}

#[test]
fn factory_sounds_use_the_embedded_product_and_the_filename() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Factory");
    std::fs::create_dir(&root).unwrap();
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Internal name".into();
    info.bank = ["Maschine", "Maschine 2.0 Library", "Sampler"].map(str::to_owned).into();
    let bytes = mxprj::container::new_file(*b"MAS2", b"sound state", "test", &info, &mut || [0; 16]);
    std::fs::write(root.join("Browser name.mxsnd"), bytes).unwrap();

    let mut library = Library::new(None, &dir.path().join("library.db")).unwrap();
    scan(&mut library, report(&root), vec![]);
    let sounds = library.query(&Query { kind: Kind::Sound, ..Default::default() });
    assert_eq!(sounds.products, ["Maschine"]);
    assert_eq!(sounds.items[0].name, "Browser name");
    assert_eq!(sounds.items[0].browser_bank().collect::<Vec<_>>(), ["Maschine 2.0 Library", "Sampler"]);
}

#[test]
fn refreshed_maschine_effect_uses_embedded_product_bank_and_subbank() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Factory");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("Classic.MXFX");
    let mut fx = mxprj::sound_info::SoundInfo::default();
    fx.bank = ["Maschine", "Maschine 2.0 Library", "Limiter"].map(str::to_owned).into();
    fx.set_prop("\\@devicetypeflags", "2");
    let bytes = mxprj::container::new_file(*b"MAS2", b"effect state", "test", &fx, &mut || [0; 16]);
    std::fs::write(&path, bytes).unwrap();

    let db_path = dir.path().join("index.db");
    let mut lib = Library::new(None, &db_path).unwrap();
    scan(&mut lib, report(&root), vec![]);
    // Reproduce an existing index whose last scan used the registered installation name.
    let db = rusqlite::Connection::open(db_path).unwrap();
    let updated = db
        .execute(
            "UPDATE native_items SET fingerprint=replace(fingerprint, ':browser-metadata-v1', ''),
         item=json_set(item, '$.product', 'Expansion') WHERE path=?1",
            [path.to_str().unwrap()],
        )
        .unwrap();
    assert_eq!(updated, 1);
    scan(&mut lib, report(&root), vec![]);
    let effects = lib.query(&Query { kind: Kind::Effect, ..Default::default() });
    assert_eq!(effects.products, ["Maschine"]);
    assert_eq!(effects.items.len(), 1);
    assert_eq!(effects.items[0].browser_bank().collect::<Vec<_>>(), ["Maschine 2.0 Library", "Limiter"]);
}

#[test]
fn factory_effect_presets_and_blocks_racks_use_their_own_browser_banks() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Installed content");
    std::fs::create_dir(&root).unwrap();

    let mut fx = mxprj::sound_info::SoundInfo::default();
    fx.name = "quiet echo".into();
    fx.bank = vec!["Delay Unit".into(), "Wide".into()];
    fx.set_prop("\\@devicetypeflags", "2");
    fx.set_tags(&[vec!["Delay".into(), "Modulated".into()]], &[]);
    let bytes = mxprj::container::new_file(*b"SLOT", b"opaque effect state", "test", &fx, &mut || [0; 16]);
    std::fs::write(root.join("Quiet Echo.NIFX"), bytes).unwrap();

    for (stem, device) in [("Lead", &b"\xa4INST"[..]), ("Echo", &b"\xa2FX"[..])] {
        let mut description = b"\x83\xa9bankchain\x92\xa5Racks\xa4Demo\xa5modes\x91\xa3Dry\xaadeviceType".to_vec();
        description.extend(device);
        let mut body = b"NIKS".to_vec();
        for (id, value) in [(b"NISI", description.as_slice()), (b"PLID", &b"\x81\xaapluginName\xa4Host"[..])] {
            body.extend(id);
            body.extend((value.len() as u32 + 4).to_le_bytes());
            body.extend(1u32.to_le_bytes());
            body.extend(value);
            if value.len() % 2 == 1 {
                body.push(0);
            }
        }
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        std::fs::write(root.join(format!("{stem}.NKSR")), bytes).unwrap();
    }

    let mut lib = Library::new(None, &dir.path().join("library.db")).unwrap();
    scan(&mut lib, report(&root), vec![]);
    let query = |kind, product: &str| Query { kind, product: Some(product.to_string()), ..Default::default() };
    let effects = lib.query(&query(Kind::Effect, "Delay Unit"));
    assert_eq!(effects.items.len(), 1);
    assert_eq!(effects.items[0].name, "Quiet Echo");
    assert_eq!(effects.items[0].bank, ["Delay Unit", "Wide"]);
    assert_eq!(effects.items[0].types, [vec!["Delay", "Modulated"]]);
    for (kind, name) in [(Kind::Instrument, "Lead"), (Kind::Effect, "Echo")] {
        let racks = lib.query(&query(kind, "Racks"));
        assert_eq!(racks.items.len(), 1);
        assert_eq!(racks.items[0].name, name);
        assert_eq!(racks.items[0].bank, ["Racks", "Demo"]);
        assert_eq!(racks.items[0].characters, ["Dry"]);
    }
}
