//! The browser in the window: the panel, its queries and loading what it lists. NI's
//! index is a fixture and DECKARD's own a temp file (never the real ones).

use crate::App;
use crate::browser::BrowseAct;
use crate::layout::{self, Act};
use crate::tests::harness;
use deckard_library::Kind;
use eframe::egui;
use egui_kittest::Harness;
use std::path::{Path, PathBuf};

/// An NKS preset loads as its plug-in, with its state. No window is drawn here, so no
/// audio or MIDI device is opened.
#[test]
fn nks_presets_load_as_their_plugin() {
    use deckard_plugins::{nks, scan};
    let (_tmp, dir) = temp();
    let mut app = App::default();
    app.new_project();
    let entry = |name: &str, instrument: bool, cid: &str| scan::Entry {
        kind: scan::Kind::Vst3,
        vendor: "Vendor".into(),
        name: name.into(),
        instrument,
        location: String::new(),
        cid: cid.into(),
    };
    let synth = "000102030405060708090A0B0C0D0E0F";
    let effect = "101112131415161718191A1B1C1D1E1F";
    app.catalog.entries = vec![entry("Synth", true, synth), entry("Verb", false, effect)];
    let word = |at: usize, hex: &str| u32::from_str_radix(&hex[at * 8..(at + 1) * 8], 16).unwrap();
    let uid = |hex: &str| Some([word(0, hex), word(1, hex), word(2, hex), word(3, hex)]);
    let item = |file: &str, kind: Kind, bytes: &[u8]| {
        let path = dir.join(file);
        std::fs::write(&path, bytes).unwrap();
        deckard_library::Item { kind, name: file.into(), path, ..Default::default() }
    };
    let plugins = |app: &App| -> Vec<(String, String)> {
        let doc = app.doc.clone().unwrap();
        let d = doc.borrow();
        d.project().groups[0].sounds[0].slots.iter().filter_map(|x| x.plugin.as_ref().map(|p| (p.name.clone(), p.id.clone()))).collect()
    };

    let sound_name = |app: &App, s: usize| -> String { app.doc.clone().unwrap().borrow().project().groups[0].sounds[s].name.clone() };
    let lead = item("Lead.nksf", Kind::Instrument, &nks::fixture(uid(synth), 0, "Synth", b"first"));
    app.load_item(&lead, Some((0, 0))).unwrap();
    assert_eq!(plugins(&app), [("Synth".to_string(), format!("Vendor:VST3:INSTR:{synth}"))]);
    assert_eq!(sound_name(&app, 0), "Lead");
    assert_eq!((app.slot_of, app.slot, app.plugin_page), (Some(deckard_doc::Chain::Sound(0, 0)), Some(0), 0));
    assert!(app.plugin_view().is_none());
    // An effect goes last (leaving the sound's name), and an instrument takes the instrument's place and renames the sound.
    let hall = item("Hall.nksfx", Kind::Effect, &nks::fixture(uid(effect), 0, "Verb", b"hall"));
    app.load_item(&hall, Some((0, 0))).unwrap();
    assert_eq!(app.slot, Some(1));
    assert_eq!(sound_name(&app, 0), "Lead");
    let nica = vec![
        vec![
            nks::Knob { id: Some(0), name: "Spread".into(), section: "Performance".into() },
            nks::Knob { id: Some(1), name: "Cutoff".into(), section: String::new() },
        ],
        vec![
            nks::Knob { id: Some(10), name: "Drive".into(), section: "Filter 1".into() },
            nks::Knob { id: Some(11), name: "Reso".into(), section: "Filter 2".into() },
        ],
    ];
    let bass = item("Bass.nksf", Kind::Instrument, &nks::fixture_with_pages(uid(synth), 0, "Synth", b"second", &nica));
    app.load_item(&bass, Some((0, 0))).unwrap();
    assert_eq!(plugins(&app).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["Synth", "Verb"]);
    assert_eq!(sound_name(&app, 0), "Bass");
    {
        let doc = app.doc.clone().unwrap();
        let d = doc.borrow();
        let pr = d.project().groups[0].sounds[0].slots[0].plugin.as_ref().unwrap();
        assert!(pr.chunk.windows(6).any(|w| w == b"second"), "the second preset's state");
        assert_eq!(pr.pages.len(), 2, "NICA pages saved with the plug-in");
        assert_eq!(
            (pr.pages[0].params[0].id, pr.pages[0].params[0].name.as_str(), pr.pages[0].params[0].section.as_str()),
            (0, "Spread", "Performance")
        );
        assert_eq!(crate::saved_page_name(&pr.pages[0]), "Performance");
        assert_eq!(crate::saved_page_name(&pr.pages[1]), "Filter 1 / Filter 2");
    }

    // What can't load says why, and changes nothing.
    let before = plugins(&app);
    let absent = item("Absent.nksf", Kind::Instrument, &nks::fixture(Some([1, 2, 3, 4]), 0, "Omnisphere", b"x"));
    assert_eq!(app.load_item(&absent, Some((0, 0))), Err("Absent.nksf: Omnisphere isn't installed as VST3".to_string()));
    let massive = item("Bass.nmsv", Kind::Instrument, b"\x01\0\0\0");
    assert_eq!(app.load_item(&massive, Some((0, 0))), Err("Bass.nmsv: Massive isn't installed as VST3".to_string()));
    let unknown = item("Old.fxp", Kind::Instrument, b"\x01\0\0\0");
    assert_eq!(app.load_item(&unknown, Some((0, 0))), Err("Old.fxp: .fxp presets can't be loaded yet".to_string()));
    assert_eq!(plugins(&app), before);

    // Native product presets (.nmsv, .nfm8, .nrkt, .rkplr, .ens) load into their VST3.
    app.catalog.entries.push(entry("Massive", true, "202122232425262728292A2B2C2D2E2F"));
    let zapp = item("Zappelmann.nmsv", Kind::Instrument, b"\x01\0\0\0");
    app.load_item(&zapp, Some((0, 0))).unwrap();
    assert_eq!(plugins(&app)[0].0, "Massive");
    assert_eq!(sound_name(&app, 0), "Zappelmann");

    // Adding or replacing an instrument directly also names the sound after it.
    app.sound = 1;
    app.add_slot(layout::AddWhat::Instrument("BassSynth"));
    assert_eq!(sound_name(&app, 1), "Bass Synth");
    app.replace_slot(0, layout::AddWhat::Plugin(entry("Synth", true, synth)));
    assert_eq!(sound_name(&app, 1), "Synth");
}

#[test]
fn unnamed_plugin_pages_derive_category_names_from_knobs() {
    let info = |id: u32, title: &str| deckard_plugins::ParamInfo {
        id,
        title: title.into(),
        short: title.into(),
        default: 0.5,
        ..Default::default()
    };
    let page = |labels: &[&str]| crate::ViewPage {
        name: String::new(),
        knobs: labels.iter().enumerate().map(|(i, l)| Some((info(i as u32, l), (*l).into(), String::new()))).collect(),
        choices: Vec::new(),
        own: false,
    };
    let mut pages = vec![
        page(&["Macro 1", "Macro 2", "Macro 3", "Macro 4", "Engine 1 Vol", "Engine 2 Vol"]),
        page(&["Filter 1 Cutoff", "Filter 1 Resonance", "Filter 1 Drive", "Filter 2 Cutoff", "Filter 2 Resonance"]),
        page(&["Pitch Tracking - Enable", "Pitch Tracking - Smooth", "Pitch Shift - Enable", "Pitch Shift - Shift"]),
    ];
    crate::name_unnamed_pages(&mut pages);
    assert_eq!(pages[0].name, "Macros / Engine");
    assert_eq!(pages[1].name, "Filter 1 / Filter 2");
    assert_eq!(pages[1].knobs[0].as_ref().unwrap().2, "Filter 1");
    assert_eq!(pages[1].knobs[3].as_ref().unwrap().2, "Filter 2");
    assert_eq!(pages[2].name, "Pitch Tracking / Pitch Shift");
}

/// A fresh folder, and the guard that removes it.
fn temp() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    (tmp, dir)
}

fn wav(path: &Path, frames: usize) {
    let spec = hound::WavSpec { channels: 2, sample_rate: 44_100, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).unwrap();
    for i in 0..frames {
        let v = ((i as f32 * 0.05).sin() * 8000.0) as i16;
        w.write_sample(v).unwrap();
        w.write_sample(v).unwrap();
    }
    w.finalize().unwrap();
}

/// The window with the browser open on the fixture index and an own index in `dir`.
fn open_browser(dir: &Path) -> Option<Harness<'static, App>> {
    let mut h = harness(false, false)?;
    let ni = deckard_library::testing::fixture(dir);
    h.state_mut().browser.start(Some(ni), dir.join("library.db3"), Vec::new());
    act(&mut h, BrowseAct::Toggle);
    Some(h)
}

fn act(h: &mut Harness<'static, App>, a: BrowseAct) {
    layout::apply_acts(h.state_mut(), vec![Act::Browse(a)]);
    h.state_mut().browser.wait();
    h.run_steps(2);
}

fn names(h: &Harness<'static, App>) -> Vec<String> {
    h.state().browser.results.items.iter().map(|i| i.name.clone()).collect()
}

#[test]
fn f4_toggles_the_browser() {
    let Some(mut h) = harness(false, false) else { return };
    let (_tmp, dir) = temp();
    h.state_mut().browser.start(None, dir.join("library.db3"), Vec::new());
    assert!(!h.state().browser.open);
    h.key_press(egui::Key::F4);
    h.run_steps(2);
    assert!(h.state().browser.open);
    h.key_press(egui::Key::F4);
    h.run_steps(2);
    assert!(!h.state().browser.open);
}

#[test]
fn choosing_a_type_narrows_results() {
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    assert_eq!(names(&h).len(), 3);
    act(&mut h, BrowseAct::Types(vec!["Drums".into()]));
    assert_eq!(names(&h), ["Kick[120] Lagoon", "Snare[90] Dust"]);
    act(&mut h, BrowseAct::Character("Clean".into(), true));
    assert_eq!(names(&h), ["Kick[120] Lagoon"]);
    // The panel says how many.
    use egui_kittest::kittest::Queryable;
    assert!(h.query_by_label("1 results").is_some());
}

#[test]
fn double_click_loads_a_one_shot_into_the_focused_sound() {
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    let hit = dir.join("Maschine 3/Samples/Hit.wav");
    std::fs::create_dir_all(hit.parent().unwrap()).unwrap();
    wav(&hit, 4410);
    h.state_mut().browser.add_saved(&hit);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::OneShot));
    let i = names(&h).iter().position(|n| n == "Hit").expect("the saved one-shot is listed");
    // An empty sound gets a Sampler with the sample.
    let (g, s) = empty_sound(&h);
    h.state_mut().group = g;
    h.state_mut().sound = s;
    act(&mut h, BrowseAct::Load(i, None));
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let zones = &d.project().groups[g].sounds[s].sampler.as_ref().expect("a Sampler").zones;
    assert_eq!(zones.len(), 1);
    assert!(zones[0].sample.path.ends_with("Hit.wav"));
}

#[test]
fn failed_quick_browse_keeps_browser_filters_cleared_on_the_next_search() {
    use deckard_library::{Item, Library, Query};
    use deckard_surface::{Action, Browse};

    let (_tmp, dir) = temp();
    let path = dir.join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (name, vendor, product, bank, category, character) in [
        ("Kick Hit", "Acme", "Drum Kit", "Studio", "Drums", "Clean"),
        ("Shaker Hit", "Baker", "Percussion Kit", "Live", "Percussion", "Bright"),
    ] {
        lib.add_entry(Item {
            kind: Kind::OneShot,
            path: dir.join(format!("{name}.wav")),
            name: name.into(),
            vendor: vendor.into(),
            product: Some(product.into()),
            bank: vec![product.into(), bank.into()],
            types: vec![vec![category.into()]],
            characters: vec![character.into()],
            ..Default::default()
        });
    }
    drop(lib);
    let mut app = App::default();
    app.new_project();
    let sample = dir.join("Unindexed.wav");
    wav(&sample, 4410);
    app.load_item(&Item { path: sample, kind: Kind::OneShot, ..Default::default() }, None).unwrap();
    app.browser.start(None, path, vec![]);
    for action in [
        BrowseAct::Kind(Kind::OneShot),
        BrowseAct::VendorKey(Some("acme".into())),
        BrowseAct::Product(Some("Drum Kit".into())),
        BrowseAct::Bank(0, Some("Studio".into())),
        BrowseAct::Types(vec!["Drums".into()]),
        BrowseAct::Character("Clean".into(), true),
        BrowseAct::Text("Kick".into()),
    ] {
        app.browse(action);
        app.browser.wait();
    }
    assert_eq!(app.browser.results.items.len(), 1);
    assert_eq!(app.browser.view().vendor, Some(0));
    assert_eq!(app.browser.query.product.as_deref(), Some("Drum Kit"));
    assert_eq!(app.browser.query.browser_bank, ["Studio"]);
    assert_eq!(app.browser.query.types, ["Drums"]);
    assert_eq!(app.browser.query.characters, ["Clean"]);

    app.surface_act(Action::Browse(Browse::Quick(true)));
    app.browser.wait();
    assert!(app.surface_view().control.quick_browse, "the magnifier searched for the loaded sample");
    assert!(app.browser.selected_item().is_none());
    let cleared = Query { kind: Kind::OneShot, ..Default::default() };
    assert_eq!(app.browser.query, cleared);
    assert_eq!(app.browser.results.items.len(), 2);

    app.browse(BrowseAct::Text("Hit".into()));
    app.browser.wait();
    assert_eq!(app.browser.results.items.len(), 2, "the next search should still show both hits");
    assert_eq!(app.browser.view().vendor, None);
    assert_eq!(app.browser.query, Query { text: "Hit".into(), ..cleared });
}

/// The MK3's magnifier is Quick Browse: the search that loaded the sound's sample comes
/// back, on the Control page, until another sound is focused.
#[test]
fn quick_browse_recalls_the_search_that_loaded_the_sample() {
    use deckard_surface::{Action, Browse};
    let (_tmp, dir) = temp();
    let mut h = crate::tests::blank_harness(false);
    h.state_mut().browser.start(None, dir.join("library.db3"), vec![]);
    act(&mut h, BrowseAct::Toggle);
    let hit = dir.join("Maschine 3/Samples/Hit.wav");
    std::fs::create_dir_all(hit.parent().unwrap()).unwrap();
    wav(&hit, 4410);
    h.state_mut().browser.add_saved(&hit);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::OneShot));
    let found = h.state().browser.query.clone();
    let i = names(&h).iter().position(|n| n == "Hit").expect("the saved one-shot is listed");
    let (g, s) = empty_sound(&h);
    h.state_mut().group = g;
    h.state_mut().sound = s;
    act(&mut h, BrowseAct::Load(i, None));
    // Elsewhere since.
    act(&mut h, BrowseAct::User(false));
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    assert_eq!(h.state().surface.page(), "control");
    h.state_mut().surface_act(Action::Browse(Browse::Quick(true)));
    h.state_mut().browser.wait();
    assert_eq!(h.state().browser.query, found, "the search that found it");
    assert_eq!(h.state().browser.selected_item().map(|i| i.name.as_str()), Some("Hit"));
    let view = h.state().surface_view();
    assert!(view.control.quick_browse);
    assert!(view.browser.results.iter().any(|r| r.0 == "Hit"), "the controller has the list");
    // The magnifier again closes it; so does another sound focused.
    h.state_mut().surface_act(Action::Browse(Browse::Quick(false)));
    assert!(!h.state().surface_view().control.quick_browse);
    h.state_mut().surface_act(Action::Browse(Browse::Quick(true)));
    h.state_mut().browser.wait();
    h.state_mut().stop_prehear_after_browse();
    assert!(h.state().surface_view().control.quick_browse, "still the same sound");
    h.state_mut().sound = (s + 1) % 16;
    h.state_mut().stop_prehear_after_browse();
    assert!(!h.state().surface_view().control.quick_browse);
    // A sound with nothing to look for: no list.
    let (g2, s2) = empty_sound(&h);
    (h.state_mut().group, h.state_mut().sound) = (g2, s2);
    h.state_mut().surface_act(Action::Browse(Browse::Quick(true)));
    assert!(!h.state().surface_view().control.quick_browse);
}

#[test]
fn quick_browse_locates_an_audio_loop_instead_of_user_sounds() {
    use deckard_surface::{Action, Browse};
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    let lp = dir.join("Maschine 3/Samples/Handrum[125] Stompola 1.wav");
    std::fs::create_dir_all(lp.parent().unwrap()).unwrap();
    wav(&lp, 88_200);
    let snd_bytes = h.state().doc.as_ref().unwrap().borrow().file_bytes(deckard_doc::FileItem::Sound(0, 0), &Default::default()).unwrap();
    let user_snd = dir.join("Maschine 3/Sounds/OtherSound.mxsnd");
    std::fs::create_dir_all(user_snd.parent().unwrap()).unwrap();
    std::fs::write(&user_snd, snd_bytes).unwrap();
    h.state_mut().browser.add_saved(&lp);
    h.state_mut().browser.add_saved(&user_snd);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    let found = h.state().browser.query.clone();
    let i = names(&h).iter().position(|n| n == "Handrum[125] Stompola 1").expect("user loop listed");
    let (g, s) = empty_sound(&h);
    h.state_mut().group = g;
    h.state_mut().sound = s;
    act(&mut h, BrowseAct::Load(i, None));
    assert!(h.state().doc.as_ref().unwrap().borrow().project().groups[g].sounds[s].audio.is_some());
    // Elsewhere (User Sounds), Quick Browse returns to the User Loops list focused on the loop.
    act(&mut h, BrowseAct::Kind(Kind::Sound));
    assert_eq!(names(&h), ["OtherSound"]);
    h.state_mut().surface_act(Action::Browse(Browse::Quick(true)));
    h.state_mut().browser.wait();
    assert!(h.state().surface_view().control.quick_browse);
    assert_eq!(h.state().browser.query, found);
    assert_eq!(h.state().browser.selected_item().map(|x| x.name.as_str()), Some("Handrum[125] Stompola 1"));
    // Without a remembered search (e.g. a reopened project), it still finds the loop, not User Sounds.
    h.state_mut().browser.searches = crate::browser::Searches::default();
    act(&mut h, BrowseAct::Kind(Kind::Sound));
    h.state_mut().surface_act(Action::Browse(Browse::Quick(true)));
    h.state_mut().browser.wait();
    assert_eq!((h.state().browser.query.kind, h.state().browser.query.user), (Kind::Loop, true));
    assert_eq!(h.state().browser.selected_item().map(|x| x.name.as_str()), Some("Handrum[125] Stompola 1"));
}

#[test]
fn dragging_a_loop_onto_an_empty_sound_makes_an_audio_plugin() {
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    let lp = dir.join("Maschine 3/Samples/Beat[120] Test.wav");
    std::fs::create_dir_all(lp.parent().unwrap()).unwrap();
    wav(&lp, 88_200);
    h.state_mut().browser.add_saved(&lp);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    assert_eq!(names(&h), ["Beat[120] Test"]);
    let (g, s) = empty_sound(&h);
    act(&mut h, BrowseAct::Load(0, Some((g, s))));
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let audio = d.project().groups[g].sounds[s].audio.as_ref().expect("an Audio plug-in");
    assert_eq!(audio.takes.len(), 1);
}

#[test]
fn missing_result_reports_and_loads_nothing() {
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    let rev = h.state().doc.as_ref().unwrap().borrow().revision();
    act(&mut h, BrowseAct::Load(0, None));
    assert!(h.state().status.contains("isn't there"), "{}", h.state().status);
    assert_eq!(h.state().doc.as_ref().unwrap().borrow().revision(), rev);
}

#[test]
fn favorites_mark_and_filter_results() {
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    act(&mut h, BrowseAct::Favorite(1, true));
    act(&mut h, BrowseAct::Favorites(true));
    assert_eq!(names(&h), ["Kick[120] Lagoon"]);
}

/// Each result has a heart: a click adds the favorite, another takes it off, with no
/// right-click menu.
#[test]
fn a_rows_heart_adds_and_removes_a_favorite() {
    use egui_kittest::kittest::Queryable;
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    let favorites = |h: &Harness<'static, App>| h.state().browser.results.items.iter().filter(|i| i.favorite).count();
    assert_eq!(favorites(&h), 0);
    h.query_all_by_label("Add to Favorites").next().expect("a heart on each row").click();
    h.run_steps(2);
    h.state_mut().browser.wait();
    h.run_steps(2);
    assert_eq!(favorites(&h), 1);
    assert_eq!(h.state().browser.selected, None, "the click didn't select the row");
    h.query_by_label("Remove from Favorites").expect("the favorite's heart").click();
    h.run_steps(2);
    h.state_mut().browser.wait();
    h.run_steps(2);
    assert_eq!(favorites(&h), 0);
}

/// A sound with no plug-ins in the focused group.
fn empty_sound(h: &Harness<'static, App>) -> (usize, usize) {
    let g = h.state().group;
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let s = d.project().groups[g].sounds.iter().position(|x| x.slots.is_empty()).expect("an empty sound");
    (g, s)
}

/// A picture of the panel on a copy of NI's index (run by hand:
/// `DECKARD_NI_COPY=<copy of komplete.db3> cargo test -p deckard -- --ignored browser_picture`).
#[test]
#[ignore]
fn browser_picture() {
    let Ok(copy) = std::env::var("DECKARD_NI_COPY") else { return };
    let out = std::env::var("DECKARD_PICTURE").unwrap_or_else(|_| "browser.png".into());
    let (_tmp, dir) = temp();
    let Some(mut h) = harness(false, false) else { return };
    h.state_mut().browser.start(Some(PathBuf::from(copy)), dir.join("library.db3"), Vec::new());
    act(&mut h, BrowseAct::Toggle);
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    act(&mut h, BrowseAct::Types(vec!["Drums".into()]));
    act(&mut h, BrowseAct::Select(3));
    h.run_steps(4);
    h.render().unwrap().save(out).unwrap();
}

#[test]
fn files_lists_folders_then_supported_files() {
    let (_tmp, dir) = temp();
    std::fs::create_dir_all(dir.join("b folder")).unwrap();
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    for f in ["Zed.wav", "a.aif", "kit.mxgrp", "notes.txt", "song.mxprj"] {
        std::fs::write(dir.join(f), b"x").unwrap();
    }
    let names: Vec<(String, bool)> =
        crate::browser::list_folder(&dir).iter().map(|e| (e.path.file_name().unwrap().to_string_lossy().into_owned(), e.dir)).collect();
    assert_eq!(
        names,
        [
            ("b folder".into(), true),
            ("a.aif".into(), false),
            ("kit.mxgrp".into(), false),
            ("song.mxprj".into(), false),
            ("Zed.wav".into(), false)
        ]
    );
}

#[test]
fn pinned_folder_persists() {
    let (_tmp, dir) = temp();
    let Some(mut h) = harness(false, false) else { return };
    act(&mut h, BrowseAct::PinFolder(dir.clone(), true));
    assert!(h.state().settings.favorite_folders.contains(&dir));
    let back = crate::settings::Settings::parse(&h.state().settings.to_text());
    assert!(back.favorite_folders.contains(&dir));
    act(&mut h, BrowseAct::PinFolder(dir.clone(), false));
    assert!(!h.state().settings.favorite_folders.contains(&dir));
}

#[test]
fn double_click_a_wav_in_files_loads_it() {
    let (_tmp, dir) = temp();
    let Some(mut h) = harness(false, false) else { return };
    let lp = dir.join("Groove[94].wav");
    wav(&lp, 225_186);
    act(&mut h, BrowseAct::Folder(dir.clone()));
    assert_eq!(h.state().browser.files.len(), 1);
    let (g, s) = empty_sound(&h);
    h.state_mut().sound = s;
    act(&mut h, BrowseAct::LoadFile(lp.clone(), None));
    let doc = h.state().doc.clone().unwrap();
    assert!(doc.borrow().project().groups[g].sounds[s].audio.is_some(), "a loop on an empty sound is an Audio plug-in");
    // Up goes to the parent folder.
    act(&mut h, BrowseAct::Up);
    assert_eq!(h.state().browser.files_dir, dir.parent().unwrap());
}

/// The window, its user folder a temp one, and the library on it.
fn saving() -> Option<(tempfile::TempDir, Harness<'static, App>, PathBuf)> {
    let (tmp, dir) = temp();
    let mut h = harness(false, false)?;
    h.state_mut().user_dir_override = Some(dir.join("Maschine 3"));
    h.state_mut().browser.start(None, dir.join("library.db3"), Vec::new());
    Some((tmp, h, dir))
}

/// [`saving`] on a new project, so the test runs anywhere, CI included.
fn saving_new() -> (tempfile::TempDir, Harness<'static, App>, PathBuf) {
    let (tmp, dir) = temp();
    let mut h = crate::tests::blank_harness(false);
    h.state_mut().user_dir_override = Some(dir.join("Maschine 3"));
    h.state_mut().browser.start(None, dir.join("library.db3"), Vec::new());
    (tmp, h, dir)
}

fn save_as(h: &mut Harness<'static, App>, what: deckard_doc::FileItem, samples: bool, name: &str) {
    layout::apply_acts(
        h.state_mut(),
        vec![Act::SaveItem(what, if samples { crate::SaveMode::WithSamples } else { crate::SaveMode::SaveAs })],
    );
    let d = h.state_mut().save_dialog.as_mut().expect("the Save dialog");
    d.name = name.into();
    d.types = "Drums › Kick".into();
    d.characters = "Punchy, Dark".into();
    h.state_mut().confirm_save();
    h.state_mut().browser.wait();
    h.run_steps(2);
}

fn sound_with_sampler(h: &Harness<'static, App>) -> (usize, usize) {
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let p = d.project();
    (0..p.groups.len())
        .flat_map(|g| (0..p.groups[g].sounds.len()).map(move |s| (g, s)))
        .find(|&(g, s)| p.groups[g].sounds[s].sampler.as_ref().is_some_and(|x| !x.zones.is_empty()))
        .expect("a sound with a sample")
}

#[test]
fn save_sound_writes_mxsnd_with_tags_and_lists_it_under_user() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let (g, s) = sound_with_sampler(&h);
    save_as(&mut h, deckard_doc::FileItem::Sound(g, s), false, "My Kick");
    let file = dir.join("Maschine 3/Sounds/My Kick.mxsnd");
    let bytes = std::fs::read(&file).expect("saved in the user folder's Sounds");
    let info = mxprj::Project::parse(&bytes).unwrap().sound_info().unwrap();
    assert_eq!(info.name, "My Kick");
    assert_eq!(info.types(), [vec!["Drums".to_string(), "Kick".to_string()]]);
    assert_eq!(info.characters(), ["Punchy", "Dark"]);
    assert_eq!(info.bank, ["User"]);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Sound));
    assert_eq!(names(&h), ["My Kick"]);
}

#[test]
fn preview_goes_where_the_browser_prehears_it() {
    let file = PathBuf::from("Maschine 3/Sounds/My Kick.mxsnd");
    let preview = crate::browser::preview_path(&file);
    assert_eq!(preview, PathBuf::from("Maschine 3/Sounds/.previews/My Kick.mxsnd.wav"));
    let (_tmp, dir) = temp();
    let file = dir.join("Kick.mxsnd");
    std::fs::write(&file, b"x").unwrap();
    crate::browser::write_preview(&crate::browser::preview_path(&file), &[0.5, -0.5], 44_100).unwrap();
    let item = deckard_library::Item { path: file, kind: Kind::Sound, ..Default::default() };
    assert_eq!(crate::browser::prehear_file(&item), Some(crate::browser::preview_path(&item.path)));
}

#[test]
fn save_sound_with_preview_ticked_writes_the_preview() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let (g, s) = sound_with_sampler(&h);
    let what = deckard_doc::FileItem::Sound(g, s);
    let file = dir.join("Maschine 3/Sounds/Heard.mxsnd");
    let preview = crate::browser::preview_path(&file);
    // Unticked: no preview, and the choice is remembered.
    layout::apply_acts(h.state_mut(), vec![Act::SaveItem(what, crate::SaveMode::SaveAs)]);
    assert!(h.state().save_dialog.as_ref().unwrap().preview, "on to begin with");
    h.state_mut().save_dialog.as_mut().unwrap().preview = false;
    h.state_mut().save_dialog.as_mut().unwrap().name = "Heard".into();
    h.state_mut().confirm_save();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(!preview.exists());
    layout::apply_acts(h.state_mut(), vec![Act::SaveItem(what, crate::SaveMode::SaveAs)]);
    assert!(!h.state().save_dialog.as_ref().unwrap().preview, "remembered");
    // Ticked: the preview appears, and the browser finds it.
    let d = h.state_mut().save_dialog.as_mut().unwrap();
    d.preview = true;
    d.name = "Heard".into();
    d.confirm_overwrite = true;
    h.state_mut().confirm_save();
    for _ in 0..200 {
        if preview.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(preview.is_file(), "the preview is written beside the sound");
    let item = deckard_library::Item { path: file, kind: Kind::Sound, ..Default::default() };
    assert_eq!(crate::browser::prehear_file(&item), Some(preview));
}

#[test]
fn save_as_existing_name_asks() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let file = dir.join("Maschine 3/Sounds/Taken.mxsnd");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"theirs").unwrap();
    layout::apply_acts(h.state_mut(), vec![Act::SaveItem(deckard_doc::FileItem::Sound(0, 0), crate::SaveMode::SaveAs)]);
    h.state_mut().save_dialog.as_mut().unwrap().name = "Taken".into();
    h.state_mut().confirm_save();
    assert!(h.state().save_dialog.as_ref().is_some_and(|d| d.confirm_overwrite), "asks first");
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs");
    // Cancel leaves it.
    h.state_mut().save_dialog = None;
    assert_eq!(std::fs::read(&file).unwrap(), b"theirs");
}

#[test]
fn save_again_overwrites_without_dialog() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let (g, s) = sound_with_sampler(&h);
    save_as(&mut h, deckard_doc::FileItem::Sound(g, s), false, "Again");
    let file = dir.join("Maschine 3/Sounds/Again.mxsnd");
    let first = std::fs::read(&file).unwrap();
    // A change, then Save: no dialog, the same file, the same tags.
    h.state().doc.clone().unwrap().borrow_mut().set_level(deckard_doc::Target::Sound(g, s), 0.25).unwrap();
    layout::apply_acts(h.state_mut(), vec![Act::SaveItem(deckard_doc::FileItem::Sound(g, s), crate::SaveMode::Save)]);
    assert!(h.state().save_dialog.is_none());
    let second = std::fs::read(&file).unwrap();
    assert_ne!(first, second);
    let info = mxprj::Project::parse(&second).unwrap().sound_info().unwrap();
    assert_eq!(info.characters(), ["Punchy", "Dark"]);
}

#[test]
fn save_with_samples_copies_them() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let (g, s) = sound_with_sampler(&h);
    save_as(&mut h, deckard_doc::FileItem::Sound(g, s), true, "Packed");
    let samples = dir.join("Maschine 3/Sounds/Packed Samples");
    assert!(std::fs::read_dir(&samples).map(|r| r.count()).unwrap_or(0) > 0, "samples copied beside it");
}

#[test]
fn save_preset_writes_mxfx() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let (g, s, k) = {
        let doc = h.state().doc.clone().unwrap();
        let d = doc.borrow();
        d.project()
            .groups
            .iter()
            .enumerate()
            .flat_map(|(g, x)| x.sounds.iter().enumerate().map(move |(s, y)| (g, s, y)))
            .find_map(|(g, s, y)| y.slots.iter().position(|x| !x.is_instrument()).map(|k| (g, s, k)))
            .unwrap()
    };
    save_as(&mut h, deckard_doc::FileItem::Slot(g, s, k), false, "My FX");
    assert!(dir.join("Maschine 3/Plug-ins/My FX.mxfx").is_file());
}

/// A sound with an NKS preset's plug-ins loaded: `Synth` (an instrument) with knob
/// pages, then `Verb` (an effect). Returns the sound and the instrument's class.
fn sound_with_hosted_plugins(h: &mut Harness<'static, App>, dir: &Path) -> ((usize, usize), String) {
    use deckard_plugins::{nks, scan};
    let entry = |name: &str, instrument: bool, cid: &str| scan::Entry {
        kind: scan::Kind::Vst3,
        vendor: "Vendor".into(),
        name: name.into(),
        instrument,
        location: String::new(),
        cid: cid.into(),
    };
    let (synth, effect) = ("000102030405060708090A0B0C0D0E0F", "101112131415161718191A1B1C1D1E1F");
    h.state_mut().catalog.entries = vec![entry("Synth", true, synth), entry("Verb", false, effect)];
    let word = |at: usize, hex: &str| u32::from_str_radix(&hex[at * 8..(at + 1) * 8], 16).unwrap();
    let uid = |hex: &str| Some([word(0, hex), word(1, hex), word(2, hex), word(3, hex)]);
    let pages = vec![vec![
        nks::Knob { id: Some(0), name: "Spread".into(), section: "Performance".into() },
        nks::Knob { id: Some(1), name: "Cutoff".into(), section: String::new() },
    ]];
    let (g, s) = (0, 0);
    for (file, kind, bytes) in [
        ("Lead.nksf", Kind::Instrument, nks::fixture_with_pages(uid(synth), 0, "Synth", b"lead state", &pages)),
        ("Hall.nksfx", Kind::Effect, nks::fixture(uid(effect), 0, "Verb", b"hall state")),
    ] {
        let path = dir.join(file);
        std::fs::write(&path, bytes).unwrap();
        let item = deckard_library::Item { kind, name: file.into(), path, ..Default::default() };
        h.state_mut().load_item(&item, Some((g, s))).unwrap();
    }
    ((g, s), synth.into())
}

/// Save Preset… on a hosted VST3 plug-in writes an NKS preset where Maschine does:
/// NI's User Content folder, in the plug-in's folder, `.nksf` for an instrument.
#[test]
fn save_preset_of_a_plugin_writes_nks() {
    use deckard_plugins::nks;
    let (_tmp, mut h, dir) = saving_new();
    let ((g, s), synth) = sound_with_hosted_plugins(&mut h, &dir);
    save_as(&mut h, deckard_doc::FileItem::Slot(g, s, 0), false, "My Lead");
    let file = dir.join("User Content/Synth/My Lead.nksf");
    let p = nks::parse(&std::fs::read(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))).unwrap();
    let cid: Vec<u8> = (0..16).map(|i| u8::from_str_radix(&synth[i * 2..i * 2 + 2], 16).unwrap()).collect();
    assert_eq!(p.vst3.map(|c| c.to_vec()), Some(cid));
    assert_eq!((p.name.as_deref(), p.vendor.as_deref()), (Some("Synth"), Some("Vendor")));
    assert!(p.state.starts_with(b"VST3"), "a .vstpreset, as Maschine writes for a VST3");
    assert!(p.state.windows(10).any(|w| w == b"lead state"));
    assert_eq!(p.pages[0][0], nks::Knob { id: Some(0), name: "Spread".into(), section: "Performance".into() });
    assert_eq!(p.info.name, "My Lead");
    assert_eq!(p.info.device_type, "INST");
    assert_eq!(p.info.bankchain, ["Synth", "", ""], "the plug-in's name, as the Library");
    assert_eq!(p.info.types, [vec!["Drums".to_string(), "Kick".to_string()]]);
    assert_eq!(p.info.characters, ["Punchy", "Dark"]);
    assert_eq!(p.info.vendor, "Vendor");
    assert_eq!(p.info.uuid.len(), 36);

    // Listed under User at once.
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Instrument));
    assert!(names(&h).contains(&"My Lead".to_string()), "{:?}", names(&h));

    // Save again: the same file, the same uuid.
    let uuid = p.info.uuid.clone();
    layout::apply_acts(h.state_mut(), vec![Act::SaveItem(deckard_doc::FileItem::Slot(g, s, 0), crate::SaveMode::Save)]);
    assert!(h.state().save_dialog.is_none(), "no dialog");
    assert_eq!(nks::parse(&std::fs::read(&file).unwrap()).unwrap().info.uuid, uuid);

    // And it loads back, with its state.
    let item = deckard_library::Item { kind: Kind::Instrument, name: "My Lead".into(), path: file, ..Default::default() };
    h.state_mut().load_item(&item, Some((g, s))).unwrap();
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let pr = d.project().groups[g].sounds[s].slots[0].plugin.clone().unwrap();
    assert_eq!(pr.name, "Synth");
    assert!(pr.chunk.windows(10).any(|w| w == b"lead state"));
}

/// An effect plug-in's preset is an `.nksfx`.
#[test]
fn save_preset_of_an_effect_plugin_writes_nksfx() {
    let (_tmp, mut h, dir) = saving_new();
    let ((g, s), _) = sound_with_hosted_plugins(&mut h, &dir);
    let k = {
        let doc = h.state().doc.clone().unwrap();
        let d = doc.borrow();
        d.project().groups[g].sounds[s].slots.iter().position(|x| x.plugin.as_ref().is_some_and(|p| p.name == "Verb")).unwrap()
    };
    save_as(&mut h, deckard_doc::FileItem::Slot(g, s, k), false, "Big Hall");
    let p = deckard_plugins::nks::parse(&std::fs::read(dir.join("User Content/Verb/Big Hall.nksfx")).unwrap()).unwrap();
    assert_eq!(p.info.device_type, "FX");
}

/// A preset saved before the browser was ever opened is listed, with its tags, when it
/// is: NI's User Content is one of the user folders the library scans.
#[test]
fn an_nks_preset_saved_before_browsing_is_listed() {
    let (_tmp, dir) = temp();
    let mut h = crate::tests::blank_harness(false);
    h.state_mut().user_dir_override = Some(dir.join("Maschine 3"));
    let ((g, s), _) = sound_with_hosted_plugins(&mut h, &dir);
    save_as(&mut h, deckard_doc::FileItem::Slot(g, s, 0), false, "Early Lead");
    assert!(dir.join("User Content/Synth/Early Lead.nksf").is_file());
    let roots = h.state().library_roots();
    let browser = &mut h.state_mut().browser;
    browser.start(None, dir.join("library.db3"), roots);
    // The preset enters the index during the scan, after the initial query can answer.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while browser.scanning {
        browser.poll();
        assert!(std::time::Instant::now() < deadline, "initial library scan stalled: {}", browser.scan_status);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(browser.scan_status.starts_with("Library refreshed"), "{}", browser.scan_status);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Instrument));
    assert_eq!(names(&h), ["Early Lead"]);
    let item = h.state().browser.results.items[0].clone();
    assert_eq!(item.types, [vec!["Drums".to_string(), "Kick".to_string()]]);
    assert_eq!(item.product.as_deref(), Some("Synth"), "filed under its plug-in");
}

/// DECKARD's own modules are stored like VST3 plug-ins, but their presets aren't NKS
/// (NI's apps can't load them): Zhora's saves as a Maschine `.mxinst`, as an
/// internal module's does in Maschine, and is listed under User.
#[test]
fn save_preset_of_a_deckard_module_writes_mxinst() {
    let (_tmp, mut h, dir) = saving_new();
    {
        let app = h.state_mut();
        (app.group, app.sound, app.chain_tab, app.channel) = (0, 0, crate::layout::ChainTab::Sound, false);
        app.add_slot(crate::layout::AddWhat::Plugin(crate::layout::native_entry(&deckard_plugins::zhora::CLASS)));
    }
    save_as(&mut h, deckard_doc::FileItem::Slot(0, 0, 0), false, "My Zhora");
    assert!(!dir.join("User Content").exists(), "no NKS preset");
    let file = dir.join("Maschine 3/Plug-ins/My Zhora.mxinst");
    assert!(file.is_file(), "{} saved", file.display());
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Instrument));
    assert!(names(&h).contains(&"My Zhora".to_string()), "{:?}", names(&h));
}

/// BROWSE on the controller shows the app's library, and its LOAD loads into the
/// focused sound (the 4-D encoder moves the focus first).
#[test]
fn controller_browse_load_loads_into_the_focused_sound() {
    let (_tmp, dir) = temp();
    let Some(mut h) = harness(true, false) else { return };
    if !matches!(h.state().controller, Some(Ok(_))) {
        return;
    }
    let hit = dir.join("Maschine 3/Samples/Hit.wav");
    std::fs::create_dir_all(hit.parent().unwrap()).unwrap();
    wav(&hit, 4410);
    let ni = deckard_library::testing::fixture(&dir);
    h.state_mut().browser.start(Some(ni), dir.join("library.db3"), Vec::new());
    h.state_mut().browser.add_saved(&hit);
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::OneShot));
    let i = names(&h).iter().position(|n| n == "Hit").unwrap();
    let (g, s) = empty_sound(&h);
    h.state_mut().group = g;
    h.state_mut().sound = s;
    h.run_steps(3);
    // What the controller shows is the app's library.
    let view = match &h.state().controller {
        Some(Ok(c)) => c.host.state.borrow().browser.clone(),
        _ => unreachable!(),
    };
    assert_eq!(view.kind, 6);
    assert!(view.user);
    assert!(view.results.iter().any(|r| r.0 == "Hit"));
    // The page's calls: focus on "Hit", then LOAD.
    if let Some(Ok(c)) = &h.state().controller {
        let mut st = c.host.state.borrow_mut();
        st.browse_calls.push(deckard_lua_host::state::BrowseCall::Focus(i as i64));
        st.browse_calls.push(deckard_lua_host::state::BrowseCall::Load);
    }
    h.run_steps(3);
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let zones = &d.project().groups[g].sounds[s].sampler.as_ref().expect("a Sampler").zones;
    assert!(zones[0].sample.path.ends_with("Hit.wav"));
}

/// A library folder added in Preferences is listed under Factory, its name (less
/// " Library") as the product; removing it takes it out.
#[test]
fn library_folder_items_show_as_factory() {
    let Some((_tmp, mut h, dir)) = saving() else { return };
    let pack = dir.join("Retro Pack Library");
    deckard_library::testing::tagged_file(&pack.join("Sounds/Tape Snare.mxsnd"), "Tape Snare", &[&["Drums", "Snare"]], &[]);
    act(&mut h, BrowseAct::LibraryFolder(pack.clone(), true));
    assert!(h.state().settings.library_folders.contains(&pack));
    act(&mut h, BrowseAct::Kind(Kind::Sound));
    let item = h.state().browser.results.items.iter().find(|i| i.name == "Tape Snare").cloned().expect("listed under Factory");
    assert_eq!(item.product.as_deref(), Some("Retro Pack"));
    assert!(!item.user);
    act(&mut h, BrowseAct::LibraryFolder(pack.clone(), false));
    act(&mut h, BrowseAct::Kind(Kind::Sound));
    assert!(names(&h).iter().all(|n| n != "Tape Snare"));
}

/// Save goes back to the file only for the same sound: in another project (or after
/// the sound at that place changed) it asks again rather than overwrite.
#[test]
fn save_after_opening_another_project_asks_again() {
    let Some((_tmp, mut h, _dir)) = saving() else { return };
    let (g, s) = sound_with_sampler(&h);
    save_as(&mut h, deckard_doc::FileItem::Sound(g, s), false, "First");
    let path = h.state().path.clone().unwrap();
    h.state_mut().open(&path);
    h.run_steps(2);
    layout::apply_acts(h.state_mut(), vec![Act::SaveItem(deckard_doc::FileItem::Sound(g, s), crate::SaveMode::Save)]);
    assert!(h.state().save_dialog.is_some(), "asks where to save");
}

/// The controller is handed the library only when it changed.
#[test]
fn the_view_revision_moves_only_on_change() {
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    let r0 = h.state().browser.revision();
    h.run_steps(3);
    assert_eq!(h.state().browser.revision(), r0);
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    assert_ne!(h.state().browser.revision(), r0);
    let r1 = h.state().browser.revision();
    act(&mut h, BrowseAct::Focus(1));
    assert_ne!(h.state().browser.revision(), r1);
}

/// An indexed Rack fixture reaches the missing-host check without any NI files or plug-ins.
fn rack_browser_fixture(dir: &Path, kind: Kind, names: &[&str]) -> App {
    let index = dir.join("library.db3");
    let mut library = deckard_library::Library::new(None, &index).unwrap();
    for &name in names {
        let path = dir.join(format!("{name}.NKSR"));
        std::fs::write(&path, b"placeholder").unwrap();
        library.add_entry(deckard_library::Item {
            kind,
            name: name.into(),
            path,
            types: vec![vec!["Reverb".into()]],
            ..Default::default()
        });
    }
    drop(library);
    let mut app = App::default();
    app.new_project();
    if kind == Kind::Instrument {
        app.doc.as_ref().unwrap().borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    }
    for chain in [deckard_doc::Chain::Sound(0, 0), deckard_doc::Chain::Group(0), deckard_doc::Chain::Master] {
        let mut doc = app.doc.as_ref().unwrap().borrow_mut();
        let slot = usize::from(kind == Kind::Instrument && chain == deckard_doc::Chain::Sound(0, 0));
        doc.add_slot_in(chain, slot, &deckard_doc::NewModule::Effect("Compressor")).unwrap();
    }
    app.browser.connect(None, index, None);
    app.browse(BrowseAct::Kind(kind));
    app.browser.wait();
    assert_eq!(app.browser.results.items.len(), names.len());
    app
}

#[test]
fn desktop_browser_explains_unavailable_rack_import() {
    check_desktop_missing_rack_host(Kind::Effect, "Reaktor 6 FX VST3 is required");
    check_desktop_missing_rack_host(Kind::Instrument, "Reaktor 6 VST3 is required");
}

fn check_desktop_missing_rack_host(kind: Kind, missing: &str) {
    use egui_kittest::kittest::Queryable;

    let (_tmp, dir) = temp();
    let mut app = rack_browser_fixture(&dir, kind, &["Test Rack"]);
    let path = dir.join("Test Rack.NKSR");
    app.browser.open = true;
    let mut h =
        Harness::builder().with_size(egui::vec2(600.0, 720.0)).build_ui_state(|ui, app: &mut App| layout::browser::panel(app, ui), app);
    let reason = "Direct Rack import is unavailable.";
    assert!(h.query_by_label(reason).is_none());
    layout::apply_acts(h.state_mut(), vec![Act::Browse(BrowseAct::Load(0, None))]);
    h.state_mut().poll_item_load();
    assert!(h.state().item_load.is_some());
    h.state_mut().poll_item_load();
    h.run_steps(1);
    assert!(h.query_by_label(reason).is_some(), "the normal Browser needs to explain the failed load");
    assert!(h.query_by_label("To open the Rack manually, use File → Open in Reaktor.").is_some());
    assert!(h.state().status.contains(missing), "{}", h.state().status);

    // An indexed file that disappears keeps the existing missing-file result.
    std::fs::remove_file(&path).unwrap();
    layout::apply_acts(h.state_mut(), vec![Act::Browse(BrowseAct::Load(0, None))]);
    h.run_steps(1);
    assert_eq!(h.state().status, format!("{} isn't there", path.display()));
    assert!(h.state().item_load.is_none());
    assert!(h.query_by_label(reason).is_none());
}

#[test]
fn rack_readback_error_preserves_project_and_undo_history() {
    let (_tmp, dir) = temp();
    let mut app = rack_browser_fixture(&dir, Kind::Effect, &["Test Rack"]);
    let item = deckard_library::Item { name: "Test Rack".into(), kind: deckard_library::Kind::Effect, ..Default::default() };
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().rename(deckard_doc::Target::Group(0), "Existing edit").unwrap();
    let before = doc.borrow().to_bytes().unwrap();
    let revision = doc.borrow().revision();
    let undo_labels = || doc.borrow().undo_labels().into_iter().map(str::to_owned).collect::<Vec<_>>();
    let undo = undo_labels();
    assert!(!undo.is_empty());

    // Inject the resolver's error at the shared Browser/MK3 completion boundary.
    for stage in ["initial state", "loaded Rack"] {
        let reason = format!("Reaktor failed while reading the {stage}: reading the plug-in's component state failed (1)");
        let error = app.finish_reaktor_rack(&item, deckard_doc::Chain::Sound(0, 0), Some(Err(reason.clone()))).unwrap_err();
        assert!(error.contains(&reason));
        assert!(doc.borrow().to_bytes().unwrap() == before);
        assert_eq!(doc.borrow().revision(), revision);
        assert_eq!(undo_labels(), undo);
    }
}

#[test]
fn resolved_effect_rack_appends_to_the_requested_chain() {
    use deckard_doc::Chain;

    let (_tmp, dir) = temp();
    let mut app = rack_browser_fixture(&dir, Kind::Effect, &["Test Rack"]);
    let item = app.browser.results.items[0].clone();
    let cid = "101112131415161718191A1B1C1D1E1F";
    let doc = app.doc.clone().unwrap();
    // Marked as resolved without loading a licensed plug-in.
    for chain in [Chain::Group(0), Chain::Master, Chain::Sound(0, 0)] {
        let plugin = deckard_plugins::nks::Resolved {
            id: format!("Native Instruments:VST3:FX:{cid}"),
            name: "Reaktor 6 FX".into(),
            chunk: Vec::new(),
            pages: Vec::new(),
        };
        app.finish_reaktor_rack(&item, chain, Some(Ok(plugin))).unwrap();
        assert_eq!(doc.borrow().chain_slots(chain).unwrap().len(), 2);
        assert_eq!(app.slot_of, Some(chain));
        assert_eq!(app.slot, Some(1));
    }
}

#[test]
fn desktop_browser_double_click_retries_the_visible_rack() {
    use egui_kittest::kittest::Queryable;

    let (_tmp, dir) = temp();
    let racks = ["Band On The Side", "Berlin Town HiFi", "Drivers Seat", "Jet Ski", "REM Phase", "Space Drive"];
    let mut app = rack_browser_fixture(&dir, Kind::Effect, &racks);
    app.browser.open = true;
    let doc = app.doc.clone().unwrap();
    let before = doc.borrow().to_bytes().unwrap();
    let revision = doc.borrow().revision();
    let undo_labels = || doc.borrow().undo_labels().into_iter().map(str::to_owned).collect::<Vec<_>>();
    let undo = undo_labels();
    let mut h = Harness::builder().with_size(egui::vec2(1500.0, 930.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut App| {
            app.poll_item_load();
            layout::browser::panel(app, ui);
        },
        app,
    );
    assert_eq!(names(&h), racks);

    let first_row = |h: &Harness<'static, App>| {
        let heart = h.query_all_by_label("Add to Favorites").next().expect("the top result's heart").rect();
        egui::pos2(heart.max.x + 40.0, heart.center().y)
    };
    let double_click = |h: &mut Harness<'static, App>, pos| {
        h.hover_at(pos);
        h.step();
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
                h.step();
            }
            h.step();
        }
    };
    let reason = "Direct Rack import is unavailable.";
    for attempt in ["initial load", "direct retry"] {
        h.run_steps(40);
        let pos = first_row(&h);
        double_click(&mut h, pos);
        let status = &h.state().status;
        assert_eq!(status, "Loading Band On The Side…", "{attempt} at {pos:?}");
        h.run_steps(3);
        assert!(h.state().status.starts_with("Band On The Side: direct Rack import is unavailable"));
        assert!(h.state().item_load.is_none());
        assert!(h.query_by_label(reason).is_some());
        assert!(h.query_by_label("To open the Rack manually, use File → Open in Reaktor.").is_some());
        assert_eq!(h.state().browser.selected, Some(0));
    }
    assert!(doc.borrow().to_bytes().unwrap() == before);
    assert_eq!(doc.borrow().revision(), revision);
    assert_eq!(undo_labels(), undo);
}

#[test]
fn mk3_browser_explains_unavailable_rack_import_without_editing_project() {
    use layout::ChainTab;

    for tab in [ChainTab::Sound, ChainTab::Group, ChainTab::Master] {
        check_mk3_missing_rack_host(Kind::Effect, tab, "Reaktor 6 FX VST3 is required");
    }
    check_mk3_missing_rack_host(Kind::Instrument, ChainTab::Sound, "Reaktor 6 VST3 is required");
}

fn check_mk3_missing_rack_host(kind: Kind, tab: layout::ChainTab, missing: &str) {
    use crate::mk3_io::ScreenFrame;
    use deckard_mk3::Event;

    let (_tmp, dir) = temp();
    let mut app = rack_browser_fixture(&dir, kind, &["Test Rack"]);
    app.chain_tab = tab;
    let doc = app.doc.clone().unwrap();
    let before = doc.borrow().to_bytes().unwrap();
    let revision = doc.borrow().revision();
    let undo_labels = || doc.borrow().undo_labels().into_iter().map(str::to_owned).collect::<Vec<_>>();
    let undo = undo_labels();
    let mut reqs = Vec::new();
    let mut buttons = |app: &mut App, states: &[(&'static str, bool)]| {
        app.mk3_events(states.iter().map(|&(button, down)| Event::Button(button, down)).collect(), &mut reqs)
    };
    let assert_types = |out: crate::Mk3Out| {
        let Some((_, ScreenFrame::Picture(picture))) = out.screens else { panic!("expected a new MK3 display frame") };
        let labels: Vec<_> = picture.text_labels().collect();
        assert!(labels.contains(&"TYPES") && labels.contains(&"Reverb"), "touch alone should show the filter choices: {labels:?}");
        assert!(!labels.contains(&"Direct Rack import unavailable"), "{labels:?}");
    };
    buttons(&mut app, &[("BUTTON_BROWSE", true), ("BUTTON_BROWSE", false)]);
    app.browser.wait();
    app.browse(BrowseAct::Focus(0));
    assert_eq!(app.surface.page(), "browse");
    assert_types(buttons(&mut app, &[("BUTTON_CAP_5", true)]));
    for button in ["BUTTON_SCREEN_8", "BUTTON_WHEEL"] {
        buttons(&mut app, &[(button, true), (button, false)]);
        assert_eq!(app.surface_view().loading.as_deref(), Some("Test Rack"));
        app.poll_item_load();
        app.poll_item_load();
        let view = app.surface_view();
        assert!(view.loading.is_none());
        assert!(app.status.contains(missing), "{button}: {}", app.status);
        let (_, picture) = app.surface.screen_picture(&view).expect("a new MK3 display frame");
        let labels: Vec<_> = picture.text_labels().collect();
        assert!(labels.contains(&"Direct Rack import unavailable"), "{button}: {labels:?}");
        assert!(labels.contains(&"Reaktor: File > Open"), "{button}: {labels:?}");
        assert!(!labels.contains(&"TYPES"), "the rejection takes priority over the open filter: {labels:?}");
        assert_eq!(app.surface.page(), "browse");
        assert!(app.surface.error().is_none());
        assert!(app.output.is_none());
        assert!(doc.borrow().to_bytes().unwrap() == before, "project bytes changed via {button}");
        assert_eq!(doc.borrow().revision(), revision);
        assert_eq!(undo_labels(), undo);
        if button == "BUTTON_SCREEN_8" {
            buttons(&mut app, &[("BUTTON_CAP_5", false)]);
            assert_types(buttons(&mut app, &[("BUTTON_CAP_5", true)]));
        }
    }
}

/// On DECKARD's MK3 surface, BROWSE loads via both display button 8 (LOAD) and the 4-D
/// encoder press (even after moving the wheel bracket to a filter), replacing an
/// existing Sampler sample with a full-range one-shot and focusing the loaded slot.
#[test]
fn mk3_surface_browse_load_button_and_wheel_load_one_shots() {
    use deckard_mk3::Event;
    let (_tmp, dir) = temp();
    let mut app = App::default();
    app.new_project();
    let (hit, clap) = (dir.join("Maschine 3/Samples/Hit.wav"), dir.join("Maschine 3/Samples/Clap.wav"));
    std::fs::create_dir_all(hit.parent().unwrap()).unwrap();
    wav(&hit, 4410);
    wav(&clap, 4410);
    let ni = deckard_library::testing::fixture(&dir);
    app.browser.start(Some(ni), dir.join("library.db3"), Vec::new());
    app.browser.add_saved(&hit);
    app.browser.add_saved(&clap);
    app.browse(BrowseAct::User(true));
    app.browse(BrowseAct::Kind(Kind::OneShot));
    app.browser.wait();
    let list = |app: &App| -> Vec<String> { app.browser.results.items.iter().map(|i| i.name.clone()).collect() };
    let hit_i = list(&app).iter().position(|n| n == "Hit").unwrap();
    let clap_i = list(&app).iter().position(|n| n == "Clap").unwrap();
    let (g, s) = (0, 0);
    app.group = g;
    app.sound = s;
    let mut reqs = Vec::new();
    app.mk3_events(vec![Event::Button("BUTTON_BROWSE", true), Event::Button("BUTTON_BROWSE", false)], &mut reqs);
    assert_eq!(app.surface.page(), "browse");

    // Display button 8 (LOAD) sets up a Sampler with a single full-range zone and focuses slot 0.
    app.browse(BrowseAct::Focus(hit_i));
    app.mk3_events(vec![Event::Button("BUTTON_SCREEN_8", true), Event::Button("BUTTON_SCREEN_8", false)], &mut reqs);
    assert!(app.item_load.is_some(), "the load waits for the loading overlay");
    app.poll_item_load();
    app.poll_item_load();
    {
        let doc = app.doc.clone().unwrap();
        let d = doc.borrow();
        let snd = &d.project().groups[g].sounds[s];
        let zones = &snd.sampler.as_ref().expect("a Sampler").zones;
        assert_eq!(zones.len(), 1);
        assert!(zones[0].sample.path.ends_with("Hit.wav"));
        assert_eq!(zones[0].key_range, (0, 127));
        assert_eq!(snd.name, "Hit");
    }
    assert_eq!(app.slot, Some(0));

    // Move the wheel bracket left onto a filter, then press the 4-D encoder (BUTTON_WHEEL):
    // it still loads the focused result into the sound, replacing the previous one-shot.
    app.browse(BrowseAct::Focus(clap_i));
    app.mk3_events(
        vec![
            Event::Button("BUTTON_WHEEL_LEFT", true),
            Event::Button("BUTTON_WHEEL_LEFT", false),
            Event::Button("BUTTON_WHEEL", true),
            Event::Button("BUTTON_WHEEL", false),
        ],
        &mut reqs,
    );
    app.poll_item_load();
    app.poll_item_load();
    let doc = app.doc.clone().unwrap();
    let d = doc.borrow();
    let snd = &d.project().groups[g].sounds[s];
    let zones = &snd.sampler.as_ref().expect("a Sampler").zones;
    assert_eq!(zones.len(), 1);
    assert!(zones[0].sample.path.ends_with("Clap.wav"));
    assert_eq!(snd.name, "Clap");
}

#[test]
fn mk3_surface_browse_load_appends_factory_effect_to_the_selected_chain() {
    use deckard_doc::Chain;
    use deckard_mk3::Event;
    use deckard_plugins::{nks, scan, state};

    let (_tmp, dir) = temp();
    let cid = "101112131415161718191A1B1C1D1E1F";
    let uid = Some([0x10111213, 0x14151617, 0x18191a1b, 0x1c1d1e1f]);
    let path = dir.join("Hall.nksfx");
    std::fs::write(&path, nks::fixture(uid, 0, "Verb", b"saved hall settings")).unwrap();
    let ni = deckard_library::testing::fixture(&dir);
    let db = rusqlite::Connection::open(&ni).unwrap();
    db.execute(
        "INSERT INTO k_sound_info (id, name, content_path_id, file_name) VALUES (40, 'Hall', 1, ?1)",
        [path.to_string_lossy().as_ref()],
    )
    .unwrap();
    db.execute("INSERT INTO p_sound_info_Effect_2 (id, name, entry1, content_path_id) VALUES (40, 'Hall', 'Verb', 1)", []).unwrap();
    drop(db);

    for (tab, chain, existing) in [
        (crate::layout::ChainTab::Group, Chain::Group(0), false),
        (crate::layout::ChainTab::Master, Chain::Master, false),
        (crate::layout::ChainTab::Sound, Chain::Sound(0, 0), false),
        (crate::layout::ChainTab::Sound, Chain::Sound(0, 0), true),
    ] {
        let mut app = App::default();
        app.new_project();
        app.catalog.entries = vec![scan::Entry {
            kind: scan::Kind::Vst3,
            vendor: "Vendor".into(),
            name: "Verb".into(),
            instrument: false,
            location: String::new(),
            cid: cid.into(),
        }];
        app.chain_tab = tab;
        let doc = app.doc.clone().unwrap();
        assert!(doc.borrow().chain_slots(chain).unwrap().is_empty());
        if existing {
            let effect = deckard_doc::NewModule::Plugin { id: format!("Vendor:VST3:FX:{cid}"), name: "Verb".into(), chunk: Vec::new() };
            doc.borrow_mut().add_slot_in(chain, 0, &effect).unwrap();
        }
        let before = doc.borrow().chain_slots(chain).unwrap().to_vec();
        let sound_before = doc.borrow().chain_slots(Chain::Sound(0, 0)).unwrap().to_vec();
        app.browser.connect(Some(ni.clone()), dir.join("effect-library.db3"), None);
        app.browse(BrowseAct::Kind(Kind::Effect));
        let mut reqs = Vec::new();
        app.mk3_events(vec![Event::Button("BUTTON_BROWSE", true), Event::Button("BUTTON_BROWSE", false)], &mut reqs);
        assert_eq!(app.surface.page(), "browse");
        app.browser.wait();
        app.browse(BrowseAct::Focus(0));
        let item = app.browser.selected_item().expect("the indexed factory effect");
        assert_eq!(item.path, path);
        assert!(!item.user);
        app.mk3_events(vec![Event::Button("BUTTON_SCREEN_8", true), Event::Button("BUTTON_SCREEN_8", false)], &mut reqs);
        assert!(app.item_load.is_some(), "missing load overlay on {chain:?}: {}", app.status);
        app.poll_item_load();
        app.poll_item_load();

        let d = doc.borrow();
        let slots = d.chain_slots(chain).unwrap();
        assert_eq!(slots.len(), before.len() + 1, "Load must append to {chain:?}");
        assert_eq!(&slots[..before.len()], &before);
        let restored = slots.last().unwrap().plugin.as_ref().unwrap();
        assert_eq!(restored.id, format!("Vendor:VST3:FX:{cid}"));
        assert_eq!(state::unwrap_chunk(&restored.chunk, state::Format::Vst3).unwrap().component, b"saved hall settings");
        assert_eq!(app.chain(), chain);
        assert_eq!(app.slot, Some(slots.len() - 1));
        if chain == Chain::Sound(0, 0) && before.is_empty() {
            let key = deckard_plugins::Slot::Chain { group: 0, sound: 0, slot: 0 };
            assert_eq!(app.plugin_slot_key(chain, 0), key);
            assert!(app.wanted_plugins().iter().any(|(slot, _)| *slot == key));
        } else if chain != Chain::Sound(0, 0) {
            assert_eq!(d.chain_slots(Chain::Sound(0, 0)).unwrap(), sound_before);
        }
    }
}

#[test]
fn many_types_and_characters_keep_results_on_screen() {
    use deckard_library::{BrowserProjection, BrowserResults, FacetChoice, Item, TypeFacet};
    use egui_kittest::kittest::Queryable;
    let mut app = App::default();
    app.browser.open = true;
    let choices =
        |name, count| (0..60).map(move |i| FacetChoice { key: format!("{i:02}"), label: format!("{name} {i:02}"), count }).collect();
    let items: Vec<_> = (0..20)
        .map(|i| Item {
            kind: Kind::Instrument,
            name: format!("Preset {i:02}"),
            path: PathBuf::from(format!("preset-{i:02}.mxinst")),
            ..Default::default()
        })
        .collect();
    app.browser.projection = Some(BrowserProjection {
        types: vec![TypeFacet { parent: Vec::new(), choices: choices("Type", 10) }],
        characters: choices("Character", 5),
        results: BrowserResults { items: items.into(), ..Default::default() }.into(),
        ..Default::default()
    });
    let height = 720.0;
    let mut h = Harness::builder()
        .with_size(egui::vec2(600.0, height))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| layout::browser::panel(app, ui), app);
    h.run_steps(3);
    let count_rect = h.get_by_label("20 results").rect();
    let prehear_rect = h.get_by_label("▶ Prehear").rect();
    assert!(
        count_rect.max.y + 120.0 < prehear_rect.min.y,
        "results list has vertical room: count={count_rect:?}, prehear={prehear_rect:?}"
    );
    assert!(prehear_rect.max.y <= height, "prehear row stays inside the window: {prehear_rect:?}");
}

#[test]
fn group_browser_toggles_routing_and_patterns_on_load() {
    use deckard_doc::{SoundRoute, Target};
    use deckard_model::{AudioDest, Note};
    use egui_kittest::kittest::Queryable;
    let Some((_tmp, mut h, _dir)) = saving() else { return };
    act(&mut h, BrowseAct::Toggle);
    // Source group saved to User library with its own pattern and routing.
    {
        let doc = h.state().doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        d.rename(Target::Group(0), "Saved Kit").unwrap();
        d.rename(Target::Sound(0, 0), "Kit Kick").unwrap();
        d.add_pattern(0, 0, "Kit Pattern").unwrap();
        d.set_sound_route(0, 0, SoundRoute::Output(AudioDest::Master)).unwrap();
    }
    save_as(&mut h, deckard_doc::FileItem::Group(0), false, "Saved Kit");
    // Now set the current group's own pattern and routing that we want to keep.
    let note =
        Note { ratchet: Default::default(), expr: None, sound: 0, position: 480, length: 240, pitch: 72, velocity: 90, probability: 100 };
    {
        let doc = h.state().doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        d.rename(Target::Sound(0, 0), "Old Sound").unwrap();
        d.clear_pattern(0, 0).unwrap();
        d.rename(Target::Pattern(0, 0), "Kept Groove").unwrap();
        d.add_note(0, 0, note).unwrap();
        d.set_sound_route(0, 0, SoundRoute::Output(AudioDest::None)).unwrap();
        d.set_sound_route(0, 0, SoundRoute::MidiSource("All".into())).unwrap();
    }
    act(&mut h, BrowseAct::User(true));
    act(&mut h, BrowseAct::Kind(Kind::Group));
    assert!(h.query_by_label("+ ROUTING").is_some());
    assert!(h.query_by_label("+ PATTERNS").is_some());
    act(&mut h, BrowseAct::Routing(false));
    act(&mut h, BrowseAct::Patterns(false));
    let i = names(&h).iter().position(|n| n == "Saved Kit").expect("saved group is listed");
    act(&mut h, BrowseAct::Load(i, None));
    // A Group loads off the UI thread: wait for it to be applied.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while h.state().group_load.is_some() {
        h.state_mut().poll_group_load();
        assert!(std::time::Instant::now() < deadline, "Group load timed out: {}", h.state().status);
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(h.state().status.ends_with(" loaded"), "status: {}", h.state().status);
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let g = &d.project().groups[0];
    assert_eq!(g.name, "Saved Kit");
    assert_eq!(g.sounds[0].name, "Kit Kick");
    assert_eq!(g.sounds[0].channel.dest, AudioDest::None);
    assert_eq!(g.sounds[0].channel.midi_source, "All");
    assert_eq!(g.patterns[0].name, "Kept Groove");
    assert_eq!(g.patterns[0].notes, vec![note]);
}

/// A project opened from the browser replaces the open one; Undo, with nothing of the
/// new one's to undo, brings the old one back as it was: its edits, its undo history,
/// its file. Unsaved changes discarded at the prompt come back too.
#[test]
fn undo_after_opening_a_project_brings_the_last_one_back() {
    let (_tmp, dir) = temp();
    let ctx = egui::Context::default();
    let groups = |app: &App| app.doc.as_ref().unwrap().borrow().project().groups.len();
    let project = |name: &str, groups: usize| {
        let mut d = deckard_doc::Document::new_project().unwrap();
        while d.project().groups.len() < groups {
            d.add_group().unwrap();
        }
        let path = dir.join(name);
        d.save_as(&path).unwrap();
        deckard_library::Item { kind: Kind::Project, name: name.into(), path, ..Default::default() }
    };
    let (two, three) = (project("Two.mxprj", 2), project("Three.mxprj", 3));
    // (An open runs as steps behind its terminal: to their end, as the frames would.)
    let opened = |app: &mut App| {
        app.boot_to_end();
        app.boot = None;
    };
    let mut app = App::default();
    app.new_project();
    app.load_item(&two, None).unwrap();
    opened(&mut app);
    // An edit of its own, saved.
    app.doc.as_ref().unwrap().borrow_mut().add_group().unwrap();
    app.doc.as_ref().unwrap().borrow_mut().save_as(&two.path).unwrap();
    assert_eq!(groups(&app), 3);
    let undo_steps = app.doc.as_ref().unwrap().borrow().undo_labels().len();

    app.load_item(&three, None).unwrap();
    opened(&mut app);
    assert_eq!((groups(&app), app.path.clone()), (3, Some(three.path.clone())));
    let offered = |app: &App| {
        crate::menu::menus(app)
            .into_iter()
            .flat_map(|(_, items)| items)
            .any(|i| matches!(i, crate::menu::Item::Command { label, enabled: true, .. } if label == "Undo Open Project"))
    };
    assert!(offered(&app), "the Edit menu offers it");
    app.run_command(&ctx, crate::menu::Command::Undo(1));
    assert_eq!(app.path, Some(two.path.clone()), "the last project is back");
    assert_eq!(groups(&app), 3, "as it was");
    assert_eq!(app.doc.as_ref().unwrap().borrow().undo_labels().len(), undo_steps, "with its undo history");
    app.run_command(&ctx, crate::menu::Command::Undo(1));
    assert_eq!(groups(&app), 2, "its own undo goes on");

    // Opened over unsaved changes, discarded at the prompt: back with them.
    assert!(app.dirty());
    app.load_item(&three, None).unwrap();
    let then = app.confirm.take().expect("asks about the unsaved changes");
    app.proceed(&ctx, then);
    opened(&mut app);
    assert_eq!(app.path, Some(three.path.clone()));
    app.surface_edit("undo");
    assert_eq!((app.path.clone(), groups(&app)), (Some(two.path.clone()), 2));
    assert!(app.dirty(), "its unsaved changes too");

    // An edit in the new project is undone first; then nothing goes back.
    app.load_item(&three, None).unwrap();
    let then = app.confirm.take().unwrap();
    app.proceed(&ctx, then);
    opened(&mut app);
    app.doc.as_ref().unwrap().borrow_mut().add_group().unwrap();
    app.run_command(&ctx, crate::menu::Command::Undo(1));
    assert_eq!((app.path.clone(), groups(&app)), (Some(three.path.clone()), 3), "the new project's edit");
    // A new project forgets what was replaced.
    app.new_project();
    app.run_command(&ctx, crate::menu::Command::Undo(1));
    assert_eq!(app.path, None);
}

#[test]
fn reveal_target_resolves_files_folders_and_missing_fallbacks() {
    use crate::browser::{RevealTarget, reveal_target};
    let (_tmp, dir) = temp();
    let sample = dir.join("Kick, Hard.wav");
    std::fs::write(&sample, b"x").unwrap();

    // Existing file (even with forward slashes on Windows).
    let with_slashes = PathBuf::from(sample.to_string_lossy().replace('\\', "/"));
    let target = reveal_target(&with_slashes).expect("existing file resolves");
    match target {
        RevealTarget::File(p) => {
            assert!(p.is_absolute());
            assert_eq!(p.file_name().unwrap(), "Kick, Hard.wav");
            #[cfg(windows)]
            {
                let s = p.to_string_lossy();
                assert!(!s.contains('/'), "explorer requires backslashes: {s}");
                assert!(!s.starts_with(r"\\?\"), "explorer rejects verbatim prefix: {s}");
            }
        }
        other => panic!("expected RevealTarget::File, got {other:?}"),
    }

    // Existing folder opens directly.
    assert!(matches!(reveal_target(&dir).expect("existing folder resolves"), RevealTarget::Folder(_)));

    // Missing file inside an existing folder falls back to the folder.
    let missing_in_dir = dir.join("Deleted.wav");
    match reveal_target(&missing_in_dir).expect("missing file falls back to existing parent") {
        RevealTarget::Folder(p) => assert_eq!(p.file_name(), dir.file_name()),
        other => panic!("expected fallback to folder, got {other:?}"),
    }

    // Missing file and parent returns NotFound.
    let gone = dir.join("no-such-folder/missing.wav");
    assert_eq!(reveal_target(&gone).unwrap_err().kind(), std::io::ErrorKind::NotFound);
    assert_eq!(reveal_target(Path::new("")).unwrap_err().kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn reveal_command_targets_platform_file_manager() {
    use crate::browser::{RevealTarget, reveal_command};
    #[cfg(windows)]
    {
        let file = PathBuf::from(r"C:\Samples\Kick, Hard.wav");
        assert_eq!(crate::browser::windows_select_arg(&file), r#"/select,"C:\Samples\Kick, Hard.wav""#);
        let cmd = reveal_command(&RevealTarget::File(file));
        assert_eq!(cmd.get_program(), "explorer.exe");

        let folder = PathBuf::from(r"C:\Samples");
        let cmd = reveal_command(&RevealTarget::Folder(folder.clone()));
        assert_eq!(cmd.get_program(), "explorer.exe");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec![folder.as_os_str()]);
    }
    #[cfg(target_os = "macos")]
    {
        let file = PathBuf::from("/tmp/Kick.wav");
        let cmd = reveal_command(&RevealTarget::File(file.clone()));
        assert_eq!(cmd.get_program(), "open");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec![std::ffi::OsStr::new("-R"), file.as_os_str()]);
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let file = PathBuf::from("/tmp/Kick.wav");
        let cmd = reveal_command(&RevealTarget::File(file));
        assert_eq!(cmd.get_program(), "xdg-open");
        let args: Vec<_> = cmd.get_args().collect();
        assert_eq!(args, vec![std::ffi::OsStr::new("/tmp")]);
    }
}

#[test]
fn library_result_right_click_offers_open_file_location() {
    use egui_kittest::kittest::Queryable;
    let (_tmp, dir) = temp();
    let Some(mut h) = open_browser(&dir) else { return };
    act(&mut h, BrowseAct::Kind(Kind::Loop));
    let heart_rect = h.query_all_by_label("Add to Favorites").next().expect("a result row's heart").rect();
    let row_pos = egui::pos2(heart_rect.max.x + 40.0, heart_rect.center().y);
    h.event(egui::Event::PointerMoved(row_pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: row_pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        });
    }
    h.run_steps(2);
    let open_btn = h.query_by_label("Open File Location").expect("context menu offers Open File Location");
    open_btn.click();
    h.run_steps(2);
    // The fixture path does not exist on disk, so clicking reports the error in status
    // without launching the system file manager.
    assert!(h.state().status.starts_with("can't open file location:"), "expected missing-path status, got {:?}", h.state().status);
}

#[test]
fn files_tab_right_click_offers_open_file_location() {
    use egui_kittest::kittest::Queryable;
    let (_tmp, dir) = temp();
    wav(&dir.join("Hit.wav"), 441);
    let Some(mut h) = open_browser(&dir) else { return };
    act(&mut h, BrowseAct::Tab(crate::browser::Tab::Files));
    act(&mut h, BrowseAct::Folder(dir.clone()));
    act(&mut h, BrowseAct::PinFolder(dir.clone(), true));

    // Pinned folder right-click menu.
    let pin_name = dir.file_name().unwrap().to_string_lossy().into_owned();
    let pin_label = format!("★ {pin_name}");
    let pos = h.query_by_label(&pin_label).expect("pinned folder button").rect().center();
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
    }
    h.run_steps(2);
    assert!(h.query_by_label("Open File Location").is_some(), "FILES pinned folder menu offers Open File Location");

    // Current folder header right-click menu.
    let dir_label = format!("📁 {}", dir.display());
    let dir_pos = h.query_by_label(&dir_label).expect("current folder label").rect().center();
    h.event(egui::Event::PointerMoved(dir_pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: dir_pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        });
    }
    h.run_steps(2);
    assert!(h.query_by_label("Open File Location").is_some(), "FILES header folder menu offers Open File Location");

    // File row right-click menu (directly below the path text box).
    let path_rect = h.query_by_role(egui::accesskit::Role::TextInput).expect("path input").rect();
    let entry_pos = egui::pos2(path_rect.center().x, path_rect.max.y + 14.0);
    h.event(egui::Event::PointerMoved(entry_pos));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: entry_pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Default::default(),
        });
    }
    h.run_steps(2);
    assert!(h.query_by_label("Open File Location").is_some(), "FILES entry menu offers Open File Location");
}

/// The panel's ▶ Prehear asks every frame: the answer is looked up again when the
/// selection changes, and a preview saved for the same item shows within a second.
#[test]
fn prehear_is_looked_up_per_selection_not_per_frame() {
    let (_tmp, dir) = temp();
    let item = |file: &str| deckard_library::Item { kind: Kind::Instrument, path: dir.join(file), name: file.into(), ..Default::default() };
    let mut b = crate::browser::Browser::default();
    b.set_test_items(vec![item("Lead.nksf"), item("Pad.nksf")]);
    std::fs::create_dir_all(dir.join(".previews")).unwrap();
    std::fs::write(dir.join(".previews").join("Pad.nksf.ogg"), b"ogg").unwrap();
    b.selected = Some(0);
    assert!(!b.can_prehear_selected());
    b.selected = Some(1);
    assert!(b.can_prehear_selected(), "a new selection is looked up");
    // Its preview gone, the kept answer stands for now.
    std::fs::remove_file(dir.join(".previews").join("Pad.nksf.ogg")).unwrap();
    assert!(b.can_prehear_selected());
    b.selected = Some(0);
    assert!(!b.can_prehear_selected());
    b.selected = Some(1);
    assert!(!b.can_prehear_selected(), "back to it: looked up again");
}

/// Runs a 50-row list for 200 frames (16 ms apart) with the first row selected, as the
/// browser's lists do; says whether the last frame still asked for another at once.
fn still_repainting_after_a_while(scroll: impl Fn(&mut egui::Ui, egui::Rect)) -> bool {
    let ctx = egui::Context::default();
    let mut immediate = true;
    for pass in 0..200 {
        let input = egui::RawInput {
            time: Some(f64::from(pass) * 0.016),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 300.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            egui::ScrollArea::vertical().id_salt("list").max_height(120.0).show_rows(ui, 20.0, 50, |ui, rows| {
                for i in rows {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(200.0, 20.0), egui::Sense::hover());
                    if i == 0 {
                        scroll(ui, r);
                    }
                }
            });
        });
        immediate = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay == std::time::Duration::ZERO;
        out.textures_delta.clear();
    }
    immediate
}

#[test]
fn a_selection_at_the_top_of_a_list_lets_the_ui_rest() {
    // Centring on the first row every frame never settles: egui repaints at once, forever.
    assert!(still_repainting_after_a_while(|ui, r| ui.scroll_to_rect(r, Some(egui::Align::Center))));
    // Once per selection, it does.
    let id = egui::Id::new("list");
    assert!(!still_repainting_after_a_while(|ui, r| layout::browser::scroll_to_selected(ui, id, 0usize, r)));
}

/// Steps the selection of a 50-row list down a row every 100 ms, as a controller's encoder
/// moves it, four times, with frames 2 ms apart (as the window draws when asked at once,
/// vsync off); how many of the 200 frames asked for another at once.
fn immediate_frames_while_stepping(list: impl Fn() -> egui::ScrollArea, scroll: impl Fn(&mut egui::Ui, usize, egui::Rect)) -> usize {
    let ctx = egui::Context::default();
    let mut immediate = 0;
    for pass in 0..200usize {
        let selected = 3 + pass / 50;
        let input = egui::RawInput {
            time: Some(pass as f64 * 0.002),
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(300.0, 300.0))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            list().id_salt("list").max_height(120.0).show_rows(ui, 20.0, 50, |ui, rows| {
                for i in rows {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(200.0, 20.0), egui::Sense::hover());
                    if i == selected {
                        scroll(ui, selected, r);
                    }
                }
            });
        });
        immediate += usize::from(out.viewport_output[&egui::ViewportId::ROOT].repaint_delay == std::time::Duration::ZERO);
        out.textures_delta.clear();
    }
    immediate
}

#[test]
fn stepping_through_a_list_doesnt_keep_the_ui_drawing() {
    // A glide to each new selection, in a list whose scroll bar fades in and out: the
    // window draws as fast as it can nearly all the time while stepping.
    let last = std::cell::Cell::new(usize::MAX);
    let glide = immediate_frames_while_stepping(egui::ScrollArea::vertical, |ui, selected, r| {
        if last.replace(selected) != selected {
            ui.scroll_to_rect(r, Some(egui::Align::Center));
        }
    });
    assert!(glide >= 150, "gliding: {glide} of 200 frames");
    let id = egui::Id::new("list");
    let jump = immediate_frames_while_stepping(layout::browser::selection_list, |ui, selected, r| {
        layout::browser::scroll_to_selected(ui, id, selected, r)
    });
    assert!(jump <= 16, "the browser's way: {jump} of 200 frames, a few a step");
}

#[test]
fn browser_bank_filters_sync_with_controller_and_quick_browse() {
    use deckard_library::{Item, Library, Query};
    use deckard_lua_host::state::BrowseCall;

    let (_tmp, dir) = temp();
    let path = dir.join("index");
    let mut lib = Library::new(None, &path).unwrap();
    for (name, bank) in
        [("Bass", vec!["", "Expansion", "Basses"]), ("Lead", vec!["Massive", "Expansion", "Leads"]), ("Keys", vec!["Massive", "Factory"])]
    {
        lib.add_entry(Item {
            kind: Kind::Instrument,
            path: dir.join(if name == "Lead" { "Saved Lead.nmsv".into() } else { format!("{name}.nmsv") }),
            name: name.into(),
            product: Some("Massive".into()),
            bank: bank.into_iter().map(str::to_owned).collect(),
            ..Default::default()
        });
    }
    lib.add_entry(Item {
        kind: Kind::Instrument,
        path: dir.join("User preset.nksf"),
        name: "Saved Lead".into(),
        product: Some("Another synth".into()),
        user: true,
        ..Default::default()
    });
    drop(lib);
    let mut app = App::default();
    app.browser.start(None, path, vec![]);
    app.browse(BrowseAct::Kind(Kind::Instrument));
    app.browser.wait();
    app.browse(BrowseAct::Product(Some("Massive".into())));
    app.browser.wait();
    assert_eq!(app.browser.view().banks[0].0, ["Expansion", "Factory"]);
    let bass = app.browser.results.items.iter().find(|i| i.name == "Bass").unwrap().clone();

    let from_knob = app.browser.from_controller(BrowseCall::Bank(0, Some(0))).unwrap();
    app.browse(from_knob);
    app.browser.wait();
    assert_eq!(app.browser.view().banks[1].0, ["Basses", "Leads"]);
    app.browse(BrowseAct::Bank(1, Some("Leads".into())));
    app.browser.wait();
    assert_eq!(app.browser.view().banks[1].1, Some(1));
    assert_eq!(app.browser.results.items[0].name, "Lead");

    let item = app.browser.results.items[0].clone();
    let old_search = Query { bank: item.bank.clone(), browser_bank: vec![], ..app.browser.query.clone() };
    app.browser.searches.remember(&item, &old_search);
    app.browse(BrowseAct::User(true));
    assert!(app.browser.query.browser_bank.is_empty());
    app.browser.wait();
    app.browser.locate_item(Kind::Instrument, "Lead".into());
    app.browser.wait();
    assert_eq!(app.browser.query.browser_bank, ["Expansion", "Leads"]);
    assert_eq!(app.browser.selected_item().unwrap().name, "Lead");

    let compact = Query { bank: vec!["Expansion".into(), "Basses".into()], ..old_search.clone() };
    app.browser.searches.remember(&bass, &compact);
    app.browser.locate_item(Kind::Instrument, "Bass".into());
    app.browser.wait();
    assert_eq!(app.browser.query.browser_bank, ["Expansion", "Basses"]);

    app.browse(BrowseAct::Bank(0, Some("Factory".into())));
    app.browser.wait();
    assert_eq!(app.browser.query.browser_bank, ["Factory"]);
    assert_eq!(app.browser.results.items[0].name, "Keys");
    app.browse(BrowseAct::Kind(Kind::Group));
    assert!(app.browser.query.browser_bank.is_empty());
    // An old search used the install owner's name. Quick Browse starts with
    // Sound for plug-ins and must still look in the remembered Instrument kind.
    let obsolete = Query { product: Some("Expansion".into()), ..old_search };
    app.browser.searches.remember(&item, &obsolete);
    app.browse(BrowseAct::User(true));
    app.browser.wait();
    app.browser.locate_item(Kind::Sound, "Saved Lead".into());
    app.browser.wait();
    assert_eq!(app.browser.query.kind, Kind::Instrument);
    assert!(!app.browser.query.user);
    assert_eq!(app.browser.query.product.as_deref(), Some("Massive"));
    assert_eq!(app.browser.query.browser_bank, ["Expansion", "Leads"]);
}

impl crate::browser::Browser {
    pub(crate) fn set_test_items(&mut self, items: Vec<deckard_library::Item>) {
        self.results = deckard_library::BrowserResults { items: items.into(), ..Default::default() }.into();
    }
}

#[test]
fn factory_snapshot_without_matching_preview_never_plays_a_container_preview() {
    let dir = tempfile::tempdir().unwrap();
    let preview = dir.path().join(".previews");
    std::fs::create_dir(&preview).unwrap();
    std::fs::write(preview.join("Prism.rkplr.ogg"), b"generic preview").unwrap();
    let item = deckard_library::Item {
        kind: deckard_library::Kind::Instrument,
        path: dir.path().join("Prism.rkplr"),
        uuid: Some("31313131-3131-3131-3131-313131313131".into()),
        ..Default::default()
    };
    assert!(crate::browser::prehear_file_with_nbpl(&item, None).is_none());
}

/// On the MK3 Browse page, when a fresh list has `browser.selected == None` the screen
/// already highlights row 0 (`BrowserView::focus == 0`), so the very first clockwise
/// 4-D wheel click must advance immediately to row 1 (not stall on row 0).
#[test]
fn browse_first_4d_wheel_click_advances_from_shown_first_result() {
    use deckard_library::{Item, Kind};
    use deckard_mk3::Event;

    let mut app = App::default();
    app.new_project();
    app.browser.open = true;
    app.browser.query.kind = Kind::Instrument;
    app.browser
        .set_test_items((1..=10).map(|i| Item { name: format!("Preset {i:02}"), kind: Kind::Instrument, ..Default::default() }).collect());
    app.browser.selected = None;

    let now = std::time::Instant::now();
    let send = |app: &mut App, ev: Event| {
        let view = app.surface_view();
        let acts = app.surface.event(&ev, &view, now);
        for a in acts {
            app.surface_act(a);
        }
    };

    send(&mut app, Event::Button("BUTTON_BROWSE", true));
    send(&mut app, Event::Button("BUTTON_BROWSE", false));
    assert_eq!(app.surface.page(), "browse");
    assert_eq!(app.browser.view().focus, 0, "first result is already shown focused");

    // First clockwise click moves from row 0 -> row 1 right away.
    send(&mut app, Event::Wheel(1));
    assert_eq!(app.browser.selected, Some(1));
    assert_eq!(app.browser.view().focus, 1);

    // Second clockwise click moves to row 2; counter-clockwise returns to row 1.
    send(&mut app, Event::Wheel(1));
    assert_eq!(app.browser.selected, Some(2));
    send(&mut app, Event::Wheel(-1));
    assert_eq!(app.browser.selected, Some(1));

    // After another query leaves `selected = None`, SHIFT + wheel (+7) jumps straight to row 7.
    app.browser.selected = None;
    send(&mut app, Event::Button("BUTTON_SHIFT", true));
    send(&mut app, Event::Wheel(1));
    send(&mut app, Event::Button("BUTTON_SHIFT", false));
    assert_eq!(app.browser.selected, Some(7));
}
