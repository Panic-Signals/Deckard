//! The Looper's tape: the loop, its heads, the three ways a pass meets it, and the motor.

use crate::looper_tape::{FADE_SECONDS, Mode, Motor, Tape, guess};

const SR: f64 = 48_000.0;

/// A tape holding `n` frames of `f(i)` on both sides, closed.
fn loop_of(n: usize, f: impl Fn(usize) -> f32) -> Tape {
    let mut t = Tape::new(SR, 4.0);
    for i in 0..n {
        assert!(t.record([f(i), f(i)]));
    }
    t.close(n);
    t
}

fn fade() -> usize {
    (FADE_SECONDS * SR) as usize
}

#[test]
fn the_bars_a_loop_is_taken_for() {
    assert_eq!(guess(8.0, 4.0), (4, 120.0));
    assert_eq!(guess(2.0, 4.0), (1, 120.0));
    let (bars, tempo) = guess(13.0, 4.0);
    assert_eq!(bars, 8);
    assert!((tempo - 147.692).abs() < 0.01, "{tempo}");
    // Three beats a bar: 6 s is 4 bars at 120.
    assert_eq!(guess(6.0, 3.0), (4, 120.0));
}

#[test]
fn a_recorded_loop_plays_back_and_wraps() {
    let n = 4_000;
    let mut t = loop_of(n, |i| i as f32 / n as f32);
    assert_eq!(t.len(), n);
    for round in 0..2 {
        for i in 0..n {
            let y = t.play(1.0);
            if i > fade() && i < n - fade() - 2 {
                assert!((y[0] - i as f32 / n as f32).abs() < 1e-4, "round {round} frame {i}: {}", y[0]);
            }
        }
    }
}

#[test]
fn the_seam_has_no_step() {
    let n = 4_000;
    let mut t = loop_of(n, |_| 1.0);
    let mut last = t.play(1.0)[0];
    for _ in 0..3 * n {
        let y = t.play(1.0)[0];
        assert!((y - last).abs() < 0.05, "a step of {}", y - last);
        last = y;
    }
}

/// One time round dubbing `x` into a loop of 0.25, then what the loop holds in its middle.
fn dubbed(mode: Mode, keep: f32) -> f32 {
    let n = 4_000;
    let mut t = loop_of(n, |_| 0.25);
    for _ in 0..n {
        t.dub([0.5, 0.5], mode, keep, 1.0, 1.0);
        t.play(1.0);
    }
    let mut out = vec![[0.0; 2]; n];
    assert_eq!(t.copy(0, &mut out), n);
    out[n / 2][0]
}

#[test]
fn overdub_adds_replace_overwrites_tape_fades() {
    assert!((dubbed(Mode::Overdub, 0.5) - 0.75).abs() < 1e-6);
    assert!((dubbed(Mode::Replace, 0.5) - 0.5).abs() < 1e-6);
    assert!((dubbed(Mode::Tape, 0.5) - 0.625).abs() < 1e-6);
    assert!((dubbed(Mode::Tape, 1.0) - 0.75).abs() < 1e-6, "no fade: an overdub");
}

#[test]
fn a_pass_fading_in_writes_less() {
    let n = 4_000;
    let mut t = loop_of(n, |_| 0.25);
    // (In the loop's middle: its ends are faded.)
    t.seek_now(2_000.0);
    t.dub([0.5, 0.5], Mode::Replace, 1.0, 0.5, 1.0);
    let mut out = [[0.0; 2]; 1];
    t.copy(2_000, &mut out);
    assert!((out[0][0] - 0.375).abs() < 1e-6, "half the old, half the new: {}", out[0][0]);
}

#[test]
fn the_rate_moves_the_head() {
    let n = 4_000;
    let mut t = loop_of(n, |i| (i as f32 * 0.01).sin());
    t.seek_now(1_000.0);
    t.play(2.0);
    assert!((t.place() - 1_002.0).abs() < 1e-9);
    t.play(0.5);
    assert!((t.place() - 1_002.5).abs() < 1e-9);
    // Between two frames it reads between them.
    let y = t.play(1.0)[0];
    let want = (1_002.5f32 * 0.01).sin();
    assert!((y - want).abs() < 1e-3, "{y} for {want}");
}

#[test]
fn a_dub_at_double_speed_writes_every_frame_it_passes() {
    let n = 4_000;
    let mut t = loop_of(n, |_| 0.0);
    t.seek_now(1_000.0);
    for _ in 0..10 {
        t.dub([1.0, 1.0], Mode::Replace, 1.0, 1.0, 2.0);
        t.play(2.0);
    }
    let mut out = [[0.0; 2]; 22];
    t.copy(999, &mut out);
    assert_eq!(out[0][0], 0.0);
    assert!(out[1..21].iter().all(|f| f[0] == 1.0), "{out:?}");
    assert_eq!(out[21][0], 0.0);
}

#[test]
fn a_seek_fades_across() {
    let n = 8_000;
    let mut t = loop_of(n, |i| if i < n / 2 { 0.0 } else { 1.0 });
    t.seek_now(1_000.0);
    t.play(1.0);
    t.seek(6_000.0);
    let mut last = 0.0;
    for _ in 0..2 * fade() {
        let y = t.play(1.0)[0];
        assert!((y - last).abs() < 0.05, "a step of {}", y - last);
        last = y;
    }
    assert!((last - 1.0).abs() < 1e-6, "arrived: {last}");
}

#[test]
fn the_tape_fills_and_is_copied_and_loaded() {
    let mut t = Tape::new(SR, 0.01);
    let cap = t.capacity();
    assert_eq!(cap, 480);
    for i in 0..cap {
        assert!(t.record([i as f32, 0.0]));
    }
    assert!(!t.record([0.0, 0.0]), "full");
    // (Open still: not a loop until closed.)
    assert_eq!(t.len(), 0);
    let frames: Vec<[f32; 2]> = (0..300).map(|i| [i as f32, -(i as f32)]).collect();
    t.load(&frames);
    assert_eq!(t.len(), 300);
    let mut got = Vec::new();
    let mut part = [[0.0; 2]; 100];
    let mut at = 0;
    loop {
        let k = t.copy(at, &mut part);
        if k == 0 {
            break;
        }
        got.extend_from_slice(&part[..k]);
        at += k;
    }
    assert_eq!(got, frames);
    t.clear();
    assert_eq!(t.len(), 0);
    assert_eq!(t.play(1.0), [0.0, 0.0]);
}

#[test]
fn the_peaks_follow_the_loop() {
    let n = 4_000;
    let t = loop_of(n, |i| if i < n / 2 { 0.1 } else { -0.8 });
    let mut peaks = Vec::new();
    t.peaks(8, &mut peaks);
    assert_eq!(peaks.len(), 8);
    assert!(peaks[1].1 > 0.09 && peaks[1].0 >= 0.0, "{:?}", peaks[1]);
    assert!(peaks[6].0 < -0.79 && peaks[6].1 <= 0.0, "{:?}", peaks[6]);
}

#[test]
fn the_motor_glides_to_its_speed() {
    let mut m = Motor::new(SR);
    let mut last = m.next(1.0, 0.5, 0.0);
    assert!((last - 1.0).abs() < 1e-9, "starts at rest speed: {last}");
    for _ in 0..(3.0 * SR) as usize {
        let r = m.next(2.0, 0.5, 0.0);
        assert!(r > last && r - last < 0.01, "from {last} to {r}");
        last = r;
    }
    assert!((last - 2.0).abs() < 0.02, "arrived: {last}");
}

#[test]
fn the_motor_warbles_a_little() {
    let mut m = Motor::new(SR);
    let rates: Vec<f64> = (0..(4.0 * SR) as usize).map(|_| m.next(1.0, 0.0, 1.0)).collect();
    let (lo, hi) = rates.iter().fold((f64::MAX, f64::MIN), |(lo, hi), &r| (lo.min(r), hi.max(r)));
    assert!(lo > 0.96 && hi < 1.04, "{lo}..{hi}");
    assert!(hi - lo > 0.02, "it moves: {lo}..{hi}");
    // Without warble it is steady.
    let mut m = Motor::new(SR);
    assert!((0..1000).all(|_| (m.next(1.0, 0.0, 0.0) - 1.0).abs() < 1e-12));
}
