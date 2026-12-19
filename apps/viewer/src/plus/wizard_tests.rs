use super::desk::{Library, Shelf};
use super::job::{Outcome, Totals};
use super::places::Places;
use super::plan::Stamp;
use super::wizard::{Finished, Step, Wizard, how_long, progress_text, ticked, wanted};
use super::*;
use crate::App;
use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

fn unit() -> store::Unit {
    store::Unit { name: "DECKARD on deckard-plus".into(), address: "192.0.2.1".into(), token: "t".into() }
}

fn library(name: &str, size: u64, shelf: Shelf) -> Library {
    Library { name: name.into(), size, shelf, ..Default::default() }
}

const SONG: &str = "/Users/a/Maschine 3/Projects/Night Drive.mxprj";

/// A computer and a Maschine+ with a stick, as they might be.
fn look() -> Look {
    let project = |name: &str, size| (PathBuf::from(format!("/Users/a/Maschine 3/Projects/{name}.mxprj")), Stamp { size, modified: 1 });
    let mut libraries = vec![
        library("Deep Matter Library", 1_400_000_000, Shelf::Maschine),
        library("Elastic Thump Library", 1_100_000_000, Shelf::Maschine),
        library("Halcyon Sky Library", 900_000_000, Shelf::Maschine),
        library("Lilac Glare Library", 1_000_000_000, Shelf::Maschine),
        library("Maschine 2 Library", 7_900_000_000, Shelf::Maschine),
        library("Molten Veil Library", 800_000_000, Shelf::Maschine),
        library("Velvet Lounge Library", 1_200_000_000, Shelf::Maschine),
        library("Utopia Library", 73_000_000_000, Shelf::Kontakt),
        library("Nacht Library", 600_000_000, Shelf::Kontakt),
        library("Monark", 30_000_000, Shelf::Reaktor),
        library("Super 8", 50_000_000, Shelf::Reaktor),
        library("Nocturnal State Library", 20_000_000, Shelf::Massive),
        library("Moebius Library", 40_000_000, Shelf::None),
    ];
    for l in &mut libraries {
        l.path = PathBuf::from("/Users/Shared").join(&l.name);
    }
    Look {
        libraries,
        plugins: vec![PathBuf::from("/Users/a/Linux plug-ins/Surge XT.vst3")],
        projects: vec![project("Night Drive", 412_000), project("Rest In Power", 900_000), project("ambient drones", 210_000)],
        survey: Ok(job::Survey {
            coming_back: vec!["Native Instruments/Maschine 3/Projects/Jam 12-18.mxprj".into()],
            needs: [(SONG.into(), vec!["Deep Matter Library".to_string()])].into(),
            samples: [
                (SONG.into(), (6, Vec::new())),
                ("/Users/a/Maschine 3/Projects/Rest In Power.mxprj".into(), (0, vec!["/Volumes/old/kick.wav".to_string()])),
            ]
            .into(),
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
            places: Places { stick: Some((88_000_000_000, 99_000_000_000)), on_card: vec!["Molten Veil".into()], ..Default::default() },
            open: Some("Native Instruments/Maschine 3/Projects/Jam 12-18.mxprj".into()),
        }),
    }
}

/// The app with the sync window open at `step`, with things chosen.
fn app(step: Step) -> App {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.new_project();
    app.plus = Plus {
        open: true,
        store: Some(store::Store {
            units: vec![unit()],
            libraries: vec!["Elastic Thump Library".into(), "Nacht Library".into(), "Super 8".into()],
            sample_folders: vec!["/Volumes/music/Single Cycle Waves".into()],
            kinds: vec!["groups".into(), "sounds".into(), "samples".into()],
            pictures: true,
            projects: vec![SONG.into(), "/Users/a/Maschine 3/Projects/Rest In Power.mxprj".into()],
            ..Default::default()
        }),
        target: Some(Target::Wifi(unit())),
        look: Some(look()),
        wizard: Wizard { step, ..Default::default() },
        ..Default::default()
    };
    app
}

fn harness<'a>(app: App) -> Harness<'a, App> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1366.0, 860.0))
        .with_pixels_per_point(2.0)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    crate::layout::style(&h.ctx);
    h.run_steps(4);
    h
}

/// A question to the Maschine+ that isn't answered.
fn quiet(app: &mut App) -> std::sync::mpsc::Sender<Answer> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.plus.pending = vec![rx];
    tx
}

/// Every step: `DECKARD_RENDER_DIR=… cargo test … render_sync_wizard -- --ignored`.
#[test]
#[ignore]
fn render_sync_wizard() {
    let Some(dir) = std::env::var_os("DECKARD_RENDER_DIR").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    for step in Step::PATH.into_iter().chain([Step::Syncing, Step::Done]) {
        let mut app = app(step);
        let _tx = quiet(&mut app);
        match step {
            Step::Review => {
                let totals = Totals { send: 4821, back: 1, bytes: 5_300_000_000, refused: None };
                app.plus.wizard.check = Some(super::wizard::Check { progress: Default::default(), totals: Some(Ok(totals)) });
            }
            Step::Syncing => {
                let p = job::Progress::default();
                p.files_total.store(4822, Ordering::Relaxed);
                p.files_done.store(2210, Ordering::Relaxed);
                p.bytes_total.store(5_300_000_000, Ordering::Relaxed);
                p.tally.bytes.store(2_290_000_000, Ordering::Relaxed);
                *p.now.lock().unwrap() = "Sending Kick Elastic 12.wav".into();
                app.plus.running = Some(Arc::new(p));
            }
            Step::Done => {
                app.plus.wizard.finished = Some(Finished { copied: 4822, bytes: 5_300_000_000, ..Default::default() });
            }
            _ => {}
        }
        let mut h = harness(app);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        h.run_steps(3);
        h.render().unwrap().save(dir.join(format!("sync-{}.png", step.label()))).unwrap();
    }
}

/// The header's button opens the window, at Connect.
#[test]
fn the_header_opens_the_sync() {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.new_project();
    app.plus.store = Some(store::Store::default());
    let mut h = harness(app);
    h.get_by_label("Sync with Maschine+").click();
    h.run_steps(3);
    assert!(h.state().plus.open);
    h.get_by_label("Connect your Maschine+");
}

/// Next and Back go through the steps in order; a step along the top can be clicked.
#[test]
fn the_steps_follow_each_other() {
    let mut a = app(Step::Connect);
    let _tx = quiet(&mut a);
    let mut h = harness(a);
    for want in [Step::Projects, Step::Samples, Step::Libraries, Step::Plugins] {
        h.get_by_label("Next").click();
        h.run_steps(3);
        assert_eq!(h.state().plus.wizard.step, want);
    }
    h.get_by_label("Back").click();
    h.run_steps(3);
    assert_eq!(h.state().plus.wizard.step, Step::Libraries);
    h.get_by_label("Step 2: Projects").click();
    h.run_steps(3);
    assert_eq!(h.state().plus.wizard.step, Step::Projects);
}

/// Until the Maschine+ is connected there's no going on.
#[test]
fn nothing_goes_on_before_it_is_connected() {
    let mut a = app(Step::Connect);
    a.plus.look = None;
    a.plus.target = None;
    a.plus.store().units.clear();
    let _tx = quiet(&mut a);
    let mut h = harness(a);
    h.get_by_label("Step 4: Libraries").click();
    h.get_by_label("Next").click();
    h.run_steps(3);
    assert_eq!(h.state().plus.wizard.step, Step::Connect);
}

/// A click on a row or a tile ticks it, and again unticks it.
#[test]
fn clicks_tick_projects_and_libraries() {
    let mut a = app(Step::Projects);
    let _tx = quiet(&mut a);
    let mut h = harness(a);
    h.get_by_label("ambient drones").click();
    h.run_steps(3);
    assert_eq!(h.state_mut().plus.store().projects.len(), 3);
    h.get_by_label("Night Drive").click();
    h.run_steps(3);
    assert!(!h.state_mut().plus.store().projects.contains(&PathBuf::from(SONG)));
    h.state_mut().plus.wizard.step = Step::Libraries;
    h.run_steps(3);
    h.get_by_label("Halcyon Sky").click();
    h.run_steps(3);
    assert!(h.state_mut().plus.store().libraries.contains(&"Halcyon Sky Library".to_string()));
    assert!(h.query_by_label("Moebius").is_none(), "what can't play there has no tile");
}

/// With more projects than fit, the way on stays in sight.
#[test]
fn next_stays_in_sight_below_a_long_list() {
    let mut a = app(Step::Projects);
    a.plus.look.as_mut().unwrap().projects =
        (0..60).map(|i| (PathBuf::from(format!("/Projects/Song {i}.mxprj")), Stamp { size: 1000, modified: 1 })).collect();
    let _tx = quiet(&mut a);
    let h = harness(a);
    assert!(h.get_by_label("Next").rect().bottom() < 860.0);
}

/// Found for the first time, it starts with the projects, the person's own things ticked;
/// with choices from before, with the Review.
#[test]
fn a_first_sync_starts_at_the_beginning_and_a_later_one_at_the_review() {
    let mut a = app(Step::Connect);
    a.plus.store = Some(store::Store { units: vec![unit()], ..Default::default() });
    a.plus_looked();
    assert_eq!(a.plus.wizard.step, Step::Projects);
    assert_eq!(a.plus.store().projects.len(), 3);
    let mut a = app(Step::Connect);
    a.plus_looked();
    assert_eq!(a.plus.wizard.step, Step::Review);
    assert!(a.plus.wizard.check.as_ref().is_some_and(|c| c.totals.is_none()), "working out what goes");
}

/// The Review says what doesn't fit before anything is started, and doesn't start it.
#[test]
fn a_sync_too_large_is_refused_at_the_review() {
    let mut a = app(Step::Review);
    let _tx = quiet(&mut a);
    let refused = "what's ticked needs 99 GB on the SD card";
    let totals = Totals { refused: Some(refused.into()), ..Default::default() };
    a.plus.wizard.check = Some(super::wizard::Check { progress: Default::default(), totals: Some(Ok(totals)) });
    let mut h = harness(a);
    h.get_by_label_contains("needs 99 GB on the SD card");
    h.get_by_label("Start sync").click();
    h.run_steps(3);
    assert_eq!(h.state().plus.wizard.step, Step::Review);
    assert!(h.state().plus.running.is_none());
}

/// How a sync went is shown until it's seen, also one that ended with the window closed.
#[test]
fn a_sync_that_failed_says_so_until_it_is_seen() {
    let mut a = app(Step::Syncing);
    a.plus.open = false;
    a.plus.running = Some(Default::default());
    let tx = quiet(&mut a);
    tx.send(Answer::Synced(Outcome { errors: vec!["Nothing was copied: too large".into()], ..Default::default() })).unwrap();
    let mut h = harness(a);
    assert!(h.state().plus.running.is_none(), "taken with the window closed");
    h.state_mut().plus.open = true;
    h.run_steps(3);
    h.get_by_label("The sync didn't work");
    h.get_by_label("Nothing was copied: too large");
    h.get_by_label("Done").click();
    h.run_steps(3);
    assert!(!h.state().plus.open);
    assert_eq!(h.state().plus.wizard.step, Step::Connect);
}

/// A check that was overtaken by another choice isn't taken for the new one's.
#[test]
fn only_the_latest_check_counts() {
    let mut a = app(Step::Review);
    let (old, new) = (Arc::new(job::Progress::default()), Arc::new(job::Progress::default()));
    a.plus.wizard.check = Some(super::wizard::Check { progress: new.clone(), totals: None });
    let tx = quiet(&mut a);
    tx.send(Answer::Checked(old, Ok(Totals { send: 1, ..Default::default() }))).unwrap();
    a.plus_poll();
    assert!(a.plus.wizard.check.as_ref().unwrap().totals.is_none());
    let tx = quiet(&mut a);
    tx.send(Answer::Checked(new, Ok(Totals { send: 2, ..Default::default() }))).unwrap();
    a.plus_poll();
    assert_eq!(a.plus.wizard.check.as_ref().unwrap().totals.as_ref().unwrap().as_ref().unwrap().send, 2);
}

/// Before the sync knows what it copies there's no "0 of 1 files"; after, the count.
#[test]
fn progress_counts_only_once_it_knows_what_it_copies() {
    assert_eq!(progress_text(0, 0, 0, 0), None);
    assert_eq!(progress_text(3, 120, 1_200_000_000, 4_000_000_000).as_deref(), Some("3 of 120 files, 1.2 GB of 4.0 GB"));
}

#[test]
fn times_are_said_as_people_do() {
    assert_eq!(how_long(1_000, 3_000_000), "about a minute");
    assert_eq!(how_long(3_000_000 * 60 * 12, 3_000_000), "about 12 minutes");
    assert_eq!(how_long(3_000_000 * 3600, 3_000_000), "about 1 hour");
    assert_eq!(how_long(3_000_000 * 60 * 125, 3_000_000), "about 2 hours 10 minutes");
    assert_eq!(how_long(10, 0), "about a minute");
}

/// What's ticked is sized by where it goes, without what the Maschine+ has or can't play.
#[test]
fn what_is_ticked_is_sized_by_where_it_goes() {
    let names = ["Utopia Library", "Monark", "Molten Veil Library", "Moebius Library"];
    let s = store::Store { libraries: names.map(String::from).to_vec(), ..Default::default() };
    let mut l = look();
    assert_eq!(ticked(&l, l.survey.as_ref().unwrap(), &s), (73_000_000_000, 0), "to the stick");
    l.survey.as_mut().unwrap().places.stick = None;
    assert_eq!(ticked(&l, l.survey.as_ref().unwrap(), &s), (0, 73_000_000_000), "to the card");
}

/// A library a chosen project uses is offered until it's chosen.
#[test]
fn a_library_a_project_uses_is_offered() {
    let l = look();
    let survey = l.survey.as_ref().unwrap();
    let mut s = store::Store { projects: vec![SONG.into()], ..Default::default() };
    assert_eq!(wanted(&l, survey, &s), [("Deep Matter Library".to_string(), 1_400_000_000)]);
    s.libraries.push("Deep Matter Library".into());
    assert!(wanted(&l, survey, &s).is_empty());
    s = store::Store::default();
    assert!(wanted(&l, survey, &s).is_empty(), "for a project that stays");
}

#[test]
fn the_review_sums_up_the_choices() {
    let mut a = app(Step::Review);
    let l = look();
    let lines = super::steps::review_lines(&l, l.survey.as_ref().unwrap(), a.plus.store());
    assert_eq!(
        lines,
        [
            "Projects: 2 of 3",
            "Sounds: Groups, Sounds",
            "Samples: Samples, 1 folder of yours",
            "Libraries: 3 libraries",
            "Linux plug-ins: 0 plug-ins"
        ]
    );
}

/// A cover is the middle of a wide banner, in the tile's shape.
#[test]
fn a_cover_is_the_middle_of_the_banner() {
    let mut banner = image::RgbaImage::from_pixel(1280, 212, image::Rgba([255, 0, 0, 255]));
    for x in 440..840 {
        for y in 0..212 {
            banner.put_pixel(x, y, image::Rgba([0, 255, 0, 255]));
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    banner.write_to(&mut bytes, image::ImageFormat::WebP).unwrap();
    let c = super::covers::cover(bytes.get_ref()).unwrap();
    assert_eq!(c.size, [440, 176]);
    assert_eq!(c.pixels[88 * 440 + 220], egui::Color32::from_rgb(0, 255, 0));
    assert!(super::covers::cover(b"not a picture").is_none());
}
