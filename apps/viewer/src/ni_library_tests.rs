use crate::{browser::Browser, settings::Settings};
use deckard_library::{Kind, Query};
#[test]
fn native_prefix_preferences_round_trip() {
    let s = Settings::parse("ni_wine_prefix = /custom/Wine Prefix\nni_wine_prefix = /other/prefix\nlibrary_folder = /samples\n");
    assert_eq!(s.ni_wine_prefixes.len(), 2);
    let restored = Settings::parse(&s.to_text());
    assert_eq!(s.ni_wine_prefixes, restored.ni_wine_prefixes);
    assert_eq!(s.library_folders, restored.library_folders);
}

#[test]
fn a_trailing_blank_library_folder_is_ignored() {
    let settings = Settings::parse("library_folder = /samples/First folder\nlibrary_folder = /samples/Second folder\nlibrary_folder = \n");
    assert_eq!(
        settings.library_folders,
        [std::path::PathBuf::from("/samples/First folder"), std::path::PathBuf::from("/samples/Second folder")]
    );
}

#[test]
fn native_index_reaches_browser_and_knob_touch_facets() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Tagged Kit".into();
    info.set_tags(&[vec!["Kits".into(), "Percussion".into()]], &["Acoustic".into()]);
    std::fs::write(root.join("Kit.mxgrp"), mxprj::container::new_file(*b"GRP ", b"archive", "test", &info, &mut || [0; 16])).unwrap();
    let report = deckard_ni_content::DiscoveryReport {
        installations: vec![deckard_ni_content::Installation::registered("fixture", "Synthetic Expansion", Some(root), None)],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    };
    let mut browser = Browser::default();
    browser.set_content_catalog(report, vec![], false);
    browser.start(None, t.path().join("index.db"), vec![]);
    browser.set_query(Query { kind: Kind::Group, ..Default::default() });
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        browser.poll();
        if !browser.scanning && !browser.waiting() && browser.results.items.len() == 1 {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(browser.results.items.len(), 1);
    assert_eq!(browser.results.products, vec!["Synthetic Expansion"]);
    assert_eq!(browser.results.types, vec![("Kits".into(), 1)]);
    assert!(browser.scan_status.starts_with("Library refreshed"));
    let mut surface = deckard_surface::Surface::new();
    let mut view = deckard_surface::View::default();
    view.browser.kind = 2;
    view.browser.attributes[0] = (browser.results.types.iter().map(|(s, _)| s.clone()).collect(), None);
    let now = std::time::Instant::now();
    surface.event(&deckard_mk3::Event::Button("BUTTON_BROWSE", true), &view, now);
    surface.event(&deckard_mk3::Event::Button("BUTTON_BROWSE", false), &view, now);
    surface.event(&deckard_mk3::Event::Button("BUTTON_CAP_5", true), &view, now);
    let picture = surface.screen_picture(&view).unwrap().1;
    assert!(picture.text_labels().any(|text| text == "Kits"));
    browser.set_query(Query { kind: Kind::Group, types: vec!["Kits".into()], ..Default::default() });
    while browser.waiting() {
        browser.poll();
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    view.browser.attributes[1] = (browser.results.types.iter().map(|(s, _)| s.clone()).collect(), None);
    surface.event(&deckard_mk3::Event::Button("BUTTON_CAP_6", true), &view, now);
    assert!(surface.screen_picture(&view).unwrap().1.text_labels().any(|text| text == "Percussion"));
}
#[test]
fn favorite_and_saved_mutations_refresh_the_answer_without_another_action() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("User");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("Saved.wav");
    std::fs::write(&path, b"RIFF\x04\0\0\0WAVE").unwrap();
    let mut browser = Browser::default();
    browser.start(None, t.path().join("db"), vec![]);
    browser.set_query(Query { user: true, ..Default::default() });
    browser.add_saved(&path);
    browser.set_favorite(&path.to_string_lossy(), true);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    loop {
        browser.poll();
        if browser.results.items.iter().any(|i| i.path == path && i.favorite) {
            break;
        }
        assert!(std::time::Instant::now() < deadline, "saved favorite never reached current answer");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    browser.set_favorite(&path.to_string_lossy(), false);
    while browser.results.items[0].favorite {
        browser.poll();
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn refreshing_the_catalog_keeps_a_pending_quick_browse_search() {
    let t = tempfile::tempdir().unwrap();
    let mut browser = Browser::default();
    browser.start(Some(deckard_library::testing::fixture(t.path())), t.path().join("index.db"), vec![]);
    browser.wait();
    browser.locate_item(Kind::Loop, "Snare[90] Dust".into());
    browser.set_content_catalog(Default::default(), vec![], false);
    browser.wait();
    assert_eq!(browser.query.kind, Kind::Loop);
    assert_eq!(browser.selected_item().map(|i| i.name.as_str()), Some("Snare[90] Dust"));
}

#[test]
fn browser_catalog_reuses_a_completed_index_until_an_explicit_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Expansion");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("Preset.nki"), b"opaque").unwrap();
    let report = deckard_ni_content::DiscoveryReport {
        installations: vec![deckard_ni_content::Installation::registered("fixture", "Expansion", Some(root), None)],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    };
    let product = report.installations[0].id.clone();
    let index = dir.path().join("library.db3");
    let wait = |browser: &mut Browser| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while browser.scanning {
            browser.poll();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    };
    let mut browser = Browser::default();
    browser.connect(None, index.clone(), None);
    browser.set_content_catalog(report.clone(), vec![], false);
    wait(&mut browser);
    assert_eq!(browser.scan_status, "Library refreshed (1 files)");
    drop(browser);

    let mut browser = Browser::default();
    browser.connect(None, index, None);
    for _ in 0..2 {
        browser.set_content_catalog(report.clone(), vec![], false);
        wait(&mut browser);
        assert_eq!(browser.scan_status, "Libraries are up to date");
    }
    assert_eq!(browser.product_status.get(&product).map(String::as_str), Some("Indexed (1 files)"));
    browser.set_content_catalog(report, vec![], true);
    wait(&mut browser);
    assert_eq!(browser.scan_status, "Library refreshed (1 files)");
}
