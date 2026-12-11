use super::tone::*;
use std::f64::consts::TAU;

const SR: f64 = 48000.0;

fn sine(hz: f64, amp: f64, n: usize) -> Vec<f32> {
    (0..n).map(|i| (amp * (TAU * hz * i as f64 / SR).sin()) as f32).collect()
}

fn noise(n: usize) -> Vec<f32> {
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    (0..n)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f32 / (1u64 << 52) as f32 - 1.0
        })
        .collect()
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

/// Rms of the output over the second half of `x`, so the filter has settled.
fn boosted(hz: f64, amp: f64, amount: f32) -> Vec<f32> {
    let mut b = LowBoost::new(SR);
    let y: Vec<f32> = sine(hz, amp, 48000).into_iter().map(|v| b.tick(v, amount)).collect();
    y[24000..].to_vec()
}

fn distinct(x: &[f32]) -> usize {
    let mut v: Vec<u32> = x.iter().map(|f| (f + 0.0).to_bits()).collect(); // + 0.0 folds -0.0 into 0.0
    v.sort_unstable();
    v.dedup();
    v.len()
}

/// Average length of runs of equal consecutive samples.
fn mean_run(x: &[f32]) -> f64 {
    let runs = 1 + x.windows(2).filter(|w| w[0] != w[1]).count();
    x.len() as f64 / runs as f64
}

#[test]
fn low_boost_off_is_exact() {
    let mut b = LowBoost::new(SR);
    for v in sine(1000.0, 0.7, 4800) {
        assert_eq!(b.tick(v, 0.0), v);
    }
}

#[test]
fn low_boost_lifts_lows_more_than_highs() {
    let amp = 0.05;
    let low = rms(&boosted(60.0, amp, 0.5)) / rms(&sine(60.0, amp, 48000)[24000..]);
    let high = rms(&boosted(5000.0, amp, 0.5)) / rms(&sine(5000.0, amp, 48000)[24000..]);
    assert!(low / high > 1.5, "low gain {low}, high gain {high}");
}

#[test]
fn low_boost_distorts_at_full() {
    let y = boosted(60.0, 0.8, 1.0);
    let peak = y.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    // tanh(d*y)/tanh(d) passes 1 by a hair when the shelf pushes y past 1 (about 0.07% here).
    assert!(peak <= 1.001, "peak {peak}");
    let crest = peak as f64 / rms(&y);
    assert!(crest < 1.3, "crest {crest}");
}

#[test]
fn decimator_off_is_exact() {
    let mut d = Decimator::new(SR);
    for v in noise(4800) {
        assert_eq!(d.tick(v, 0.0, 0.0), v);
    }
}

#[test]
fn fewer_bits_means_fewer_levels() {
    let ramp: Vec<f32> = (0..48000).map(|i| i as f32 / 24000.0 - 1.0).collect();
    let run = |bits: f32| -> Vec<f32> {
        let mut d = Decimator::new(SR);
        ramp.iter().map(|v| d.tick(*v, 0.0, bits)).collect()
    };
    let full = distinct(&run(1.0));
    let half = distinct(&run(0.5));
    assert!(full <= 5, "{full} levels at bits 1.0");
    assert!(half > full && half < 1000, "{half} levels at bits 0.5");
}

#[test]
fn lower_rate_holds_samples() {
    for (sr, want, tol) in [(48000.0, 96.0, 2.0), (96000.0, 192.0, 4.0)] {
        let mut d = Decimator::new(sr);
        let y: Vec<f32> = noise(sr as usize).into_iter().map(|v| d.tick(v, 1.0, 0.0)).collect();
        let run = mean_run(&y);
        assert!((run - want).abs() <= tol, "mean run {run} at {sr} Hz, wanted {want}");
    }
}

#[test]
fn decimator_stays_bounded() {
    let mut d = Decimator::new(SR);
    for v in sine(440.0, 1.0, 48000) {
        let y = d.tick(v, 1.0, 1.0);
        assert!(y.is_finite() && y.abs() <= 1.0, "{y}");
    }
}

#[test]
fn low_boost_is_continuous_at_zero() {
    let amp = 0.1;
    let gain = rms(&boosted(1000.0, amp, 0.001)) / rms(&sine(1000.0, amp, 48000)[24000..]);
    assert!((gain - 1.0).abs() < 0.01, "gain {gain} at amount 0.001");
}

#[test]
fn low_boost_does_not_click_when_it_leaves_zero() {
    let n = SR as usize;
    let x = sine(60.0, 0.5, 3 * n);
    let mut b = LowBoost::new(SR);
    let y: Vec<f32> = x.iter().enumerate().map(|(i, v)| b.tick(*v, if (n..2 * n).contains(&i) { 0.0 } else { 0.5 })).collect();
    let step = |r: std::ops::Range<usize>| r.map(|i| (y[i] - y[i - 1]).abs()).fold(0.0f32, f32::max);
    let steady = step(n / 2..n);
    let back = step(2 * n..2 * n + 4800);
    assert!(back <= 1.5 * steady, "step {back} at the re-enable, {steady} steady");
}
