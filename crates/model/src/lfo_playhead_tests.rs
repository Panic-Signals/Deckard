//! The picture with a playhead ([`Lfo::picture_around`]).

use crate::lfo::{Lfo, PLAYHEAD, Shape};

/// The sample at the playhead is the LFO's value now, whatever the shape, and a stepped
/// wave changes there exactly when its step does.
#[test]
fn the_wave_at_the_playhead_is_the_value_now() {
    let n = 480;
    let at = (n as f32 * PLAYHEAD) as usize;
    for shape in [Shape::Sine, Shape::Square, Shape::Random] {
        let l = Lfo { shape, ..Lfo::new(1) };
        for now in [0.0, 0.3, 1.75, 12.4] {
            let pic = l.picture_around(n, now);
            assert!((pic[at] - l.picture_value(now)).abs() < 0.02, "{shape:?} at {now}: {} vs {}", pic[at], l.picture_value(now));
        }
    }
    // Quantized to four steps a cycle: the value at the playhead holds through a step
    // and is the next step's once the cycle passes into it.
    let l = Lfo { quantize: 4, ..Lfo::new(1) };
    assert_eq!(l.picture_value(0.26), l.picture_value(0.49));
    assert_ne!(l.picture_value(0.49), l.picture_value(0.51));
    assert_eq!(l.picture_around(n, 0.26)[at], l.picture_around(n, 0.49)[at]);
    assert_ne!(l.picture_around(n, 0.49)[at], l.picture_around(n, 0.51)[at]);
}

/// On the clock an LFO runs at its own rate: a synced quarter-note cycle takes a beat,
/// a free one its hertz.
#[test]
fn the_clock_runs_at_the_lfos_rate() {
    let free = Lfo { sync: false, hz: 2.0, ..Lfo::new(1) };
    assert!((free.clock_cycles(1.5, 120.0) - 3.0).abs() < 1e-9);
    let synced = Lfo { sync: true, ..Lfo::new(1) };
    let a = synced.clock_cycles(1.0, 120.0);
    assert!((synced.clock_cycles(1.0, 240.0) - 2.0 * a).abs() < 1e-9, "twice the tempo, twice as far");
}

/// An envelope's picture is its shape, wherever the clock is.
#[test]
fn an_envelope_has_no_playhead() {
    let e = Lfo { env: true, ..Lfo::new(1) };
    assert_eq!(e.picture_around(64, 0.0), e.picture_around(64, 5.5));
}

/// The smear: with no travel each column holds the wave within it; with travel it holds
/// everything that passed, so it is at least as tall and still holds the wave now.
#[test]
fn a_travelling_wave_smears_over_what_passed() {
    let n = 240;
    let l = Lfo { shape: Shape::Saw, ..Lfo::new(1) };
    let now = 3.3;
    let (still, line) = (l.picture_smear(n, now, 0.0), l.picture_around(n, now));
    let moving = l.picture_smear(n, now, 0.1);
    assert_eq!((still.len(), moving.len()), (n, n));
    for i in 0..n {
        let (lo, hi) = still[i];
        assert!(lo <= line[i] + 1e-4 && line[i] <= hi + 1e-4, "column {i}: {lo}..{hi} holds {}", line[i]);
        assert!(moving[i].0 <= lo + 1e-4 && moving[i].1 >= hi - 1e-4, "column {i} only grows");
    }
    let tall = |band: &[(f32, f32)]| band.iter().map(|(lo, hi)| hi - lo).sum::<f32>();
    assert!(tall(&moving) > tall(&still) * 3.0, "a tenth of a cycle's travel is a thick band");
    // A square wave standing still: flat columns but for its edges.
    let sq = Lfo { shape: Shape::Square, ..Lfo::new(1) };
    let flat = sq.picture_smear(n, now, 0.0).iter().filter(|(lo, hi)| hi - lo < 0.01).count();
    assert!(flat > n * 9 / 10, "{flat}");
    // An envelope does not travel.
    let env = Lfo { env: true, ..Lfo::new(1) };
    assert_eq!(env.picture_smear(n, 0.0, 0.0), env.picture_smear(n, 5.0, 2.0));
}
