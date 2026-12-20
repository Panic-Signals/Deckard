//! On the Maschine+, with no window for a dialog: a first save of a group or a sound, an
//! export and a save that failed do what they can and say so on the controller.

use crate::App;
use crate::tests::blank_harness;
use deckard_surface::Action;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn maschine_plus(dir: &Path) -> egui_kittest::Harness<'static, App> {
    let mut h = blank_harness(false);
    let app = h.state_mut();
    app.user_dir_override = Some(dir.join("Maschine 3"));
    // (Wi-Fi to set is what only the Maschine+ has.)
    app.wifi = crate::wifi::Wifi::with(PathBuf::from("/nowhere/nmcli"));
    h
}

fn notice(app: &mut App) -> String {
    app.surface_view().notice.unwrap_or_default()
}

fn files(dir: &Path) -> Vec<String> {
    let mut out: Vec<String> =
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    out.sort();
    out
}

#[test]
fn a_group_is_saved_under_its_own_name() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = maschine_plus(tmp.path());
    let app = h.state_mut();
    let name = "Group A1";
    let groups = tmp.path().join("Maschine 3/Groups");
    std::fs::create_dir_all(&groups).unwrap();
    std::fs::write(groups.join(format!("{name}.mxgrp")), b"another").unwrap();
    app.surface_act(Action::File("save_group", 0));
    assert!(app.save_dialog.is_none());
    assert_eq!(files(&groups), [format!("{name} (2).mxgrp"), format!("{name}.mxgrp")], "{}", app.status);
    assert_eq!(std::fs::read(groups.join(format!("{name}.mxgrp"))).unwrap(), b"another", "not written over");
    assert!(notice(app).contains(&format!("{name} (2)")), "{}", notice(app));
    // Again: the same file.
    app.surface_act(Action::File("save_group", 0));
    assert_eq!(files(&groups).len(), 2);
}

#[test]
fn a_group_that_cant_be_saved_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("Maschine 3"), b"").unwrap();
    let mut h = maschine_plus(tmp.path());
    let app = h.state_mut();
    app.surface_act(Action::File("save_group", 0));
    assert!(app.save_dialog.is_none());
    assert!(notice(app).starts_with("Not saved"), "{}", notice(app));
}

#[test]
fn export_audio_exports() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = maschine_plus(tmp.path());
    let app = h.state_mut();
    app.run_command(&eframe::egui::Context::default(), crate::menu::Command::ExportAudio);
    assert!(!app.export.open, "no window to set it in");
    let until = std::time::Instant::now() + Duration::from_secs(30);
    while app.export.running.is_some() {
        assert!(std::time::Instant::now() < until);
        std::thread::sleep(Duration::from_millis(20));
        app.say_without_a_window();
    }
    assert_ne!(notice(app), "");
    let made = files(&tmp.path().join("Maschine 3/Exports"));
    assert_eq!(made.len(), 1, "{} {made:?}", app.status);
    assert!(notice(app).contains("xported"), "{}", notice(app));
}

#[test]
fn a_failed_save_is_said_on_the_controller() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = maschine_plus(tmp.path());
    let app = h.state_mut();
    app.save_project_to(&tmp.path().join("gone/Song.mxprj"));
    app.say_without_a_window();
    assert!(app.saving.failed.is_none());
    assert!(notice(app).starts_with("Not saved"), "{}", notice(app));
}
