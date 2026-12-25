use super::*;
use crate::{Group, Project, Scene, Section, Sound};

fn region(position: i64, path: &str) -> Region {
    Region { position, path: path.into(), rate: 48000, length: 10, start: 0, frames: 10 }
}

/// A project at `tempo` BPM with one 4/4 bar section at 120 and then, if `then` is
/// given, one more bar whose scene has that tempo.
fn project(tempo: f64, then: Option<f64>) -> Project {
    let mut p = Project { tempo, ..Project::default() };
    if let Some(t) = then {
        p.scenes.push(Scene { tempo: Some(t), ..Scene::default() });
        p.scenes.push(Scene { tempo: Some(120.0), ..Scene::default() });
        p.sections.push(Section { scene: Some(1), length: 3840, auto: false });
        p.sections.push(Section { scene: Some(0), length: 3840, auto: false });
    }
    p
}

fn one_second_at_48k() -> Region {
    Region { frames: 48000, length: 48000, rate: 48000, ..region(0, "a.wav") }
}

#[test]
fn text_round_trips() {
    let v = vec![
        region(0, "a.wav"),
        Region { position: 1920, rate: 44100, length: 99, start: 3, frames: 40, path: "my dir/a\tb c.wav".into() },
    ];
    assert_eq!(from_text(&to_text(&v)), v);
}

#[test]
fn a_bad_line_is_skipped_and_the_rest_sorted() {
    let v = from_text("x\n1920\t48000\t10\t0\t10\tb.wav\n0\t48000\t10\t0\t10\ta.wav");
    assert_eq!(v.iter().map(|r| r.position).collect::<Vec<_>>(), [0, 1920]);
}

#[test]
fn the_end_follows_the_tempo() {
    assert_eq!(one_second_at_48k().end(&project(120.0, None)), 1920);
    assert_eq!(one_second_at_48k().end(&project(60.0, None)), 960);
}

#[test]
fn a_scene_tempo_changes_the_end() {
    let p = project(120.0, Some(60.0));
    let r = Region { frames: 144000, length: 144000, ..one_second_at_48k() };
    assert_eq!(r.end(&p), 3840 + 960, "2 s in the first bar, 1 s at 60 BPM");
}

#[test]
fn seconds_between_is_tick_afters_inverse() {
    let p = project(120.0, Some(60.0));
    for (a, b) in [(0, 3840), (100, 4000), (3000, 5000), (0, 4800)] {
        assert_eq!(tick_after(&p, a, seconds_between(&p, a, b)), b);
    }
    assert!((seconds_between(&p, 0, 4800) - 3.0).abs() < 1e-9);
}

#[test]
fn the_song_is_as_long_as_its_last_region() {
    let mut p = project(120.0, None);
    let end = 5760;
    let frames = 3 * 48000;
    let r = Region { frames, length: frames, ..one_second_at_48k() };
    assert_eq!(r.end(&p), end);
    p.groups.push(Group { sounds: vec![Sound { regions: vec![r], ..Sound::default() }], ..Group::default() });
    assert_eq!(p.arrangement_length(), end);
}

#[test]
fn a_file_in_the_project_folder_is_stored_relatively() {
    use std::path::Path;
    let song = Path::new("/p/Song.mxprj");
    assert_eq!(stored_path(Some(song), Path::new("/p/Recordings/a.wav")), "Recordings/a.wav");
    assert_eq!(stored_path(Some(song), Path::new("/q/a.wav")), "/q/a.wav");
    assert_eq!(stored_path(None, Path::new("/p/Recordings/a.wav")), "/p/Recordings/a.wav");
    assert_eq!(resolved_path(Some(song), "Recordings/a.wav"), Path::new("/p/Recordings/a.wav"));
    assert_eq!(resolved_path(Some(song), "/q/a.wav"), Path::new("/q/a.wav"));
    assert_eq!(resolved_path(None, "Recordings/a.wav"), Path::new("Recordings/a.wav"));
}
