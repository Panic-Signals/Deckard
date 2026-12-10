use super::grain::*;
use std::f64::consts::TAU;

const SR: f64 = 48000.0;

fn sine(hz: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.8 * (TAU * hz * i as f64 / SR).sin()) as f32).collect()
}

/// A hit, then `x` through the shifter at this balance, interval and grain length (seconds).
fn run(x: &[f32], balance: f32, interval: f64, grain: f64) -> Vec<f32> {
    let mut g = GrainShifter::new(SR);
    g.hit();
    x.iter().map(|&v| g.tick(v, balance, interval, grain)).collect()
}

#[test]
fn the_speed_table() {
    for (position, steps) in [(0, 128.0), (1, 128.0), (2, 32.0), (9, 16.0), (13, 12.0), (21, 8.0), (25, 6.0), (33, 4.0), (37, 3.0)] {
        assert_eq!(interval_steps(position as f64 / 127.0), steps, "position {position}");
    }
    assert!((interval_steps(40.0 / 127.0) - 8.0 / 3.0).abs() < 1e-12);
    assert_eq!(interval_steps(49.0 / 127.0), 2.0);
    assert!((interval_steps(52.0 / 127.0) - 4.0 / 3.0).abs() < 1e-12);
    assert_eq!(interval_steps(54.0 / 127.0), 1.0);
    assert_eq!(interval_steps(83.0 / 127.0), 1.0);
    assert!((interval_steps(84.0 / 127.0) - 0.9).abs() < 1e-12);
    assert!((interval_steps(1.0) - 0.1).abs() < 1e-12);
}

#[test]
fn intervals_never_grow_as_speed_rises() {
    let steps: Vec<f64> = (0..=127).map(|s| interval_steps(s as f64 / 127.0)).collect();
    assert!(steps.windows(2).all(|w| w[1] <= w[0]));
    let grains: Vec<f64> = (0..=127).map(|s| grain_seconds(s as f64 / 127.0)).collect();
    assert!(grains.windows(2).all(|w| w[1] < w[0]));
    assert!((grains[0] - 0.1).abs() < 1e-12 && (grains[127] - 0.002).abs() < 1e-12);
}

#[test]
fn a_step_follows_the_tempo() {
    assert!((interval_seconds(0.5, 120.0) - 0.125).abs() < 1e-12);
    assert!((interval_seconds(0.5, 60.0) - 0.25).abs() < 1e-12);
    assert!(interval_seconds(0.5, f64::MAX) > 0.0);
    // A missing tempo counts as 120, as it does for the delay.
    for broken in [0.0, -5.0, f64::NAN] {
        assert!((interval_seconds(0.5, broken) - 0.125).abs() < 1e-12, "{broken}");
    }
}

#[test]
fn balance_zero_changes_nothing() {
    let x = sine(220.0, 24_000);
    assert_eq!(run(&x, 0.0, 0.125, 0.01), x);
}

#[test]
fn the_grain_repeats_after_the_sound_has_gone() {
    // 10 ms of tone, then silence; a 10 ms grain keeps playing until the next recording at 125 ms.
    let mut x = sine(440.0, 480);
    x.resize(12_000, 0.0);
    let y = run(&x, 1.0, 0.125, 0.01);
    let loud = |from: usize| y[from..from + 480].iter().map(|v| v.abs()).fold(0.0, f32::max);
    assert!(loud(480) > 0.5 && loud(4800) > 0.5, "the grain stopped");
    // Each pass is the same as the one before.
    assert_eq!(y[960..1440], y[1440..1920]);
    // The next recording caught silence.
    assert!(y[6100..].iter().all(|v| *v == 0.0), "it rang past the next recording");
}

#[test]
fn a_hit_restarts_the_recording() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    let quiet: Vec<f32> = (0..1000).map(|_| g.tick(0.0, 1.0, 10.0, 0.01)).collect();
    assert!(quiet.iter().all(|v| *v == 0.0));
    g.hit();
    let x = sine(440.0, 480);
    let mut y: Vec<f32> = x.iter().map(|&v| g.tick(v, 1.0, 10.0, 0.01)).collect();
    y.extend((0..480).map(|_| g.tick(0.0, 1.0, 10.0, 0.01)));
    assert!(y[480..].iter().any(|v| v.abs() > 0.5), "the hit's grain isn't playing");
}

#[test]
fn the_loop_does_not_click() {
    // A slow wave cut mid-swing: without the fades the loop point would jump by most of its height.
    let x = sine(130.0, 12_000);
    let y = run(&x, 1.0, 0.125, 0.01);
    let jump = y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    assert!(jump < 0.1, "a jump of {jump}");
}

#[test]
fn a_grain_never_outlasts_its_interval() {
    // A 100 ms grain asked of a 5 ms interval: every 5 ms is a fresh recording, so silence stays silent.
    let mut x = sine(440.0, 240);
    x.resize(4800, 0.0);
    let y = run(&x, 1.0, 0.005, 0.1);
    assert!(y[480..].iter().all(|v| *v == 0.0));
}

#[test]
fn reset_forgets_the_grain() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    for v in sine(440.0, 960) {
        g.tick(v, 1.0, 10.0, 0.01);
    }
    g.reset();
    assert!((0..960).all(|_| g.tick(0.0, 1.0, 10.0, 0.01) == 0.0));
}
