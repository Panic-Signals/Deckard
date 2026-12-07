//! The Windows backend's naming and grouping, which is plain logic and runs anywhere.

use crate::AppId;
use crate::windows_names::{Process, app_id_of, display_name, is_supported, roots};

fn id(s: &str) -> AppId {
    AppId(s.into())
}

#[test]
fn exe_stems_name_apps() {
    assert_eq!(app_id_of(r"C:\Program Files\Spotify\Spotify.exe"), id("spotify"));
    assert_eq!(app_id_of(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.EXE"), id("msedge"));
    assert_eq!(app_id_of(r"C:\Tools\Some.Player.exe"), id("some.player"));
    assert_eq!(app_id_of("vlc.exe"), id("vlc"));
    assert_eq!(app_id_of("C:/odd/Slashes/Foo.exe"), id("foo"));
    assert_eq!(app_id_of(r"C:\bin\noext"), id("noext"));
}

#[test]
fn build_19041_is_the_floor() {
    assert!(is_supported(19041));
    assert!(is_supported(22631));
    assert!(!is_supported(19040));
    assert!(!is_supported(18363));
}

#[test]
fn the_name_is_the_file_description_or_else_the_stem_as_on_disk() {
    let path = r"C:\Program Files\Spotify\Spotify.exe";
    assert_eq!(display_name(Some("Spotify Music"), path), "Spotify Music");
    assert_eq!(display_name(Some("  "), path), "Spotify");
    assert_eq!(display_name(None, path), "Spotify");
}

fn p(pid: u32, parent: u32, exe: &str) -> Process {
    Process { pid, parent, id: app_id_of(exe) }
}

#[test]
fn one_client_per_tree_of_the_app() {
    let procs = [
        p(4, 0, "System"),
        p(10, 4, "explorer.exe"),
        p(100, 10, "msedge.exe"),
        p(101, 100, "msedge.exe"),
        p(102, 100, "msedge.exe"),
        p(103, 100, "identity_helper.exe"),
        // Started by something else: a tree of its own.
        p(200, 555, "msedge.exe"),
        p(300, 10, "Spotify.exe"),
    ];
    assert_eq!(roots(&procs, &id("msedge")), vec![100, 200]);
    assert_eq!(roots(&procs, &id("spotify")), vec![300]);
    assert!(roots(&procs, &id("vlc")).is_empty());
}

#[test]
fn a_process_whose_parent_is_itself_is_still_a_root() {
    // PIDs are reused: a parent PID can name an unrelated process, even this one.
    let procs = [p(50, 50, "foo.exe"), p(60, 50, "foo.exe")];
    assert_eq!(roots(&procs, &id("foo")), vec![50]);
}

#[test]
fn a_tree_is_followed_through_other_executables() {
    // foo → helper → foo: the second foo is in the first one's tree.
    let procs = [p(10, 4, "explorer.exe"), p(1, 10, "foo.exe"), p(2, 1, "helper.exe"), p(3, 2, "foo.exe"), p(7, 10, "foo.exe")];
    assert_eq!(roots(&procs, &id("foo")), vec![1, 7]);
}

#[test]
fn a_parent_chain_that_loops_ends() {
    // Reused PIDs: 20 → 21 → 22 → 21.
    let procs = [p(20, 21, "foo.exe"), p(21, 22, "bar.exe"), p(22, 21, "baz.exe")];
    assert_eq!(roots(&procs, &id("foo")), vec![20]);
}
