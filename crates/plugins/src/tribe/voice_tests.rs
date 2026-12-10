use super::voice::*;

fn patch() -> Patch {
    Patch { wave: Wave::Sine, hz: 440.0, mod_type: ModType::Envelope, mod_hz: 10.0, mod_depth: 0.0, decay_s: 2.0 }
}

fn run(sr: f64, p: Patch, note: u8, n: usize) -> Vec<f32> {
    let mut v = Voice::new(sr);
    v.trigger(note, 1.0);
    (0..n).map(|_| v.tick(&p, 0.0)).collect()
}

/// Pitch of `x` from its upward zero crossings.
fn hz_of(x: &[f32], sr: f64) -> f64 {
    let ups = x.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
    ups as f64 * sr / x.len() as f64
}

/// Pitch between `from_ms` and `to_ms`.
fn hz_between(x: &[f32], sr: f64, from_ms: f64, to_ms: f64) -> f64 {
    hz_of(&x[(from_ms * sr / 1000.0) as usize..(to_ms * sr / 1000.0) as usize], sr)
}

/// Sharpness of the wave: the squared second difference, which a triangle's corners raise far above a sine's curve.
/// (The plain sum of absolute values comes out slightly lower for a triangle, so it can't tell them apart.)
fn roughness(x: &[f32]) -> f32 {
    x.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).powi(2)).sum()
}

/// Pitch from the span between the first and last upward crossing (exact to a fraction of a cycle).
fn tuned_hz(x: &[f32], sr: f64) -> f64 {
    let ups: Vec<usize> = (1..x.len()).filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0).collect();
    (ups.len() - 1) as f64 * sr / (ups[ups.len() - 1] - ups[0]) as f64
}

const SR: f64 = 48_000.0;

#[test]
fn silent_before_a_hit() {
    let mut v = Voice::new(SR);
    assert_eq!(v.tick(&patch(), 0.0), 0.0);
    assert!(!v.sounding());
}

#[test]
fn in_tune_at_any_sample_rate() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        let x = run(sr, patch(), 60, sr as usize / 2);
        assert!((tuned_hz(&x, sr) - 440.0).abs() < 2.0);
        let x = run(sr, patch(), 72, sr as usize / 2);
        assert!((tuned_hz(&x, sr) - 880.0).abs() < 4.0);
    }
}

#[test]
fn decays_to_silence() {
    let p = Patch { decay_s: 0.1, ..patch() };
    let x = run(SR, p, 60, SR as usize);
    let peak = x[..480].iter().fold(0.0f32, |a, b| a.max(b.abs()));
    assert!(peak > 0.5, "{peak}");
    // -60 dB falls exactly at decay_s, so check from 10 % past it.
    assert!(x[(0.11 * SR) as usize..].iter().all(|s| s.abs() < 1e-3 * peak));
    let mut v = Voice::new(SR);
    v.trigger(60, 1.0);
    for _ in 0..(0.2 * SR) as usize {
        v.tick(&p, 0.0);
    }
    assert!(!v.sounding());
}

#[test]
fn triangle_is_brighter_than_sine() {
    let sine = run(SR, patch(), 60, 4800);
    let tri = run(SR, Patch { wave: Wave::Triangle, ..patch() }, 60, 4800);
    assert!(roughness(&tri) > roughness(&sine));
}

#[test]
fn square_and_saw_are_brighter_than_triangle() {
    let tri = run(SR, Patch { wave: Wave::Triangle, ..patch() }, 60, 4800);
    for wave in [Wave::Square, Wave::Saw] {
        let x = run(SR, Patch { wave, ..patch() }, 60, 4800);
        assert!(roughness(&x) > roughness(&tri), "{wave:?}");
    }
}

#[test]
fn square_and_saw_play_in_tune_and_in_range() {
    for wave in [Wave::Square, Wave::Saw] {
        let x = run(SR, Patch { wave, ..patch() }, 60, 48_000);
        let hz = tuned_hz(&x, SR);
        assert!((hz - 440.0).abs() < 1.0, "{wave:?}: {hz} Hz");
        assert!(x.iter().all(|s| s.abs() <= 1.7), "{wave:?} overshoots");
    }
}

#[test]
fn a_saw_hit_starts_from_zero() {
    let x = run(SR, Patch { wave: Wave::Saw, ..patch() }, 60, 8);
    assert!(x[0].abs() < 0.05, "{}", x[0]);
}

/// At the top of the range a square or saw has no room for overtones below half the sample rate: what
/// folds back must stay well under the tone itself.
#[test]
fn square_and_saw_stay_finite_at_the_top_of_the_range() {
    for wave in [Wave::Square, Wave::Saw] {
        let x = run(SR, Patch { wave, hz: 12_000.0, mod_type: ModType::Noise, mod_hz: 5000.0, mod_depth: 1.0, ..patch() }, 127, 4800);
        assert!(x.iter().all(|s| s.is_finite() && s.abs() <= 2.0), "{wave:?}");
    }
}

#[test]
fn depth_zero_ignores_type_and_speed() {
    let plain = run(SR, patch(), 60, 4800);
    for mod_type in [ModType::Saw, ModType::Square, ModType::Triangle, ModType::SampleHold, ModType::Noise, ModType::Envelope] {
        let x = run(SR, Patch { mod_type, mod_hz: 50.0, mod_depth: 0.0, ..patch() }, 60, 4800);
        assert_eq!(x, plain, "{mod_type:?}");
    }
}

#[test]
fn envelope_sweeps_down_to_the_pitch() {
    let x = run(SR, Patch { mod_depth: 0.4, mod_hz: 40.0, ..patch() }, 60, SR as usize / 2);
    let start = hz_between(&x, SR, 0.0, 20.0);
    let end = hz_between(&x, SR, 400.0, 500.0);
    assert!(start > 2.0 * 440.0, "{start}");
    assert!((end - 440.0).abs() < 0.02 * 440.0, "{end}");
}

/// Depth adds Hz, so a low drum starts kilohertz above its pitch: 48 Hz at depth 31 starts near 3.7 kHz.
#[test]
fn a_low_drum_starts_high() {
    let x = run(SR, Patch { hz: 48.0, mod_depth: 0.31, mod_hz: 1.75, ..patch() }, 60, SR as usize / 2);
    let start = hz_between(&x, SR, 0.0, 20.0);
    assert!((3400.0..3800.0).contains(&start), "{start}");
}

/// At full speed the sweep is over within a cycle, but it still moves the wave: a thump, not nothing.
#[test]
fn a_fast_envelope_still_changes_the_hit() {
    let slow = Patch { hz: 48.0, mod_depth: 0.31, mod_hz: 10.0, ..patch() };
    let a = run(SR, slow, 60, 4800);
    let b = run(SR, Patch { mod_hz: 5000.0, ..slow }, 60, 4800);
    let c = run(SR, Patch { mod_hz: 500.0, ..slow }, 60, 4800);
    let differ = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
    assert!(differ(&a, &c) > 0.5 && differ(&b, &c) > 0.5);
    assert!(differ(&b, &run(SR, Patch { mod_depth: 0.0, ..slow }, 60, 4800)) > 0.5, "full speed does nothing");
}

/// Noise is hiss whatever the speed: even at 1.75 Hz a 48 Hz drum turns into a broad band of noise.
#[test]
fn noise_is_broad_at_a_slow_speed() {
    let x = run(SR, Patch { hz: 48.0, mod_type: ModType::Noise, mod_depth: 0.31, mod_hz: 1.75, ..patch() }, 60, 4800);
    let ups = (1..x.len()).filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0).count();
    assert!(ups > 30, "{ups} crossings in 100 ms: still a tone");
}

/// The hiss falls away through each cycle of the speed and comes back at the next.
#[test]
fn noise_fades_through_each_cycle() {
    let x = run(SR, Patch { hz: 48.0, mod_type: ModType::Noise, mod_depth: 0.31, mod_hz: 2.0, ..patch() }, 60, 48_000);
    let ups = |from: usize| (from + 1..from + 2400).filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0).count();
    assert!(ups(0) > 2 * ups(21_000), "start {} vs end of cycle {}", ups(0), ups(21_000));
    assert!(ups(24_000) > 2 * ups(21_000), "next cycle {} vs end of cycle {}", ups(24_000), ups(21_000));
}

#[test]
fn negative_depth_mirrors() {
    let x = run(SR, Patch { mod_depth: -0.02, mod_hz: 2.0, ..patch() }, 60, SR as usize / 2);
    let start = hz_between(&x, SR, 0.0, 20.0);
    assert!(start < 0.5 * 440.0, "{start}");
}

#[test]
fn square_alternates_two_pitches() {
    let x = run(SR, Patch { mod_type: ModType::Square, mod_hz: 2.0, mod_depth: 0.2, ..patch() }, 60, SR as usize / 2);
    let high = hz_between(&x, SR, 50.0, 200.0);
    let low = hz_between(&x, SR, 300.0, 450.0);
    assert!((high - 2840.0).abs() < 0.03 * 2840.0, "{high}");
    assert!((low - 440.0).abs() < 0.03 * 440.0, "{low}");
}

#[test]
fn saw_repeats() {
    let x = run(SR, Patch { mod_type: ModType::Saw, mod_hz: 4.0, mod_depth: 0.2, ..patch() }, 60, SR as usize);
    for cycle in 0..3 {
        let t = cycle as f64 * 250.0;
        let first = hz_between(&x, SR, t, t + 30.0);
        let last = hz_between(&x, SR, t + 220.0, t + 250.0);
        assert!(first > 1.5 * last, "cycle {cycle}: {first} vs {last}");
    }
}

#[test]
fn noise_and_sample_hold_wander() {
    let plain = run(SR, patch(), 60, 12_000);
    for mod_type in [ModType::Noise, ModType::SampleHold] {
        let x = run(SR, Patch { mod_type, mod_hz: 200.0, mod_depth: 0.3, ..patch() }, 60, 12_000);
        assert_ne!(x, plain, "{mod_type:?}");
        assert!(x.iter().all(|s| s.is_finite() && s.abs() <= 1.5), "{mod_type:?}");
    }
}

#[test]
fn cross_mod_changes_the_wave() {
    let p = patch();
    let mut v = Voice::new(SR);
    v.trigger(60, 1.0);
    let modded: Vec<f32> = (0..4800).map(|n| v.tick(&p, 0.5 * (std::f64::consts::TAU * 300.0 * n as f64 / SR).sin() as f32)).collect();
    assert_ne!(modded, run(SR, p, 60, 4800));
}

#[test]
fn stays_below_nyquist() {
    let p = Patch { hz: 12_000.0, mod_type: ModType::Saw, mod_hz: 5000.0, mod_depth: 1.0, ..patch() };
    let mut v = Voice::new(SR);
    v.trigger(127, 1.0);
    for _ in 0..SR as usize {
        let s = v.tick(&p, 1.0);
        assert!(s.is_finite() && s.abs() <= 1.5, "{s}");
    }
}

/// A sine or triangle starts at the top of its wave, so a hit opens at full level: the pop.
#[test]
fn a_hit_opens_with_a_pop() {
    for wave in [Wave::Sine, Wave::Triangle] {
        let x = run(SR, Patch { wave, ..patch() }, 60, 8);
        assert!(x[0] > 0.99, "{wave:?} starts at {}", x[0]);
    }
}

/// The snap: a hit starts half as loud again as its body, and that extra is gone within 30 ms.
#[test]
fn the_snap_is_brief() {
    let p = Patch { hz: 1000.0, decay_s: 4.0, ..patch() };
    let x = run(SR, p, 60, 4800);
    let peak = |from: usize, to: usize| x[from..to].iter().map(|v| v.abs()).fold(0.0f32, f32::max);
    assert!((peak(0, 48) - 1.5).abs() < 0.05, "start {}", peak(0, 48));
    // 5 ms in, about a third of the extra is left.
    assert!((1.1..1.3).contains(&peak(240, 288)), "5 ms {}", peak(240, 288));
    assert!(peak(1440, 1488) < 1.0, "30 ms {}", peak(1440, 1488));
}

/// A hit that interrupts another pops like the first, while the old hit fades out under it instead of
/// stopping dead.
#[test]
fn an_interrupting_hit_pops_and_the_old_one_fades() {
    let p = Patch { hz: 100.0, ..patch() };
    let join = (0.05 * SR) as usize;
    let mut v = Voice::new(SR);
    v.trigger(60, 1.0);
    let x: Vec<f32> = (0..join).map(|_| v.tick(&p, 0.0)).collect();
    v.trigger(60, 1.0);
    let y: Vec<f32> = (0..480).map(|_| v.tick(&p, 0.0)).collect();
    let alone = run(SR, p, 60, 480);
    // The first sample is the new hit's peak plus the old hit, still at full strength.
    let old = x[join - 1];
    assert!(old.abs() > 0.5, "pick a join where the old hit is loud: {old}");
    assert!((y[0] - (alone[0] + old)).abs() < 0.05, "{} vs {} + {old}", y[0], alone[0]);
    // After the 2 ms fade only the new hit is left.
    assert!(y[200..].iter().zip(&alone[200..]).all(|(a, b)| (a - b).abs() < 1e-3));
}

/// Successive crossing intervals (in samples) whose length hardly changes: the pitch holding still.
fn steady_pitch_steps(x: &[f32]) -> usize {
    let ups: Vec<f64> =
        (1..x.len()).filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0).map(|i| i as f64 - x[i] as f64 / (x[i] - x[i - 1]) as f64).collect();
    ups.windows(3).filter(|w| ((w[2] - w[1]) - (w[1] - w[0])).abs() < 0.05).count()
}

#[test]
fn noise_is_not_sample_and_hold() {
    let with = |mod_type| run(SR, Patch { mod_type, mod_hz: 200.0, mod_depth: 0.3, ..patch() }, 60, SR as usize);
    let (noise, hold) = (with(ModType::Noise), with(ModType::SampleHold));
    assert_ne!(noise, hold);
    // Sample-and-hold sits on one pitch for each step; noise glides, so its pitch is moving nearly all the time.
    let (n, h) = (steady_pitch_steps(&noise), steady_pitch_steps(&hold));
    assert!(h >= 4 * n, "noise {n} vs sample-and-hold {h}");
}
