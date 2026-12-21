//! Saving the settings so a power cut can't lose them: a new file, flushed, swapped in.

use crate::settings::write_safely;

#[test]
fn a_save_replaces_the_file_whole_and_leaves_nothing_behind() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("settings.txt");
    std::fs::write(&f, "old = 1\n").unwrap();
    write_safely(&f, "new = 2\n").unwrap();
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "new = 2\n");
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(left, [std::ffi::OsString::from("settings.txt")], "no temporary file left");
}

#[test]
fn a_failed_save_leaves_the_old_settings() {
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("settings.txt");
    std::fs::write(&f, "old = 1\n").unwrap();
    // (The temporary file's name taken by a folder: it can't be written.)
    std::fs::create_dir(dir.path().join("settings.txt.new")).unwrap();
    assert!(write_safely(&f, "new = 2\n").is_err());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "old = 1\n");
}
