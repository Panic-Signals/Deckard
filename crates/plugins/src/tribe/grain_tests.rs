use super::grain::*;
use std::f64::consts::TAU;

const SR: f64 = 48000.0;

fn sine(hz: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.8 * (TAU * hz * i as f64 / SR).sin()) as f32).collect()
}

/// A hit, then `x` through the shifter at this balance and slice length (seconds).
fn run(x: &[f32], balance: f32, grain: f64) -> Vec<f32> {
    let mut g = GrainShifter::new(SR);
    g.hit();
    x.iter().map(|&v| g.tick(v, balance, grain)).collect()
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

/// A slice is half the interval, as recorded at 120 BPM: 62.5 ms at Speed 64 of 127 and 31.25 ms at
/// 107. The longest is 4 s.
#[test]
fn a_slice_is_half_the_interval() {
    assert!((grain_seconds(64.0 / 127.0, 120.0) - 0.0625).abs() < 1e-12);
    assert!((grain_seconds(107.0 / 127.0, 120.0) - 0.03125).abs() < 1e-12);
    assert!((grain_seconds(30.0 / 127.0, 120.0) - 0.25).abs() < 1e-12);
    assert!((grain_seconds(64.0 / 127.0, 60.0) - 0.125).abs() < 1e-12);
    assert_eq!(grain_seconds(0.0, 120.0), 4.0);
    assert_eq!(grain_seconds(0.0, 1.0), 4.0);
}

#[test]
fn balance_zero_changes_nothing() {
    let x = sine(220.0, 24_000);
    assert_eq!(run(&x, 0.0, 0.01), x);
}

/// The cycle as recorded: with a slice of 62.5 ms (3000 samples), the first is heard as it is
/// recorded and repeats four times, the sixth is a new recording that repeats twice, and the ninth
/// starts the cycle again.
#[test]
fn the_first_and_sixth_slices_are_recorded() {
    // A ramp, so every sample says where it came from.
    let x: Vec<f32> = (0..30_000).map(|i| i as f32).collect();
    let y = run(&x, 1.0, 0.0625);
    let slice = |n: usize| &y[3000 * n..3000 * (n + 1)];
    for n in 0..5 {
        assert_eq!(slice(n), &x[..3000], "slice {n}");
    }
    for n in 5..8 {
        assert_eq!(slice(n), &x[15_000..18_000], "slice {n}");
    }
    assert_eq!(slice(8), &x[24_000..27_000]);
    assert_eq!(slice(9), &x[24_000..27_000]);
}

/// Half way between the plain voice and the slices, as the recording's three Balance settings showed.
#[test]
fn balance_crossfades() {
    let x: Vec<f32> = (0..12_000).map(|i| i as f32).collect();
    let (wet, half) = (run(&x, 1.0, 0.0625), run(&x, 0.5, 0.0625));
    assert!(half.iter().zip(&x).zip(&wet).all(|((h, d), w)| *h == d + (w - d) * 0.5));
}

/// The loop is cut hard: the join jumps from the end of the slice to its start.
#[test]
fn the_loop_is_not_faded() {
    let x = sine(130.0, 12_000);
    let y = run(&x, 1.0, 0.01);
    assert_eq!((y[479], y[480]), (x[479], x[0]));
    assert!((y[480] - y[479]).abs() > 0.3);
}

#[test]
fn the_slice_repeats_after_the_sound_has_gone() {
    // 10 ms of tone, then silence: the 10 ms slice plays five times, then the next recording is silent.
    let mut x = sine(440.0, 480);
    x.resize(12_000, 0.0);
    let y = run(&x, 1.0, 0.01);
    assert_eq!(y[1920..2400], x[..480]);
    assert!(y[2400..3840].iter().all(|v| *v == 0.0), "it rang past the next recording");
}

#[test]
fn a_hit_restarts_the_cycle() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    // Part way into a repeated slice of silence.
    assert!((0..1000).all(|_| g.tick(0.0, 1.0, 0.01) == 0.0));
    g.hit();
    let x = sine(440.0, 480);
    let mut y: Vec<f32> = x.iter().map(|&v| g.tick(v, 1.0, 0.01)).collect();
    y.extend((0..480).map(|_| g.tick(0.0, 1.0, 0.01)));
    assert_eq!(y[480..], x[..]);
}

/// A change of Speed is taken up at the next slice, and no length (zero, huge, not a number) breaks it.
#[test]
fn any_slice_length_is_safe() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    for (i, grain) in [0.0, f64::NAN, -1.0, 1e9, f64::INFINITY, 0.001].into_iter().cycle().take(400_000).enumerate() {
        assert!(g.tick((i % 7) as f32, 1.0, grain).is_finite());
    }
}

#[test]
fn reset_forgets_the_slice() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    for v in sine(440.0, 960) {
        g.tick(v, 1.0, 0.01);
    }
    g.reset();
    g.hit();
    // The first slice records the silence going in; the ones after it would replay anything kept.
    assert!((0..4800).all(|_| g.tick(0.0, 1.0, 0.01) == 0.0));
}
