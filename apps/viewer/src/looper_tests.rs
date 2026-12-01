//! The Looper in the app: its requests, and its loop kept beside the project.

use crate::App;
use deckard_plugins::looper::{CLASS, START, STOP};
use deckard_plugins::native::LooperState;
use deckard_plugins::{Shared, Slot, Transport};
use eframe::egui;

const SLOT: Slot = Slot::Sound { group: 0, sound: 0 };

/// An app with a new project and a Looper (at 48 kHz) on its first sound's slot.
fn app() -> (App, Shared) {
    let mut app = App::default();
    app.new_project();
    let id = deckard_plugins::state::PluginId::parse(&CLASS.plugin_id(), CLASS.name).unwrap();
    let plugin = deckard_plugins::Plugin::native(&CLASS, id, CLASS.name, 48_000.0);
    let shared = app.samples.plugins.insert(SLOT, plugin);
    (app, shared)
}

/// The audio thread's part: `frames` more of `level` on the Looper's input, the song stopped.
fn run(p: &Shared, frames: usize, level: f32) {
    let t = Transport { tempo: 120.0, playing: false, quarters: 0.0, numerator: 4, denominator: 4 };
    let block = [level; 256];
    let mut g = p.lock().unwrap();
    for _ in 0..frames / 256 {
        g.input(&block, &block);
        g.process(256, &t);
    }
}

fn press(p: &Shared, id: u32) {
    let mut g = p.lock().unwrap();
    g.set_param(id, 1.0);
    g.set_param(id, 0.0);
}

/// A loop of `seconds` of 0.25 in the Looper.
fn record(p: &Shared, seconds: usize) {
    press(p, START);
    run(p, seconds * 48_000 + 256, 0.25);
    press(p, STOP);
    run(p, 256, 0.0);
}

fn wavs(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> =
        std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect()).unwrap_or_default();
    names.sort();
    names
}

#[test]
fn a_loopers_tempo_becomes_the_projects() {
    let (mut app, p) = app();
    // Thirteen seconds: eight bars at about 147.7.
    record(&p, 13);
    app.poll_loopers(&egui::Context::default());
    let tempo = crate::project_of_app(&app).tempo;
    assert!((tempo - 147.69).abs() < 0.05, "{tempo}");
    assert!(p.lock().unwrap().take_request().is_none(), "its requests were taken");
}

#[test]
fn saving_writes_a_changed_loop_beside_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("Song.mxprj");
    let (mut app, p) = app();
    record(&p, 2);
    assert_eq!(app.store_loops(Some(&project)), "");
    let dir = tmp.path().join("Recordings");
    let names = wavs(&dir);
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].starts_with("Loop ") && names[0].ends_with(".wav"), "{names:?}");
    assert_eq!(p.lock().unwrap().loop_file(), names[0], "the Looper's state names its file");
    let written = deckard_engine::sample::Sample::load(&dir.join(&names[0])).unwrap();
    assert_eq!(written.rate, 48_000);
    let mut frames = vec![[0f32; 2]; written.frames.len() + 16];
    let n = p.lock().unwrap().loop_copy(0, &mut frames);
    assert_eq!(n, written.frames.len());
    assert_eq!(&frames[..n], &written.frames[..], "the file holds the loop, sample for sample");

    // Nothing changed: nothing is written.
    assert_eq!(app.store_loops(Some(&project)), "");
    assert_eq!(wavs(&dir), names);

    // A project saved elsewhere takes the loop's file with it, under its name.
    let other = tempfile::tempdir().unwrap();
    app.path = Some(project.clone());
    assert_eq!(app.store_loops(Some(&other.path().join("Copy.mxprj"))), "");
    assert_eq!(wavs(&other.path().join("Recordings")), names);

    // A new loop goes to a new file; the old one is left (a backup may name it).
    press(&p, deckard_plugins::looper::CLEAR);
    run(&p, 256, 0.0);
    record(&p, 1);
    assert_eq!(app.store_loops(Some(&project)), "");
    let after = wavs(&dir);
    assert_eq!(after.len(), 2, "{after:?}");
    assert!(after.contains(&p.lock().unwrap().loop_file()) && p.lock().unwrap().loop_file() != names[0]);
}

#[test]
fn a_looper_gets_its_loop_from_its_file() {
    let tmp = tempfile::tempdir().unwrap();
    let project = tmp.path().join("Song.mxprj");
    let (mut app, p) = app();
    record(&p, 2);
    // (Its requests aren't this test's: the song stays stopped.)
    while p.lock().unwrap().take_request().is_some() {}
    app.store_loops(Some(&project));
    app.path = Some(project);
    let chunk = p.lock().unwrap().save_chunk();
    let name = p.lock().unwrap().loop_file();

    // The project opened again: a new instance from the saved state.
    let again = app.samples.plugins.instance(Slot::Master { slot: 0 }, &CLASS.plugin_id(), CLASS.name, &chunk, 48_000.0).unwrap();
    assert_eq!(again.lock().unwrap().looper().unwrap().state, LooperState::Empty);
    let ctx = egui::Context::default();
    app.poll_loopers(&ctx);
    let v = again.lock().unwrap().looper().unwrap();
    assert_eq!((v.state, v.bars, v.filed), (LooperState::Loaded, 1, true));
    let (mut a, mut b) = (vec![[0f32; 2]; 96_000], vec![[0f32; 2]; 96_000]);
    assert_eq!(again.lock().unwrap().loop_copy(0, &mut a), p.lock().unwrap().loop_copy(0, &mut b));
    assert_eq!(a, b);

    // Its file gone: the Looper stays empty, and the status says which file.
    std::fs::remove_file(tmp.path().join("Recordings").join(&name)).unwrap();
    let lost = app.samples.plugins.instance(Slot::Master { slot: 1 }, &CLASS.plugin_id(), CLASS.name, &chunk, 48_000.0).unwrap();
    app.poll_loopers(&ctx);
    assert_eq!(lost.lock().unwrap().looper().unwrap().state, LooperState::Empty);
    assert!(app.status.contains(&name), "{}", app.status);
    // (Said once, not every frame.)
    app.status.clear();
    app.poll_loopers(&ctx);
    assert_eq!(app.status, "");
}
