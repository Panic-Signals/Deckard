//! Recording notes in the Song view: a note played over a clip goes into the clip.

use crate::App;
use deckard_engine::{Mode, Recorded};
use deckard_model::Project;

fn project(app: &App) -> Project {
    app.doc.as_ref().unwrap().borrow().project().clone()
}

fn played(velocity: i64, tick: f64) -> Recorded {
    Recorded { midi: false, group: 0, sound: 0, pitch: 64, velocity, length: i64::MAX, tick, mode: Mode::Arrangement, seq: 0, played: tick }
}

/// A key held from a beat to two beats into a clip a bar into the song is a note a
/// beat long in the clip; the group's patterns stay as they were. Past the clip, where
/// nothing plays, nothing is recorded.
#[test]
fn a_note_played_over_a_clip_is_recorded_into_it() {
    let mut app = App::default();
    app.new_project();
    app.song_view = true;
    let bar = project(&app).bar_length();
    let beat = bar / 4;
    app.create_empty_clip_in(0, bar);
    let patterns = project(&app).groups[0].patterns.clone();
    let now = std::time::Instant::now();
    // The section was picked since: no clip is selected.
    app.clip = None;

    app.take_in_all(vec![played(90, (bar + beat) as f64)], Vec::new(), Vec::new(), now);
    app.take_in_all(vec![played(0, (bar + 2 * beat) as f64)], Vec::new(), Vec::new(), now);
    assert_eq!(app.clip, Some((0, 0)), "the clip recorded into is the one the editor shows");
    let g = &project(&app).groups[0];
    let notes: Vec<_> = g.clip_patterns[0].notes.iter().map(|n| (n.position - g.clip_patterns[0].start, n.length, n.pitch)).collect();
    assert_eq!(notes, [(beat, beat, 64)], "{}", app.status);
    assert_eq!(g.patterns, patterns);

    app.take_in_all(vec![played(90, (3 * bar) as f64), played(0, (3 * bar + beat) as f64)], Vec::new(), Vec::new(), now);
    assert_eq!(project(&app).groups[0].clip_patterns[0].notes.len(), 1);
}

/// REC with a clip selected makes no pattern for the scene, and keeps the clip selected.
#[test]
fn rec_keeps_the_selected_clip() {
    let mut app = App::default();
    app.new_project();
    app.song_view = true;
    app.create_empty_clip_in(0, 0);
    let patterns = project(&app).groups[0].patterns.len();
    app.set_recording(true, false);
    assert!(app.recording);
    assert_eq!(app.clip, Some((0, 0)));
    assert_eq!(project(&app).groups[0].patterns.len(), patterns);
    app.set_recording(false, false);
}
