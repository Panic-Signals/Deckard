//! The song position hosted plug-ins are told counts on through the loops (a Kontakt
//! guitar's strum pattern longer than the Maschine pattern plays through), while the
//! built-in effects keep the position that goes back to the loop's start.

use super::scenes_and_loops::loop_engine;
use super::*;

#[test]
fn plugins_are_told_a_song_position_that_counts_on_through_loops() {
    let p = project();
    let mut cache = SampleCache::default();
    let mut e = loop_engine(&p, &mut cache);
    let length = e.timeline.length as f64 / PPQ as f64;
    assert!(length > 0.0);
    // Three and a half passes, in blocks.
    let frames = (3.5 * length * e.samples_per_tick() * PPQ as f64) as usize;
    let mut last_song = -1.0;
    for _ in 0..frames / 250 {
        e.process(&mut [0.0; 500]);
        let t = e.transport_at(0);
        assert!(t.quarters < length + 1e-6, "the effects' position stays in the loop: {}", t.quarters);
        assert!(t.song() > last_song, "the plug-ins' position never goes back: {} after {last_song}", t.song());
        assert!(
            (t.song() - (e.song_played / PPQ as f64)).abs() < 1e-6,
            "it's the song's: {} vs {}",
            t.song(),
            (e.song_played / PPQ as f64)
        );
        last_song = t.song();
    }
    let t = e.transport_at(0);
    assert!((t.looped - 3.0 * length).abs() < 1e-6, "three passes went by: {}", t.looped);

    // Played from a place, the count starts there.
    e.seek(PPQ as i64);
    let t = e.transport_at(0);
    assert!(t.looped.abs() < 1e-9, "{}", t.looped);
    assert!((t.song() - 1.0).abs() < 1e-9);
}

/// What a sound rendered ahead is told agrees with what the engine tells a plug-in it
/// renders itself.
#[test]
fn the_position_foreseen_for_sounds_rendered_ahead_counts_on_too() {
    let p = project();
    let mut cache = SampleCache::default();
    let mut e = loop_engine(&p, &mut cache);
    let pass = (e.timeline.length as f64 * e.samples_per_tick()) as u64;
    e.process(&mut vec![0.0; (pass as usize / 2) * 2]);
    let mut seen = Vec::new();
    e.foresee(0, pass * 2, |s| {
        if let Seen::Position { t, frame, looped, .. } = s {
            seen.push((t, frame, looped));
        }
    });
    assert!(seen.len() >= 2, "it starts somewhere and wraps: {seen:?}");
    let spt = e.samples_per_tick();
    let start = (e.song_played / PPQ as f64);
    for (t, frame, looped) in seen {
        let song = frame as f64 / spt / PPQ as f64 + looped;
        let want = start + t as f64 / spt / PPQ as f64;
        assert!((song - want).abs() < 1e-3, "at {t}: {song} vs {want}");
    }
}
