//! FILE ▸ FOLDERS: the folders and projects on the SD card (on the desktop, the home
//! folder), walked one folder at a time.

use std::fs;

use crate::folders::Folders;

fn card() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("Native Instruments/Maschine 3/Projects")).unwrap();
    fs::create_dir_all(r.join("old songs/2019")).unwrap();
    fs::create_dir_all(r.join(".Trashes")).unwrap();
    fs::write(r.join("old songs/Tape.mxprj"), b"").unwrap();
    fs::write(r.join("old songs/notes.txt"), b"").unwrap();
    fs::write(r.join("old songs/._Tape.mxprj"), b"").unwrap();
    fs::write(r.join("Beat.MXPRJ"), b"").unwrap();
    d
}

fn shown(f: &Folders) -> Vec<(String, bool)> {
    f.view().entries.into_iter().map(|e| (e.name, e.folder)).collect()
}

#[test]
fn the_top_lists_its_folders_then_its_projects() {
    let d = card();
    let mut f = Folders::new(d.path().into());
    f.look();
    assert_eq!(
        shown(&f),
        [("Native Instruments".into(), true), ("old songs".into(), true), ("Beat".into(), false)],
        "hidden ones left out"
    );
    assert!(f.view().top);
    assert_eq!(f.view().path, "");
}

#[test]
fn a_folder_opens_and_up_goes_back() {
    let d = card();
    let mut f = Folders::new(d.path().into());
    f.look();
    assert_eq!(f.open(1), None, "a folder opens in place");
    assert_eq!(f.view().path, "old songs");
    assert!(!f.view().top);
    assert_eq!(shown(&f), [("2019".into(), true), ("Tape".into(), false)], "other files and ._ copies left out");
    f.up();
    assert_eq!(f.view().path, "");
    assert_eq!(f.view().from.as_deref(), Some("old songs"), "the folder come back from, to choose again");
    f.up();
    assert!(f.view().top, "no further up than the card");
}

#[test]
fn a_project_is_given_to_load() {
    let d = card();
    let mut f = Folders::new(d.path().into());
    f.look();
    f.open(1);
    assert_eq!(f.open(1), Some(d.path().join("old songs/Tape.mxprj")));
    assert_eq!(f.open(9), None, "nothing there");
    assert_eq!(f.view().path, "old songs", "loading stays in the folder");
}

#[test]
fn a_folder_gone_goes_back_to_the_top() {
    let d = card();
    let mut f = Folders::new(d.path().into());
    f.look();
    f.open(1);
    fs::remove_dir_all(d.path().join("old songs")).unwrap();
    f.look();
    assert!(f.view().top);
}
