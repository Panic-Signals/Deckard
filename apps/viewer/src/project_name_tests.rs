//! Saving under a name typed on the controller (its naming page): into the user folder's
//! Projects, asking before replacing a project, and going on with New or Load after.

use crate::Pending;
use crate::project_name::clean_name;
use crate::tests::blank_harness;

fn harness_in(dir: &std::path::Path) -> egui_kittest::Harness<'static, crate::App> {
    let mut h = blank_harness(false);
    h.state_mut().user_dir_override = Some(dir.join("Maschine 3"));
    h
}

#[test]
fn a_name_loses_what_a_file_name_cant_hold() {
    assert_eq!(clean_name("  My/Song: 1?  "), "MySong 1");
    assert_eq!(clean_name("Beat <2> \"final\" | v*3\\"), "Beat 2 final  v3");
    assert_eq!(clean_name("Trailing dots..."), "Trailing dots");
    assert_eq!(clean_name(" .. "), "");
    assert_eq!(clean_name(&"x".repeat(100)).len(), 64);
}

#[test]
fn a_named_project_goes_in_projects_and_takes_the_name() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness_in(tmp.path());
    let app = h.state_mut();
    app.save_named(" My Song ", false, false);
    let file = tmp.path().join("Maschine 3").join("Projects").join("My Song.mxprj");
    assert!(file.is_file(), "{}", app.status);
    assert_eq!(app.path.as_deref(), Some(file.as_path()));
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().name, "My Song");
    assert!(!app.dirty());
    let v = app.surface_view();
    assert!(v.project_file);
    assert_eq!((v.naming.saved, v.naming.taken.as_str(), v.naming.error.as_str()), (1, "", ""));
}

#[test]
fn a_taken_name_is_asked_about_before_it_is_replaced() {
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("Maschine 3").join("Projects");
    std::fs::create_dir_all(&projects).unwrap();
    let file = projects.join("Song.mxprj");
    std::fs::write(&file, b"").unwrap();
    let mut h = harness_in(tmp.path());
    let app = h.state_mut();
    app.save_named("Song", false, false);
    assert_eq!(std::fs::metadata(&file).unwrap().len(), 0, "not written over");
    let v = app.surface_view();
    assert_eq!((v.naming.taken.as_str(), v.naming.saved), ("Song", 0));
    app.save_named("Song", false, true);
    assert!(std::fs::metadata(&file).unwrap().len() > 0);
    let v = app.surface_view();
    assert_eq!((v.naming.taken.as_str(), v.naming.saved), ("", 1));
}

#[test]
fn a_copy_leaves_the_project_on_its_own_file() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness_in(tmp.path());
    let app = h.state_mut();
    let name = app.doc.as_ref().unwrap().borrow().project().name.clone();
    app.save_named("Copy", true, false);
    assert!(tmp.path().join("Maschine 3").join("Projects").join("Copy.mxprj").is_file());
    assert_eq!(app.path, None);
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().name, name);
    assert_eq!(app.surface_view().naming.saved, 1);
}

#[test]
fn saving_a_new_project_from_the_question_goes_on() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = harness_in(tmp.path());
    let app = h.state_mut();
    app.doc.as_ref().unwrap().borrow_mut().mark_unsaved();
    app.confirm = Some(Pending::New);
    app.save_named("Before New", false, false);
    assert_eq!(app.confirm_choice, Some(1), "saved: on with New, nothing to lose");
}

#[test]
fn a_save_that_fails_says_why_on_the_controller() {
    let tmp = tempfile::tempdir().unwrap();
    // (A file where the user folder should be: no Projects folder can be made in it.)
    std::fs::write(tmp.path().join("Maschine 3"), b"").unwrap();
    let mut h = harness_in(tmp.path());
    let app = h.state_mut();
    app.save_named("Song", false, false);
    let v = app.surface_view();
    assert_eq!(v.naming.saved, 0);
    assert!(!v.naming.error.is_empty());
    assert!(app.saving.failed.is_none(), "told on the controller, not in a window it may not have");
    app.save_named("  ", false, false);
    assert!(!app.surface_view().naming.error.is_empty(), "no name");
}

/// A name that's cleaned for the file ("Song." is Song.mxprj) is asked about as it was
/// typed, which is what the page has to know it by.
#[test]
fn a_taken_name_is_told_as_typed() {
    let tmp = tempfile::tempdir().unwrap();
    let projects = tmp.path().join("Maschine 3").join("Projects");
    std::fs::create_dir_all(&projects).unwrap();
    std::fs::write(projects.join("Song.mxprj"), b"").unwrap();
    let mut h = harness_in(tmp.path());
    let app = h.state_mut();
    app.save_named("Song. ", false, false);
    assert_eq!(app.surface_view().naming.taken, "Song. ");
}
