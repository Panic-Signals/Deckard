//! The script watcher lists a folder off the UI thread and sees an edit in it.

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
