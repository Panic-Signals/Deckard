use crate::App;
use crate::boot::Outcome;
use crate::project_loading::{MIN_SHOWN, opening, paint, place};
use eframe::egui;
use std::time::{Duration, Instant};

/// A project file on disk to open.
fn project_file(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, deckard_doc::Document::new_project().unwrap().to_bytes().unwrap()).unwrap();
    path
}

fn app_with_a_project() -> App {
    let mut app = App::default();
    app.new_project();
    app
}

/// The reason for it: the line is on screen before the slow work starts.
#[test]
fn the_terminal_shows_before_the_project_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = project_file(dir.path(), "Big Song.mxprj");
    let mut app = app_with_a_project();
    let before = app.doc.clone().unwrap();
    app.open_file(path.clone());
    let boot = app.boot.as_ref().expect("opening runs as steps");
    assert!(boot.compact, "in the main window, not the splash");
    assert!(std::rc::Rc::ptr_eq(app.doc.as_ref().unwrap(), &before), "nothing is read yet");
    app.boot_next();
    let boot = app.boot.as_ref().unwrap();
    assert_eq!(boot.log[0].label, "OPENING BIG SONG.MXPRJ");
    assert!(boot.log[0].outcome.is_none(), "drawn as running first");
    assert!(std::rc::Rc::ptr_eq(app.doc.as_ref().unwrap(), &before), "still the old project while its line is drawn");
    app.boot_next();
    assert!(!std::rc::Rc::ptr_eq(app.doc.as_ref().unwrap(), &before), "then it is opened");
    assert_eq!(app.boot.as_ref().unwrap().log[0].outcome, Some(Outcome::Text("Big Song.mxprj".into())));
}

/// What an open did before it ran as steps, it still does.
#[test]
fn an_open_ends_as_it_did_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = project_file(dir.path(), "song.mxprj");
    let mut app = app_with_a_project();
    app.open_file(path.clone());
    app.boot_to_end();
    let boot = app.boot.as_ref().unwrap();
    assert!(boot.finished());
    assert_eq!(boot.progress(), 1.0);
    assert_eq!(boot.log.last().unwrap().label, "READY");
    assert_eq!(app.path.as_deref(), Some(path.as_path()));
    assert!(app.error.is_none());
    assert!(app.replaced.is_some(), "Undo brings the replaced project back");
    assert!(!app.preload_plugins, "the plug-ins loaded in its steps, not again after");
    assert_eq!(app.recent.first(), Some(&path.canonicalize().unwrap()));
}

#[test]
fn a_project_that_wont_open_says_so_in_the_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.mxprj");
    std::fs::write(&path, b"not a project").unwrap();
    let mut app = app_with_a_project();
    app.open_file(path);
    app.boot_to_end();
    assert!(app.error.is_some());
    assert!(matches!(app.boot.as_ref().unwrap().log[0].outcome, Some(Outcome::Err(_))));
}

/// Unsaved changes are asked about first; opening starts once they are dealt with.
#[test]
fn unsaved_changes_are_asked_about_before_it_starts() {
    let dir = tempfile::tempdir().unwrap();
    let path = project_file(dir.path(), "song.mxprj");
    let mut app = app_with_a_project();
    app.doc.as_ref().unwrap().borrow_mut().set_tempo(97.0).unwrap();
    assert!(app.dirty());
    app.open_file(path.clone());
    assert!(app.boot.is_none() && matches!(&app.confirm, Some(crate::Pending::Open(p)) if *p == path));
    let then = app.confirm.take().unwrap();
    app.proceed(&egui::Context::default(), then);
    assert!(app.boot.as_ref().is_some_and(|b| b.compact));
}

/// A small project is up at once: the terminal stays long enough to be read as a screen,
/// and no longer than startup's splash would.
#[test]
fn it_goes_sooner_than_the_startup_splash() {
    let mut boot = opening("song.mxprj".into());
    let now = Instant::now();
    boot.started = now;
    boot.ready_at = Some(now);
    let mut app = App::default();
    app.boot = Some(boot);
    app.boot_to_end();
    let boot = app.boot.as_mut().unwrap();
    boot.ready_at = Some(now);
    assert!(!boot.may_close(now + MIN_SHOWN - Duration::from_millis(1)));
    assert!(boot.may_close(now + MIN_SHOWN + Duration::from_millis(1)));
    assert!(MIN_SHOWN < Duration::from_secs(1));
}

#[test]
fn the_terminal_is_drawn_in_the_middle_of_the_window() {
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0));
    assert_eq!(place(area).center(), area.center());
    let mut app = App::default();
    app.boot = Some(opening("song.mxprj".into()));
    app.boot_next();
    let boot = app.boot.take().unwrap();
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| paint(ui, &boot));
    out.textures_delta.clear();
    assert!(!out.shapes.is_empty(), "the tube, the log and the bar");
}

/// The engine (every sample, and any plug-in not yet loaded) is built in a step of its
/// own after the plug-ins' steps, so the bar has moved before the slow part.
#[test]
fn the_engine_is_a_step_after_the_plug_ins() {
    let dir = tempfile::tempdir().unwrap();
    let path = project_file(dir.path(), "song.mxprj");
    let mut app = app_with_a_project();
    app.open_file(path);
    app.boot_to_end();
    let labels: Vec<_> = app.boot.as_ref().unwrap().log.iter().map(|l| l.label.as_str()).collect();
    assert_eq!(labels, ["OPENING SONG.MXPRJ", "PLUG-INS", "SAMPLES AND ENGINE", "READY"]);
    assert!(!crate::project_loading::stepping(), "only while the open's step runs");
}

/// A project that wouldn't open leaves the old one's engine as it is.
#[test]
fn no_engine_is_built_for_a_project_that_wont_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("broken.mxprj");
    std::fs::write(&path, b"not a project").unwrap();
    let mut app = app_with_a_project();
    app.open_file(path);
    app.boot_to_end();
    let log = &app.boot.as_ref().unwrap().log;
    let engine = log.iter().find(|l| l.label == "SAMPLES AND ENGINE").unwrap();
    assert_eq!(engine.outcome, Some(Outcome::Skipped));
}

/// With an engine live (pads playable after a stop), the open's own step must not build
/// the new one: that loaded every plug-in and sample with the bar at nothing. It is
/// built by the engine's step, and plays the opened project's sounds from then.
#[test]
fn a_live_engine_is_replaced_by_its_step_not_as_the_project_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("kick.mxprj");
    let mut with_kick = deckard_doc::Document::new_project().unwrap();
    let kick = deckard_doc::NewModule::Instrument { class: "Kick".into(), params: Vec::new() };
    with_kick.add_slot(0, 0, 0, &kick).unwrap();
    std::fs::write(&path, with_kick.to_bytes().unwrap()).unwrap();

    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    app.new_project();
    app.ensure_engine();
    let Some(Ok(out)) = &app.output else {
        eprintln!("no audio output; skipping");
        return;
    };
    let audition = |e: &mut deckard_engine::Engine| {
        e.note_hold(0, 0, 60, 100);
        e.active_voices()
    };
    assert_eq!(out.call(audition), Some(0), "the empty project plays nothing");
    let played = out.plays();

    app.open_file(path);
    app.boot_next();
    app.boot_next();
    assert!(app.error.is_none() && app.path.is_some(), "the project is read");
    let out = app.output.as_ref().unwrap().as_ref().unwrap();
    assert_eq!(out.plays(), played, "no engine is built while the project is read");

    app.boot_to_end();
    let out = app.output.as_ref().unwrap().as_ref().unwrap();
    assert!(out.plays() > played, "the engine's step built it");
    assert!(out.call(audition).unwrap() > 0, "the opened project's kick plays");
}
