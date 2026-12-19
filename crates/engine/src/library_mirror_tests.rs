//! A sample named by its full path on another machine, found where a sync copied it:
//! the Maschine+'s `DECKARD/From Desktop/<full path>`, or the desktop's
//! `From Maschine+/<path under the card>`.

use super::{Mirror, Resolver};
use deckard_model::SampleRef;

fn by_path(path: &str) -> SampleRef {
    SampleRef { kind: 0, path: path.into(), library_root: String::new(), library: String::new() }
}

#[test]
fn a_desktop_path_is_found_where_the_sync_put_it() {
    let card = tempfile::tempdir().unwrap();
    let from = card.path().join("DECKARD/From Desktop");
    std::fs::create_dir_all(from.join("Users/a/Samples")).unwrap();
    std::fs::write(from.join("Users/a/Samples/kick.wav"), b"RIFF").unwrap();
    std::fs::create_dir_all(from.join("C/Beats")).unwrap();
    std::fs::write(from.join("C/Beats/snare.wav"), b"RIFF").unwrap();
    let mut r = Resolver::new(None);
    assert_eq!(r.resolve(&by_path("/Users/a/Samples/kick.wav")), None, "no mirror: not found");
    r.set_mirrors(&[Mirror { prefix: String::new(), to: from.clone() }]);
    assert_eq!(r.resolve(&by_path("/Users/a/Samples/kick.wav")), Some(from.join("Users/a/Samples/kick.wav")));
    assert_eq!(r.resolve(&by_path("C:\\Beats\\snare.wav")), Some(from.join("C/Beats/snare.wav")), "a Windows path");
    assert_eq!(r.resolve(&by_path("/Users/a/Samples/gone.wav")), None);
}

#[test]
fn a_card_path_is_found_under_its_prefix_only() {
    let desk = tempfile::tempdir().unwrap();
    let to = desk.path().join("From Maschine+");
    std::fs::create_dir_all(to.join("Recordings")).unwrap();
    std::fs::write(to.join("Recordings/take 1.wav"), b"RIFF").unwrap();
    let mut r = Resolver::new(None);
    r.set_mirrors(&[Mirror { prefix: "/run/media/mmcblk0p1/".into(), to: to.clone() }]);
    assert_eq!(r.resolve(&by_path("/run/media/mmcblk0p1/Recordings/take 1.wav")), Some(to.join("Recordings/take 1.wav")));
    assert_eq!(r.resolve(&by_path("/elsewhere/Recordings/take 1.wav")), None, "not under the prefix");
}

#[test]
fn a_file_where_the_project_says_comes_first() {
    let dir = tempfile::tempdir().unwrap();
    let here = dir.path().join("here.wav");
    std::fs::write(&here, b"RIFF").unwrap();
    let mirror = dir.path().join("mirror");
    let copied = mirror.join(here.to_str().unwrap().replace('\\', "/").replacen(':', "", 1).trim_start_matches('/'));
    std::fs::create_dir_all(copied.parent().unwrap()).unwrap();
    std::fs::write(&copied, b"RIFF").unwrap();
    let mut r = Resolver::new(None);
    r.set_mirrors(&[Mirror { prefix: String::new(), to: mirror }]);
    assert_eq!(r.resolve(&by_path(here.to_str().unwrap())), Some(here));
}
