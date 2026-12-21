use super::grain::*;
use std::f64::consts::TAU;

const SR: f64 = 48000.0;
/// Seconds in a 16th-note step at 120 BPM: 6000 samples.
const STEP: f64 = 0.125;
/// A 480-sample slice and a 1920-sample interval at `STEP`.
const SHORT: Setting = Setting { slice: 0.08, interval: 0.32 };

fn at(position: usize) -> Setting {
    setting(position as f64 / 127.0)
}

fn sine(hz: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (0.8 * (TAU * hz * i as f64 / SR).sin()) as f32).collect()
}

/// Every sample says where it came from.
fn ramp(n: usize) -> Vec<f32> {
    (0..n).map(|i| i as f32).collect()
}

/// A hit, then `x` through the shifter at this balance and setting, at 120 BPM.
fn run(x: &[f32], balance: f32, setting: Setting) -> Vec<f32> {
    let mut g = GrainShifter::new(SR);
    g.hit();
    x.iter().map(|&v| g.tick(v, balance, setting, STEP)).collect()
}

/// Samples a join's glide lasts at `SR`, for slices of twice that or more.
const GLIDE: usize = 240;

/// The recording: slice length and the first recordings after the hit, in milliseconds at 120 BPM,
/// for each of the Speeds it holds.
#[test]
fn every_speed_records_when_the_recording_does() {
    let rows: [(&[usize], f64, &[f64]); 15] = [
        (&[0, 4, 8], 500.0, &[0.0, 2500.0, 4000.0]),
        (&[12, 16], 500.0, &[0.0, 1250.0, 1500.0, 2750.0]),
        (&[20, 24, 28], 250.0, &[0.0, 1250.0, 2000.0, 3250.0]),
        (&[32, 36], 187.5, &[0.0, 1187.5, 2000.0, 3187.5]),
        (&[40, 41, 44, 48], 125.0, &[0.0, 625.0, 1000.0, 1625.0]),
        (&[52, 56], 93.75, &[0.0, 593.75, 1000.0, 1593.75]),
        (&[60, 63, 64, 68], 62.5, &[0.0, 312.5, 500.0, 812.5]),
        (&[72, 76], 46.875, &[0.0, 296.875, 500.0, 796.875]),
        (&[80, 84, 88], 39.0625, &[0.0, 414.0625, 750.0, 1164.0625]),
        (&[92, 96, 98], 31.25, &[0.0, 281.25, 500.0, 781.25]),
        (&[100], 31.25, &[0.0, 156.25, 250.0, 406.25]),
        (&[104], 125.0 / 6.0, &[0.0, 145.83, 250.0, 395.83]),
        (&[108, 112, 116], 15.625, &[0.0, 140.625, 250.0, 390.625]),
        (&[120], 7.8125, &[0.0, 132.8125, 250.0, 382.8125]),
        (&[124, 127], 3.90625, &[0.0, 128.90625, 250.0, 378.90625]),
    ];
    let x = ramp(6 * 48_000);
    for (positions, slice, recordings) in rows {
        for &p in positions {
            assert!((at(p).slice * 125.0 - slice).abs() < 1e-9, "position {p}");
            let y = run(&x, 1.0, at(p));
            let len = (slice * 48.0).round() as usize;
            for (n, ms) in recordings.iter().enumerate() {
                // The ends of slices are clear of the glides. A recording is heard live, then repeats.
                let found = (0..5).map(|d| (ms * 48.0).round() as usize + d).any(|s| {
                    let s = s.saturating_sub(2);
                    let cut = recordings.get(n + 1).is_some_and(|next| next * 48.0 < (s + 2 * len) as f64);
                    y[s + len - 1] == x[s + len - 1] && (cut || s + 2 * len > y.len() || y[s + 2 * len - 1] == x[s + len - 1])
                });
                assert!(found, "position {p}: nothing recorded at {ms} ms");
            }
        }
    }
}

#[test]
fn a_step_follows_the_tempo() {
    assert!((step_seconds(120.0) - 0.125).abs() < 1e-12);
    assert!((step_seconds(60.0) - 0.25).abs() < 1e-12);
    assert!(step_seconds(f64::MAX) > 0.0);
    // A missing tempo counts as 120, as it does for the delay.
    for broken in [0.0, -5.0, f64::NAN] {
        assert!((step_seconds(broken) - 0.125).abs() < 1e-12, "{broken}");
    }
}

#[test]
fn balance_zero_changes_nothing() {
    let x = sine(220.0, 24_000);
    assert_eq!(run(&x, 0.0, SHORT), x);
}

/// At the middle Speed a slice (3000 samples) plays five times, the next three times, and the cycle
/// starts again.
#[test]
fn a_slice_loops_until_the_next_recording() {
    let x = ramp(30_000);
    let y = run(&x, 1.0, at(64));
    assert_eq!(y[..3000], x[..3000], "the drum's attack is left alone");
    // Each slice after its glide.
    for (n, from) in [0, 0, 0, 0, 0, 15_000, 15_000, 15_000, 24_000, 24_000].into_iter().enumerate() {
        assert_eq!(y[3000 * n + GLIDE..3000 * (n + 1)], x[from + GLIDE..from + 3000], "slice {n}");
    }
}

/// At positions 10 to 17 the interval isn't a whole number of slices: the second recording cuts the
/// loop off in the middle, and is itself cut off by the next cycle.
#[test]
fn a_recording_cuts_the_loop_off() {
    let x = ramp(100_000);
    let y = run(&x, 1.0, at(16));
    assert_eq!(y[59_999], x[11_999]);
    assert_eq!(y[60_000 + GLIDE..72_000], x[60_000 + GLIDE..72_000]);
    assert_eq!(y[72_000 + GLIDE..96_000], x[72_000 + GLIDE..96_000]);
    assert_eq!(y[96_000 + GLIDE], x[72_000 + GLIDE]);
}

/// Half way between the plain voice and the slices.
#[test]
fn balance_crossfades() {
    let x = ramp(12_000);
    let (wet, half) = (run(&x, 1.0, SHORT), run(&x, 0.5, SHORT));
    assert!(half.iter().zip(&x).zip(&wet).all(|((h, d), w)| *h == d + (w - d) * 0.5));
}

/// No join clicks, at any Speed and wherever it cuts the wave, recordings included: the steps between
/// samples stay close to the wave's own. Hard cuts of this wave jump by up to 1.6.
#[test]
fn the_joins_do_not_click() {
    let x = sine(70.0, 5 * 48_000);
    let step = |y: &[f32]| y.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0, f32::max);
    for p in 0..=127 {
        let most = step(&run(&x, 1.0, at(p)));
        assert!(most < 0.04, "position {p}: a step of {most}");
    }
}

#[test]
fn the_slice_repeats_after_the_sound_has_gone() {
    // 10 ms of tone, then silence: the slice plays five times, then the next recording is silent.
    let mut x = sine(440.0, 480);
    x.resize(12_000, 0.0);
    let y = run(&x, 1.0, SHORT);
    assert_eq!(y[1920 + GLIDE..2400], x[GLIDE..480]);
    assert!(y[2400 + GLIDE..3840].iter().all(|v| *v == 0.0), "it rang past the next recording");
}

#[test]
fn a_hit_restarts_the_cycle() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    // Part way into a repeated slice of silence.
    assert!((0..1000).all(|_| g.tick(0.0, 1.0, SHORT, STEP) == 0.0));
    g.hit();
    let x = sine(440.0, 480);
    let mut y: Vec<f32> = x.iter().map(|&v| g.tick(v, 1.0, SHORT, STEP)).collect();
    y.extend((0..480).map(|_| g.tick(0.0, 1.0, SHORT, STEP)));
    assert_eq!(y[..480], x[..], "the second hit's attack is left alone");
    assert_eq!(y[480 + GLIDE..], x[GLIDE..]);
}

/// Turning Speed is heard at the next join, not seconds later when a slow cycle ends; a new tempo
/// waits for the next cycle.
#[test]
fn a_new_speed_starts_a_new_cycle() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    let x = ramp(12_000);
    let mut y: Vec<f32> = x[..700].iter().map(|&v| g.tick(v, 1.0, SHORT, STEP)).collect();
    y.extend(x[700..].iter().map(|&v| g.tick(v, 1.0, at(127), STEP)));
    assert_eq!(y[959], x[479]);
    // A slice of 188 samples, with a glide of 94.
    assert_eq!(y[960 + 94..1148], x[960 + 94..1148]);
    assert_eq!(y[1148 + 94..1336], x[960 + 94..1148]);

    let mut g = GrainShifter::new(SR);
    let y: Vec<f32> = x.iter().enumerate().map(|(i, &v)| g.tick(v, 1.0, SHORT, if i < 700 { STEP } else { 2.0 * STEP })).collect();
    assert_eq!(y[960 + GLIDE], x[GLIDE]);
    assert_eq!(y[3840 + 959], x[3840 + 959], "the new slice is twice as long");
    assert_eq!(y[3840 + 960 + GLIDE], x[3840 + GLIDE]);
}

/// No step length (zero, huge, not a number) breaks it.
#[test]
fn any_length_is_safe() {
    let mut g = GrainShifter::new(SR);
    for step in [0.0, f64::NAN, -1.0, 1e9, 1e300, 0.001] {
        for p in [0, 64, 127] {
            g.hit();
            for i in 0..200_000 {
                assert!(g.tick((i % 7) as f32, 1.0, at(p), step).is_finite());
            }
        }
    }
}

#[test]
fn reset_forgets_the_slice() {
    let mut g = GrainShifter::new(SR);
    g.hit();
    for v in sine(440.0, 960) {
        g.tick(v, 1.0, SHORT, STEP);
    }
    g.reset();
    // The first slice records the silence going in; the ones after it would replay anything kept.
    assert!((0..4800).all(|_| g.tick(0.0, 1.0, SHORT, STEP) == 0.0));
}
