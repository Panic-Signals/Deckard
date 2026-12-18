use super::desk::Library;
use super::places::Places;
use super::plan::Stamp;
use super::*;
use crate::App;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;

/// The window with a card chosen and looked at: `DECKARD_RENDER_DIR=… cargo test … render_maschine_plus_window -- --ignored`.
#[test]
#[ignore]
fn render_maschine_plus_window() {
    let Some(dir) = std::env::var_os("DECKARD_RENDER_DIR").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.new_project();
    let song = PathBuf::from("/Users/a/Maschine 3/Projects/Night Drive.mxprj");
    app.plus = Plus {
        open: true,
        store: Some(store::Store {
            units: vec![store::Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "t".into() }],
            libraries: vec!["Maschine 2 Factory Library".into()],
            sample_folders: vec!["/Volumes/music/Single Cycle Waves".into()],
            kinds: vec!["groups".into(), "sounds".into(), "samples".into()],
            pictures: true,
            projects: vec![song.clone()],
            ..Default::default()
        }),
        target: Some(Target::Wifi(store::Unit {
            name: "DECKARD on deckard-plus".into(),
            address: "192.168.1.81".into(),
            token: "t".into(),
        })),
        look: Some(Look {
            libraries: vec![
                Library { name: "Deep Matter".into(), path: "/Users/Shared/Deep Matter".into(), size: 12_400_000_000 },
                Library { name: "Maschine 2 Factory Library".into(), path: "/Users/Shared/M2".into(), size: 7_900_000_000 },
            ],
            plugins: vec![PathBuf::from("/Users/a/Linux plug-ins/Surge XT.vst3")],
            projects: vec![
                (song.clone(), Stamp { size: 412_000, modified: 1 }),
                ("/Users/a/Beats/Sketch.mxprj".into(), Stamp { size: 90_000, modified: 1 }),
            ],
            survey: Ok(job::Survey {
                coming_back: vec!["Native Instruments/Maschine 3/Projects/Jam 12-18.mxprj".into()],
                needs: [(song.clone(), vec!["Deep Matter".to_string()])].into(),
                samples: [(song, (6, vec!["/Volumes/old/kick.wav".to_string()]))].into(),
                sample_folders: vec![("/Volumes/music/Single Cycle Waves".into(), 4300, 41_000_000)],
                kinds: vec![
                    (desk::Kind::Groups, 29, 410_000_000),
                    (desk::Kind::Sounds, 49, 120_000_000),
                    (desk::Kind::Samples, 64, 1_600_000_000),
                    (desk::Kind::Recordings, 67, 266_000_000),
                    (desk::Kind::Exports, 29, 123_000_000),
                    (desk::Kind::Presets, 6, 90_000),
                    (desk::Kind::Other, 2, 4_000),
                ],
                pictures: 121_000_000,
                space: (41_000_000_000, 63_800_000_000),
                places: Places {
                    stick: Some((94_000_000_000, 99_000_000_000)),
                    on_card: vec!["Maschine 2 Factory Library".into()],
                    ..Default::default()
                },
                open: Some("Native Instruments/Maschine 3/Projects/Jam 12-18.mxprj".into()),
            }),
        }),
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1366.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    crate::layout::style(&h.ctx);
    h.run_steps(4);
    h.render().unwrap().save(dir.join("maschine-plus.png")).unwrap();
}

/// With more projects than fit, Sync stays in sight: below the list, not scrolled away
/// above it.
#[test]
fn sync_stays_in_sight_below_a_long_list() {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.new_project();
    let unit = store::Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "t".into() };
    let projects: Vec<(PathBuf, Stamp)> = (0..60)
        .map(|i| (PathBuf::from(format!("/Users/a/Maschine 3/Projects/Song {i}.mxprj")), Stamp { size: 1000, modified: 1 }))
        .collect();
    app.plus = Plus {
        open: true,
        store: Some(store::Store { units: vec![unit.clone()], ..Default::default() }),
        target: Some(Target::Wifi(unit)),
        look: Some(Look {
            libraries: Vec::new(),
            plugins: Vec::new(),
            projects,
            survey: Ok(job::Survey { space: (41_000_000_000, 63_800_000_000), ..Default::default() }),
        }),
        ..Default::default()
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(1366.0, 900.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(4);
    let sync = h.get_by_label("Sync now").rect();
    let projects = h.get_by_label("Projects (0 of 60 ticked)").rect();
    assert!(sync.top() > projects.top(), "Sync {sync:?} is above the projects {projects:?}");
    assert!(sync.bottom() < 900.0, "Sync {sync:?} is off the screen");
}

/// Before the sync knows what it copies there's no "0 of 1 files"; after, the count.
#[test]
fn progress_counts_only_once_it_knows_what_it_copies() {
    assert_eq!(super::window::progress_text(0, 0, 0, 0), None);
    assert_eq!(super::window::progress_text(3, 120, 1_200_000_000, 4_000_000_000).as_deref(), Some("3 of 120 files, 1.2 GB of 4.0 GB"));
}

/// What's ticked is sized before a sync, without what the Maschine+ has; and a sync that
/// was refused says why, also once the lists are looked at again.
#[test]
fn a_sync_too_large_says_so_and_goes_on_saying_it() {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.new_project();
    let unit = store::Unit { name: "DECKARD on deckard-plus".into(), address: "192.168.1.81".into(), token: "t".into() };
    let library = |name: &str, size| desk::Library { name: name.into(), path: PathBuf::new(), size };
    let names = ["Utopia Library", "Monark", "Molten Veil Library"];
    let look = || Look {
        libraries: vec![library(names[0], 73_000_000_000), library(names[1], 5), library(names[2], 7)],
        plugins: Vec::new(),
        projects: Vec::new(),
        survey: Ok(job::Survey {
            space: (60_000_000_000, 63_800_000_000),
            places: Places { on_card: vec!["Molten Veil".into()], ..Default::default() },
            ..Default::default()
        }),
    };
    let s = store::Store { units: vec![unit.clone()], libraries: names.map(String::from).to_vec(), ..Default::default() };
    let l = look();
    assert_eq!(super::window::ticked(&l, l.survey.as_ref().unwrap(), &s), (0, 73_000_000_000), "less what's there");
    let mut l = look();
    l.survey.as_mut().unwrap().places.stick = Some((94_000_000_000, 99_000_000_000));
    assert_eq!(super::window::ticked(&l, l.survey.as_ref().unwrap(), &s), (73_000_000_000, 0), "to the stick");
    let (tx, rx) = std::sync::mpsc::channel();
    app.plus =
        Plus { open: true, store: Some(s), target: Some(Target::Wifi(unit)), look: Some(look()), pending: vec![rx], ..Default::default() };
    let refused = "Nothing was copied: too large";
    // The answer, then the look that follows it, as they'd come (the sync's own look
    // would ask the Maschine+: let go of).
    tx.send(super::Answer::Synced(job::Outcome { errors: vec![refused.into()], ..Default::default() })).unwrap();
    app.plus_poll();
    let (tx, rx) = std::sync::mpsc::channel();
    app.plus.pending = vec![rx];
    tx.send(super::Answer::Looked(Box::new(look()))).unwrap();
    app.plus_poll();
    let mut h = Harness::builder().with_size(egui::vec2(1366.0, 900.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(4);
    h.get_by_label(refused);
    h.get_by_label_contains("more than is free");
}
