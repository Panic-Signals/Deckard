//! The Song view's rows: a Group's row, and an open Group's Sounds under it.

use super::{ROW, Row, Rows, SOUND_ROW};
use deckard_model::region::Region;
use deckard_model::{Group, Project, Sound};

/// A sound with a region on it (something to list).
fn used() -> Sound {
    let region = Region { position: 0, path: "a.wav".into(), rate: 48_000, length: 48_000, start: 0, frames: 48_000 };
    Sound { regions: vec![region], ..Sound::default() }
}

/// `groups` Groups of 16 empty Sounds.
fn project(groups: usize) -> Project {
    let group = Group { sounds: vec![Sound::default(); 16], ..Group::default() };
    Project { groups: vec![group; groups], ..Project::default() }
}

#[test]
fn all_closed_is_todays_layout() {
    let mut p = project(3);
    p.groups[1].sounds[0] = used();
    let rows = Rows::of(&p, &|_| false);
    for g in 0..3 {
        assert_eq!(rows.group_top(g), g as f32 * ROW);
    }
    assert_eq!(rows.height(), 4.0 * ROW);
    assert_eq!(rows.sound_top(1, 0), None, "a closed Group lists no Sounds");
    assert_eq!(rows.iter().collect::<Vec<_>>(), vec![(Row::Group(0), 0.0), (Row::Group(1), ROW), (Row::Group(2), 2.0 * ROW)]);
}

#[test]
fn an_open_group_pushes_the_next_down() {
    let mut p = project(2);
    p.groups[0].sounds[0] = used();
    p.groups[0].sounds[1] = used();
    let rows = Rows::of(&p, &|g| g == 0);
    assert_eq!(SOUND_ROW, 40.0);
    assert_eq!(rows.sound_top(0, 0), Some(ROW));
    assert_eq!(rows.sound_top(0, 1), Some(ROW + SOUND_ROW));
    assert_eq!(rows.group_top(1), 24.0 + 80.0);
    assert_eq!(rows.height(), 24.0 + 80.0 + 24.0 + 24.0);
}

#[test]
fn at_finds_the_row() {
    let mut p = project(2);
    p.groups[0].sounds[0] = used();
    let rows = Rows::of(&p, &|g| g == 0);
    assert_eq!(rows.at(0.0), Some(Row::Group(0)));
    assert_eq!(rows.at(23.9), Some(Row::Group(0)));
    assert_eq!(rows.at(24.0), Some(Row::Sound(0, 0)));
    assert_eq!(rows.at(63.9), Some(Row::Sound(0, 0)));
    assert_eq!(rows.at(64.0), Some(Row::Group(1)));
    assert_eq!(rows.at(87.9), Some(Row::Group(1)));
    assert_eq!(rows.at(88.0), None, "the \"+\" row is no Group's");
    assert_eq!(rows.at(-1.0), None);
}

#[test]
fn trailing_empty_sounds_are_not_listed() {
    let mut p = project(1);
    p.groups[0].sounds[1] = used();
    p.groups[0].sounds[3] = used();
    let rows = Rows::of(&p, &|_| true);
    // The empty ones between used ones show; the ones after the last don't.
    for s in 0..4 {
        assert_eq!(rows.sound_top(0, s), Some(ROW + s as f32 * SOUND_ROW), "sound {s}");
    }
    assert_eq!(rows.sound_top(0, 4), None);
    assert_eq!(rows.height(), ROW + 4.0 * SOUND_ROW + ROW);
    // An open Group with nothing loaded has no Sound rows.
    let rows = Rows::of(&project(1), &|_| true);
    assert_eq!(rows.height(), 2.0 * ROW);
}
