//! FILE ▸ FOLDERS: the folders and projects in the one shown, chosen with the jog wheel.

use std::time::Instant;

use deckard_mk3::Event;

use crate::tests_support::view;
use crate::*;

fn press(s: &mut Surface, v: &View, name: &'static str) -> Vec<Action> {
    let now = Instant::now();
    let mut out = s.event(&Event::Button(name, true), v, now);
    out.extend(s.event(&Event::Button(name, false), v, now));
    out
}

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

fn entry(name: &str, folder: bool) -> FolderEntry {
    FolderEntry { name: name.into(), folder }
}

/// FILE, then FOLDERS, at the card's top.
fn on_folders() -> (Surface, View) {
    let (mut s, mut v) = (Surface::new(), view());
    v.folders = FolderView {
        path: String::new(),
        top: true,
        entries: vec![entry("Native Instruments", true), entry("old songs", true), entry("Beat", false)],
        from: None,
        root: "SD card".into(),
    };
    press(&mut s, &v, "BUTTON_FILE");
    assert!(shows(&s, &v, "FOLDERS"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::FolderLook]);
    assert_eq!(s.page(), "folders");
    (s, v)
}

#[test]
fn the_folders_and_projects_are_listed() {
    let (s, v) = on_folders();
    for t in ["NATIVE INSTRUMENTS", "OLD SONGS", "Beat", "SD CARD"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
}

#[test]
fn the_wheel_chooses_and_its_push_opens() {
    let (mut s, v) = on_folders();
    assert_eq!(press(&mut s, &v, "BUTTON_WHEEL"), [Action::FolderOpen(0)]);
    s.event(&Event::Wheel(2), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::FolderOpen(2)], "OPEN, as the push");
    s.event(&Event::Wheel(5), &v, Instant::now());
    assert_eq!(press(&mut s, &v, "BUTTON_WHEEL"), [Action::FolderOpen(2)], "no further than the last");
}

#[test]
fn up_goes_back_a_folder_but_not_above_the_card() {
    let (mut s, mut v) = on_folders();
    assert!(press(&mut s, &v, "BUTTON_SCREEN_2").is_empty(), "at the top");
    assert!(press(&mut s, &v, "BUTTON_LEFT").is_empty());
    v.folders = FolderView {
        path: "old songs".into(),
        top: false,
        entries: vec![entry("2019", true), entry("Tape", false)],
        from: None,
        root: "SD card".into(),
    };
    assert!(shows(&s, &v, "SD CARD / OLD SONGS"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_2"), [Action::FolderUp]);
    assert_eq!(press(&mut s, &v, "BUTTON_LEFT"), [Action::FolderUp]);
}

#[test]
fn back_up_the_folder_come_from_is_chosen() {
    let (mut s, mut v) = on_folders();
    v.folders.from = Some("old songs".into());
    s.screen_text(&v);
    assert_eq!(press(&mut s, &v, "BUTTON_WHEEL"), [Action::FolderOpen(1)]);
}

#[test]
fn file_goes_back_to_the_file_page() {
    let (mut s, v) = on_folders();
    press(&mut s, &v, "BUTTON_SCREEN_1");
    assert_eq!(s.page(), "file");
}

/// `DECKARD_RENDER_DIR=… cargo test -p deckard-surface render_folders -- --ignored`: the
/// page, a folder down, as a picture.
#[test]
#[ignore]
fn render_folders() {
    let Ok(dir) = std::env::var("DECKARD_RENDER_DIR").map(std::path::PathBuf::from) else { return };
    let (mut s, mut v) = on_folders();
    v.folders = FolderView {
        root: "SD card".into(),
        path: "old songs".into(),
        top: false,
        entries: vec![entry("2019", true), entry("Live sets", true), entry("Tape", false), entry("Moog Jam 3", false)],
        from: None,
    };
    s.event(&Event::Wheel(1), &v, Instant::now());
    let f = std::fs::File::create(dir.join("folders.png")).unwrap();
    let mut e = png::Encoder::new(f, 960, 272);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&s.picture(&v).concat()).unwrap();
}

/// A notice from the app (a project's plug-ins not available) shows in the info bar, in
/// the name's place, on any page.
#[test]
fn a_notice_shows_in_the_info_bar() {
    let (s, mut v) = on_folders();
    v.notice = Some("Not available: FM8".into());
    assert!(shows(&s, &v, "Not available: FM8"), "{:?}", s.screen_text(&v));
    let (mut s, v) = (Surface::new(), {
        let mut v = view();
        v.notice = Some("Not available: FM8".into());
        v
    });
    press(&mut s, &v, "BUTTON_MIXER");
    assert!(shows(&s, &v, "Not available: FM8"), "{} {:?}", s.page(), s.screen_text(&v));
}
