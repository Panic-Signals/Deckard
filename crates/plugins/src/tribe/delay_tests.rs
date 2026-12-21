use super::delay::*;
use std::f64::consts::TAU;

fn noise(n: usize, amp: f32) -> Vec<f32> {
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            ((s >> 11) as f32 / (1u64 << 52) as f32 - 1.0) * amp
        })
        .collect()
}

/// Feeds `(1.0, 0.0)` once, then zeros; returns both sides.
fn impulse(sr: f64, depth: f32, seconds: f64, n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut d = CrossDelay::new(sr);
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for i in 0..n {
        let (a, b) = d.tick(if i == 0 { 1.0 } else { 0.0 }, 0.0, depth, seconds);
        l.push(a);
        r.push(b);
    }
    (l, r)
}

fn peak_index(x: &[f32], from: usize, to: usize) -> usize {
    (from..to).max_by(|&a, &b| x[a].abs().total_cmp(&x[b].abs())).unwrap()
}

fn peak_in(x: &[f32], from: usize, to: usize) -> f32 {
    x[from..to].iter().fold(0.0, |m, v| m.max(v.abs()))
}

#[test]
fn sync_table_is_in_steps() {
    assert_eq!(synced_seconds(5, 120.0), 0.125);
    assert_eq!(synced_seconds(15, 120.0), 1.0);
    assert_eq!(synced_seconds(15, 40.0), 1.5);
}

#[test]
fn sync_survives_a_zero_tempo() {
    for i in 0..16 {
        assert_eq!(synced_seconds(i, 0.0), synced_seconds(i, 120.0));
        assert_eq!(synced_seconds(i, -5.0), synced_seconds(i, 120.0));
    }
    let s = synced_seconds(15, 1.0);
    assert!(s.is_finite() && (0.005..=2.0).contains(&s), "{s}");
}

#[test]
fn off_is_exact() {
    let (l, r) = (noise(5000, 1.0), noise(5000, 0.7));
    let mut d = CrossDelay::new(48000.0);
    for (a, b) in l.iter().zip(&r) {
        assert_eq!(d.tick(*a, *b, 0.0, 0.1), (*a, *b));
    }
}

#[test]
fn delay_time_is_in_ms_at_any_rate() {
    for sr in [44100.0, 48000.0, 96000.0] {
        let want = (0.1 * sr) as usize;
        let (l, _) = impulse(sr, 0.5, 0.1, want + 100);
        let at = peak_index(&l, 10, want + 100);
        assert!(at.abs_diff(want) <= 2, "sr {sr}: echo at {at}, wanted {want}");
    }
}

#[test]
fn echoes_cross_sides() {
    let sr = 48000.0;
    let t = (0.1 * sr) as usize;
    let (l, r) = impulse(sr, 0.8, 0.1, 4 * t);
    let win = |k: usize| (k * t - 3, k * t + 3);
    let (a, b) = win(1);
    assert!(peak_in(&l, a, b) > 0.1 && peak_in(&r, a, b) < 1e-6);
    let (a, b) = win(2);
    assert!(peak_in(&r, a, b) > 0.1 && peak_in(&l, a, b) < 1e-6);
    let (a, b) = win(3);
    assert!(peak_in(&l, a, b) > 0.05 && peak_in(&r, a, b) < 1e-6);
}

#[test]
fn full_depth_is_stable() {
    let sr = 48000.0;
    let n = 20 * sr as usize;
    let mut d = CrossDelay::new(sr);
    let (mut worst, mut first, mut last) = (0.0f32, 0.0f32, 0.0f32);
    for (i, x) in noise(n, 0.5).into_iter().chain(vec![0.0; n]).enumerate() {
        let (a, b) = d.tick(x, -x, 1.0, 0.05);
        assert!(a.is_finite() && b.is_finite());
        worst = worst.max(a.abs()).max(b.abs());
        if i >= n && i < n + sr as usize {
            first = first.max(a.abs()).max(b.abs());
        }
        if i >= 2 * n - sr as usize {
            last = last.max(a.abs()).max(b.abs());
        }
    }
    assert!(worst < 8.0, "{worst}");
    assert!(last < first, "last {last} first {first}");
}

#[test]
fn changing_time_glides() {
    let sr = 48000.0;
    let mut d = CrossDelay::new(sr);
    let (mut y, step) = (Vec::new(), 2 * sr as usize);
    for i in 0..2 * step {
        let x = (0.5 * (TAU * 440.0 * i as f64 / sr).sin()) as f32;
        let (a, _) = d.tick(x, x, 0.5, if i < step { 0.2 } else { 0.1 });
        y.push(a);
    }
    let jump = |r: std::ops::Range<usize>| r.map(|n| (y[n] - y[n - 1]).abs()).fold(0.0, f32::max);
    let before = jump(step / 2..step);
    let after = jump(step..2 * step);
    assert!(after <= 2.0 * before, "before {before} after {after}");
}

#[test]
fn reset_clears_the_tail() {
    let mut d = CrossDelay::new(48000.0);
    d.tick(1.0, 1.0, 0.8, 0.01);
    for _ in 0..100 {
        d.tick(0.0, 0.0, 0.8, 0.01);
    }
    d.reset();
    for _ in 0..2000 {
        assert_eq!(d.tick(0.0, 0.0, 0.8, 0.01), (0.0, 0.0));
    }
}

#[test]
fn sync_survives_any_tempo() {
    for tempo in [f64::INFINITY, f64::NAN, f64::NEG_INFINITY, 1e300, 1e-300, 5e-324, f64::MIN_POSITIVE] {
        for i in 0..16 {
            let s = synced_seconds(i, tempo);
            assert!(s.is_finite() && s > 0.0 && s <= MAX_SECONDS, "{tempo} BPM, step {i}: {s}");
        }
    }
}

#[test]
fn sync_index_is_clamped() {
    assert_eq!(synced_seconds(16, 120.0), synced_seconds(15, 120.0));
    assert_eq!(synced_seconds(usize::MAX, 120.0), synced_seconds(15, 120.0));
}

#[test]
fn a_dead_tail_is_exactly_zero() {
    let sr = 48000.0;
    let mut d = CrossDelay::new(sr);
    d.tick(1.0, 0.0, 1.0, 0.01);
    for _ in 0..60 * sr as usize {
        d.tick(0.0, 0.0, 1.0, 0.01);
    }
    for line in d.lines() {
        assert!(line.iter().all(|v| v.to_bits() == 0), "{:e}", line.iter().fold(0.0f32, |m, v| m.max(v.abs())));
    }
}
