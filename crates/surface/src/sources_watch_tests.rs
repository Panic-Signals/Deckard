//! The script watcher lists a folder off the UI thread and sees an edit in it, told of it
//! by the system.

use std::time::{Duration, Instant};

use crate::sources_watch::latest;

/// `latest(dir)` once it satisfies `ok`, asked every 50 ms for up to 5 s.
fn wait_for(dir: &std::path::Path, ok: impl Fn(&[crate::sources::Stamp]) -> bool) -> bool {
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if latest(dir).is_some_and(|l| ok(&l)) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn the_watcher_lists_a_folder_and_sees_an_edit() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join("pages")).unwrap();
    std::fs::write(dir.join("pages/control.lua"), "return {}").unwrap();
    std::fs::write(dir.join("notes.txt"), "not a script").unwrap();
    assert!(wait_for(&dir, |l| l.len() == 1 && l[0].0.ends_with("pages/control.lua")), "listed, scripts only");
    std::fs::write(dir.join("pages/control.lua"), "return { knob = function() end }").unwrap();
    assert!(wait_for(&dir, |l| l.len() == 1 && l[0].2 > 9), "the edit is seen");
    std::fs::write(dir.join("global.lua"), "return {}").unwrap();
    assert!(wait_for(&dir, |l| l.len() == 2), "a new script is seen");
}

/// A folder made after it was first asked about is listed once it's there (and watched
/// from then on), and one taken away lists as empty.
#[test]
fn a_folder_made_later_is_listed_and_one_taken_away_is_empty() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("scripts");
    assert!(wait_for(&dir, |l| l.is_empty()), "not there yet: nothing");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("global.lua"), "return {}").unwrap();
    assert!(wait_for(&dir, |l| l.len() == 1), "listed once it's made");
    std::fs::write(dir.join("other.lua"), "return {}").unwrap();
    assert!(wait_for(&dir, |l| l.len() == 2), "watched from then on");
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(wait_for(&dir, |l| l.is_empty()), "taken away: nothing");
}

/// A listing stays the same `Arc` until the folder changes, so a controller's check
/// compares nothing while nobody edits a script; a file that isn't a script changes nothing.
#[test]
fn a_listing_is_kept_until_a_script_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::write(dir.join("global.lua"), "return {}").unwrap();
    assert!(wait_for(&dir, |l| l.len() == 1));
    let first = latest(&dir).unwrap();
    std::fs::write(dir.join("notes.txt"), "not a script").unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(std::sync::Arc::ptr_eq(&first, &latest(&dir).unwrap()), "kept");
    std::fs::write(dir.join("global.lua"), "return { tick = function() end }").unwrap();
    assert!(wait_for(&dir, |l| l[0].2 > 9), "a script edited: listed again");
}
