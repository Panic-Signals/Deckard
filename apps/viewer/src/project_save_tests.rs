//! A project save that fails says so, and loses nothing.

use crate::project_save::looks_blocked;
use crate::tests::blank_harness;
use egui_kittest::kittest::Queryable;

#[test]
fn a_failed_save_as_says_so_and_keeps_the_project() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = blank_harness(true);
    h.state().doc.as_ref().unwrap().borrow_mut().mark_unsaved();
    h.state_mut().save_project_to(&tmp.path().join("gone").join("Song.mxprj"));
    h.run_steps(3);
    h.get_by_label("The project wasn't saved");
    h.get_by_label("Save Somewhere Else…");
    assert!(h.state().dirty() && h.state().path.is_none());
    h.get_by_label("Close").click();
    h.run_steps(3);
    assert!(h.query_by_label("The project wasn't saved").is_none());

    // The next one works, over an empty file too, without a dialog.
    let file = tmp.path().join("project.mxprj");
    std::fs::write(&file, b"").unwrap();
    h.state_mut().save_project_to(&file);
    h.run_steps(3);
    assert!(h.query_by_label("The project wasn't saved").is_none());
    assert!(!h.state().dirty() && std::fs::metadata(&file).unwrap().len() > 0);
}

#[test]
fn a_failed_save_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("songs");
    std::fs::create_dir(&dir).unwrap();
    let mut h = blank_harness(false);
    h.state_mut().save_project_to(&dir.join("Song.mxprj"));
    std::fs::remove_dir_all(&dir).unwrap();
    h.state().doc.as_ref().unwrap().borrow_mut().mark_unsaved();
    h.state_mut().save();
    h.run_steps(3);
    h.get_by_label("The project wasn't saved");
    assert!(h.state().dirty());
}

#[test]
fn a_failed_copy_says_so() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = blank_harness(false);
    h.state_mut().save_copy_to(&tmp.path().join("gone").join("Copy.mxprj"));
    h.run_steps(3);
    h.get_by_label("The copy wasn't saved");
}

#[test]
fn a_write_windows_turns_down_is_told_from_a_missing_folder() {
    assert!(looks_blocked(r"C:\Songs\a.mxprj.saving: Access is denied. (os error 5)", true));
    assert!(looks_blocked(r"C:\Songs\a.mxprj.saving: The system cannot find the file specified. (os error 2)", true));
    assert!(!looks_blocked(r"C:\Gone\a.mxprj.saving: The system cannot find the file specified. (os error 2)", false));
    assert!(!looks_blocked(r"C:\Songs\a.mxprj.saving: There is not enough space on the disk. (os error 112)", true));
}
