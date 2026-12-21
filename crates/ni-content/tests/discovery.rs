use deckard_ni_content::{windows::Registration, *};
use std::path::PathBuf;
#[test]
fn native_registry_views_merge_and_missing_is_not_uninstalled() {
    let t = tempfile::tempdir().unwrap();
    let rows = vec![
        Registration { name: "Rhythm Source".into(), content_dir: Some(t.path().into()), version: None },
        Registration { name: "Rhythm Source".into(), content_dir: Some(t.path().into()), version: None },
        Registration { name: "Executable".into(), content_dir: None, version: None },
    ];
    let report = windows::from_registrations("windows", rows);
    assert_eq!(select_installations(&report).len(), 1);
    assert_eq!(report.installations[0].name, "Rhythm Source");
    let report = windows::from_registrations(
        "windows",
        vec![Registration { name: "Absent".into(), content_dir: Some(t.path().join("absent")), version: None }],
    );
    assert_eq!(report.installations[0].availability, Availability::Missing);
    assert_eq!(report.complete_sources, vec!["windows"]);
}
#[cfg(target_os = "macos")]
#[test]
fn binary_and_xml_plists_agree_and_external_hfs_is_not_startup() {
    use deckard_ni_content::macos::read_plist;
    let mut d = plist::Dictionary::new();
    d.insert("ContentDir".into(), plist::Value::String("External:Libraries:Piano:".into()));
    let v = plist::Value::Dictionary(d);
    let mut xml = Vec::new();
    let mut binary = Vec::new();
    v.to_writer_xml(&mut xml).unwrap();
    v.to_writer_binary(&mut binary).unwrap();
    let a = read_plist("Piano", &xml).unwrap().unwrap();
    let b = read_plist("Piano", &binary).unwrap().unwrap();
    assert_eq!(a, b);
    assert_eq!(a.root, Some(PathBuf::from("/Volumes/External/Libraries/Piano")));
    assert!(read_plist("bad", b"broken").is_err());
    assert!(read_plist("catalog", b"<?xml version=\"1.0\"?><plist version=\"1.0\"><dict/></plist>").unwrap().is_none());
}
#[cfg(target_os = "linux")]
#[test]
fn wine_custom_mapping_precedence_and_case_resolution() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("prefix");
    std::fs::create_dir_all(p.join("dosdevices")).unwrap();
    let content = t.path().join("mapped");
    std::fs::create_dir_all(content.join("Rhéthm Library")).unwrap();
    symlink(&content, p.join("dosdevices/z:")).unwrap();
    std::fs::write(
        p.join("system.reg"),
        r#"WINE REGISTRY Version 2
[Software\\Native Instruments\\Rhythm Source] 1
"ContentDir"="Z:\\Rhéthm Library"
"ContentVersion"="1.0"
[Software\\Native Instruments\\Only Plugin] 1
"InstallDir"="C:\\Plugins"
"#,
    )
    .unwrap();
    let request = DiscoveryRequest {
        explicit_wine_prefixes: vec![p.clone()],
        env_wine_prefix: Some(p.clone()),
        home: t.path().join("home"),
        ..Default::default()
    };
    let r = wine::discover(&request);
    assert_eq!(r.installations.len(), 1, "{r:?}");
    assert_eq!(r.installations[0].root, Some(content.canonicalize().unwrap().join("Rhéthm Library")));
    assert_eq!(wine_to_host(&p, "z:\\rhéthm library").unwrap(), content.canonicalize().unwrap().join("Rhéthm Library"));
    assert!(wine_to_host(&p, "Q:\\unknown").is_err());
    assert!(wine_to_host(&p, "relative").is_err());
    std::fs::create_dir(content.join("RHÉTHM LIBRARY")).unwrap();
    assert!(wine_to_host(&p, "z:\\rhéthm library").is_err());
    assert_eq!(wine_to_host(&p, "z:\\Rhéthm Library").unwrap(), content.canonicalize().unwrap().join("Rhéthm Library"));
}
#[cfg(target_os = "linux")]
#[test]
fn missing_prefix_is_failed_not_complete() {
    let t = tempfile::tempdir().unwrap();
    let r =
        discover(&DiscoveryRequest { explicit_wine_prefixes: vec![t.path().join("absent")], home: t.path().into(), ..Default::default() });
    assert!(r.complete_sources.is_empty());
    assert!(!r.issues.is_empty());
}
#[cfg(target_os = "linux")]
#[test]
fn wine_prefix_precedence_yabridge_and_symlink_dedup() {
    let t = tempfile::tempdir().unwrap();
    let a = t.path().join("a");
    let b = t.path().join("b");
    for p in [&a, &b] {
        std::fs::create_dir_all(p.join("dosdevices")).unwrap();
        std::fs::write(p.join("system.reg"), "WINE REGISTRY Version 2").unwrap();
    }
    let alias = t.path().join("alias");
    std::os::unix::fs::symlink(&a, &alias).unwrap();
    let r = DiscoveryRequest {
        explicit_wine_prefixes: vec![alias],
        env_wine_prefix: Some(a.clone()),
        yabridge_plugin_dirs: vec![b.join("drive_c/Program Files/VST3")],
        home: t.path().into(),
        content_folders: Vec::new(),
    };
    assert_eq!(wine::prefixes(&r), vec![a.canonicalize().unwrap(), b.canonicalize().unwrap()]);
}
#[test]
fn same_product_copies_select_first_available() {
    let t = tempfile::tempdir().unwrap();
    let a = Installation::registered("a", "Piano", Some(t.path().join("gone")), None);
    let b = Installation::registered("b", "Piano", Some(t.path().into()), None);
    let r = DiscoveryReport { installations: vec![a, b.clone()], ..Default::default() };
    assert_eq!(select_installations(&r), vec![b]);
}

#[test]
fn platform_host_artwork_paths_are_separate_fallbacks() {
    let roots = windows::host_image_roots(&[PathBuf::from("C:/Program Files/Common Files"), PathBuf::from("D:/Common")]);
    assert_eq!(
        roots,
        vec![
            PathBuf::from("C:/Program Files/Common Files/Native Instruments/Komplete Kontrol/PAResources/image"),
            PathBuf::from("D:/Common/Native Instruments/Komplete Kontrol/PAResources/image"),
        ]
    );
    assert_eq!(
        macos::host_image_roots(),
        vec![PathBuf::from("/Library/Application Support/Native Instruments/Komplete Kontrol/PAResources/image")]
    );
}

#[cfg(target_os = "linux")]
#[test]
fn wine_host_artwork_fallback_stays_inside_selected_prefix() {
    let t = tempfile::tempdir().unwrap();
    let prefix = t.path().join("wine");
    std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
    let drive = t.path().join("mapped_c");
    std::fs::create_dir_all(drive.join("program files/Common Files/Native Instruments/Komplete Kontrol/PAResources/image/Massive"))
        .unwrap();
    std::os::unix::fs::symlink(&drive, prefix.join("dosdevices/c:")).unwrap();
    std::fs::write(
        prefix.join("system.reg"),
        r#"WINE REGISTRY Version 2
[Software\\Native Instruments\\Massive] 1
"ContentDir"="C:\\Libraries\\Massive"
[Software\\Native Instruments\\Komplete Kontrol] 1
"InstallDir"="C:\\Program Files\\Native Instruments\\Komplete Kontrol"
"#,
    )
    .unwrap();
    let report = wine::read_prefix(&prefix);
    assert_eq!(report.installations.len(), 1, "host resource fallback must not add a content library");
    let i = &report.installations[0];
    let expected = drive.join("program files/Common Files/Native Instruments/Komplete Kontrol/PAResources/image");
    assert!(i.fallback_image_roots.contains(&expected));
    assert!(!i.image_roots.contains(&expected));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_discovery_keeps_host_images_out_of_primary_roots() {
    let t = tempfile::tempdir().unwrap();
    let mut dict = plist::Dictionary::new();
    dict.insert("ContentDir".into(), plist::Value::String("/Library/Example Content/Massive".into()));
    plist::Value::Dictionary(dict).to_file_xml(t.path().join("com.native-instruments.Massive.plist")).unwrap();
    let report = macos::discover(t.path());
    assert!(report.issues.is_empty());
    assert_eq!(report.installations.len(), 1);
    let i = &report.installations[0];
    assert_eq!(i.fallback_image_roots, macos::host_image_roots());
    assert!(i.image_roots.iter().all(|p| !i.fallback_image_roots.contains(p)));
}

#[cfg(target_os = "linux")]
#[test]
fn wine_preset_databases_use_the_prefix_local_appdata_and_mapped_drive() {
    use std::os::unix::fs::symlink;
    let t = tempfile::tempdir().unwrap();
    let prefix = t.path().join("prefix");
    let drive = t.path().join("mapped");
    let appdata = drive.join("Redirected/Native Instruments/Massive");
    std::fs::create_dir_all(&appdata).unwrap();
    std::fs::create_dir_all(drive.join("Products/Massive")).unwrap();
    std::fs::create_dir_all(prefix.join("dosdevices")).unwrap();
    symlink(&drive, prefix.join("dosdevices/d:")).unwrap();
    let db = appdata.join("NIMassiveDatabase2_ul");
    std::fs::write(&db, b"not opened by discovery").unwrap();
    std::fs::write(
        prefix.join("system.reg"),
        r#"WINE REGISTRY Version 2
[Software\\Native Instruments\\Massive] 1
"ContentDir"="D:\\Products\\Massive"
"#,
    )
    .unwrap();
    std::fs::write(
        prefix.join("user.reg"),
        r#"WINE REGISTRY Version 2
[Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Shell Folders] 1
"Local AppData"="D:\\redirected"
"#,
    )
    .unwrap();
    let report = wine::read_prefix(&prefix);
    let candidates = &report.installations[0].preset_databases;
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0].file, db.canonicalize().unwrap());
    assert_eq!(candidates[0].extension, "nmsv");
    let item = drive.join("Products/Massive/Matching.nmsv");
    std::fs::write(&item, b"preset").unwrap();
    assert_eq!(candidates[0].resolve_preset(r"D:\products\massive\matching.nmsv"), Some(item.canonicalize().unwrap()));
    assert!(candidates[0].resolve_preset(r"C:\Products\Massive\Matching.nmsv").is_none());
}

#[test]
fn native_preset_database_paths_follow_the_current_profile() {
    let t = tempfile::tempdir().unwrap();
    let localappdata = t.path().join("Windows/RedirectedLocal");
    let home = t.path().join("macOS/Home");
    let windows_cache = localappdata.join("Native Instruments/FM8/NIFM8Database2_ul");
    let mac_cache = home.join("Library/Application Support/Native Instruments/Massive/NIMassiveDatabase2_ul");
    for path in [&windows_cache, &mac_cache] {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"fixture").unwrap();
    }
    let mut report = DiscoveryReport {
        installations: vec![Installation::registered("fixture", "Expansion", Some(t.path().into()), None)],
        ..Default::default()
    };
    windows::add_preset_databases(&mut report, &localappdata);
    let db = &report.installations[0].preset_databases;
    assert_eq!(db.len(), 1);
    assert_eq!(db[0].file, windows_cache);
    assert_eq!(db[0].paths, PresetPathStyle::Native);
    macos::add_preset_databases(&mut report, &home);
    let db = &report.installations[0].preset_databases;
    assert_eq!(db.len(), 1);
    assert_eq!(db[0].file, mac_cache);
    assert_eq!(db[0].paths, PresetPathStyle::Macos);
    let p = t.path().join("ExternalContent/Example.NMSV");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, b"fixture").unwrap();
    #[cfg(unix)]
    assert_eq!(db[0].resolve_preset(p.to_str().unwrap()), Some(p.canonicalize().unwrap()));
    assert!(db[0].resolve_preset("Relative.nmsv").is_none());
}
