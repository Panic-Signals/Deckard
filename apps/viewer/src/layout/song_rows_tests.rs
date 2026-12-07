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
    // (And the empty Sound 3 after them, to drop onto.)
    assert_eq!(rows.sound_top(0, 2), Some(ROW + 2.0 * SOUND_ROW));
    assert_eq!(rows.group_top(1), 24.0 + 120.0);
    assert_eq!(rows.height(), 24.0 + 120.0 + 24.0 + 24.0);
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
    assert_eq!(rows.at(64.0), Some(Row::Sound(0, 1)));
    assert_eq!(rows.at(104.0), Some(Row::Group(1)));
    assert_eq!(rows.at(127.9), Some(Row::Group(1)));
    assert_eq!(rows.at(128.0), None, "the \"+\" row is no Group's");
    assert_eq!(rows.at(-1.0), None);
}

#[test]
fn sounds_are_listed_through_one_past_the_last_used() {
    let mut p = project(1);
    p.groups[0].sounds[1] = used();
    p.groups[0].sounds[3] = used();
    let rows = Rows::of(&p, &|_| true);
    // The empty ones between used ones show, and one after the last (to drop onto); the
    // rest don't.
    for s in 0..5 {
        assert_eq!(rows.sound_top(0, s), Some(ROW + s as f32 * SOUND_ROW), "sound {s}");
    }
    assert_eq!(rows.sound_top(0, 5), None);
    assert_eq!(rows.height(), ROW + 5.0 * SOUND_ROW + ROW);
    // An open Group with nothing loaded has one Sound row: its first.
    let rows = Rows::of(&project(1), &|_| true);
    assert_eq!(rows.sound_top(0, 0), Some(ROW));
    assert_eq!(rows.sound_top(0, 1), None);
    assert_eq!(rows.height(), 2.0 * ROW + SOUND_ROW);
    // The last Sound used: no row past the Group's Sounds.
    let mut p = project(1);
    p.groups[0].sounds[15] = used();
    assert_eq!(Rows::of(&p, &|_| true).height(), ROW + 16.0 * SOUND_ROW + ROW);
}
