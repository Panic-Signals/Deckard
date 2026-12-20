use crate::script_files::{self, Script};
use std::path::Path;

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn folder() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "defaults/pages/control.lua", "-- DECKARD's control");
    write(dir.path(), "defaults/pages/mixer.lua", "-- DECKARD's mixer");
    write(dir.path(), "defaults/lib/util.lua", "-- DECKARD's util");
    write(dir.path(), "README.txt", "not a script");
    dir
}

#[test]
fn the_list_is_the_users_scripts_not_deckards_own() {
    let dir = folder();
    assert!(script_files::list(dir.path()).is_empty());
    write(dir.path(), "pages/control.lua", "-- mine");
    write(dir.path(), "pages/mine.lua.off", "-- switched off");
    write(dir.path(), "devices/mk3/pages/control.lua", "-- for the MK3");
    assert_eq!(
        script_files::list(dir.path()),
        [
            Script { rel: "devices/mk3/pages/control.lua".into(), enabled: true, replaces: false },
            Script { rel: "pages/control.lua".into(), enabled: true, replaces: true },
            Script { rel: "pages/mine.lua".into(), enabled: false, replaces: false },
        ]
    );
}

#[test]
fn switching_a_script_off_renames_it_and_keeps_it() {
    let dir = folder();
    write(dir.path(), "pages/control.lua", "-- mine");
    script_files::set_enabled(dir.path(), "pages/control.lua", false).unwrap();
    assert!(!dir.path().join("pages/control.lua").exists(), "DECKARD loads its own again");
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/control.lua.off")).unwrap(), "-- mine");
    assert_eq!(script_files::list(dir.path())[0], Script { rel: "pages/control.lua".into(), enabled: false, replaces: true });
    script_files::set_enabled(dir.path(), "pages/control.lua", true).unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/control.lua")).unwrap(), "-- mine");
    // Never over a file that is there.
    write(dir.path(), "pages/control.lua.off", "-- another");
    assert!(script_files::set_enabled(dir.path(), "pages/control.lua", false).is_err());
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/control.lua")).unwrap(), "-- mine");
}

#[test]
fn a_script_starts_from_deckards_own_once() {
    let dir = folder();
    assert_eq!(script_files::defaults(dir.path()), ["lib/util.lua", "pages/control.lua", "pages/mixer.lua"]);
    script_files::copy_default(dir.path(), "pages/control.lua").unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/control.lua")).unwrap(), "-- DECKARD's control");
    assert_eq!(script_files::defaults(dir.path()), ["lib/util.lua", "pages/mixer.lua"], "the ones not yet copied");
    write(dir.path(), "pages/control.lua", "-- my changes");
    assert!(script_files::copy_default(dir.path(), "pages/control.lua").is_err());
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/control.lua")).unwrap(), "-- my changes", "never written over");
    // Nor over one that is switched off.
    script_files::set_enabled(dir.path(), "pages/control.lua", false).unwrap();
    assert!(script_files::copy_default(dir.path(), "pages/control.lua").is_err());
}

#[test]
fn a_file_is_brought_in_under_its_name_and_never_over_another() {
    let dir = folder();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "shiny.lua", "-- shiny");
    write(outside.path(), "notes.txt", "no");
    assert_eq!(script_files::import(dir.path(), "pages", &outside.path().join("shiny.lua")).unwrap(), "pages/shiny.lua");
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/shiny.lua")).unwrap(), "-- shiny");
    assert!(script_files::import(dir.path(), "pages", &outside.path().join("shiny.lua")).is_err(), "already there");
    assert_eq!(script_files::import(dir.path(), "", &outside.path().join("shiny.lua")).unwrap(), "shiny.lua");
    assert!(script_files::import(dir.path(), "pages", &outside.path().join("notes.txt")).is_err(), "only Lua");
    assert!(script_files::FOLDERS.iter().any(|(f, _)| *f == "pages"));
}

#[test]
fn an_error_points_at_its_file_and_line() {
    let dir = Path::new("/Users/x/Library/Application Support/deckard/controller");
    let e = "runtime error: /Users/x/Library/Application Support/deckard/controller/pages/control.lua:12: attempt to index a nil value";
    assert_eq!(script_files::error_place(e).map(|(_, l)| l), Some(12));
    assert_eq!(script_files::error_line_in(e, dir, "pages/control.lua"), Some(12));
    assert_eq!(script_files::error_line_in(e, dir, "pages/mixer.lua"), None, "another script's error");
    assert_eq!(script_files::error_line_in(e, dir, "control.lua"), None, "the script at the top isn't the page of that name");
    assert_eq!(script_files::error_line_in(e, dir, "devices/mk3/pages/control.lua"), None);
    let syntax = "syntax error: pages/mine.lua:3: unexpected symbol near '='";
    assert_eq!(script_files::error_line_in(syntax, dir, "pages/mine.lua"), Some(3), "a place given from the folder");
    let windows = r"C:\Users\x\AppData\Roaming\deckard\controller\pages\control.lua:7: oops";
    assert_eq!(
        script_files::error_line_in(windows, Path::new(r"C:\Users\x\AppData\Roaming\deckard\controller"), "pages/control.lua"),
        Some(7)
    );
    assert_eq!(script_files::error_place("no file here"), None);
    assert_eq!(script_files::error_place("a.lua: and no line"), None);
}
