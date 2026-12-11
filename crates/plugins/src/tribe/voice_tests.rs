use super::voice::*;
use std::f64::consts::TAU;

fn patch() -> Patch {
    Patch { wave: Wave::Sine, hz: 440.0, mod_type: ModType::Envelope, mod_hz: 10.0, env_rate: 4.0, mod_depth: 0.0, decay_s: 2.0 }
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
        assert!(x.iter().all(|s| s.abs() <= 1.2), "{wave:?} overshoots");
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

/// `p` with the Speed knob at step `s` of the hardware's 0..127.
fn at_speed(s: f64, p: Patch) -> Patch {
    Patch { mod_hz: lfo_hz(s / 127.0), env_rate: env_rate(s / 127.0), ..p }
}

#[test]
fn envelope_sweeps_down_to_the_pitch() {
    let x = run(SR, at_speed(65.0, Patch { mod_depth: 0.5, ..patch() }), 60, SR as usize);
    let start = hz_between(&x, SR, 0.0, 20.0);
    let end = hz_between(&x, SR, 500.0, 900.0);
    assert!(start > 2.0 * 440.0, "{start}");
    assert!((end - 440.0).abs() < 0.02 * 440.0, "{end}");
}

/// Depth adds Hz, so a low drum starts far above its pitch: 48 Hz at depth 35 of 63 starts near
/// 1430 Hz.
#[test]
fn a_low_drum_starts_high() {
    let x = run(SR, at_speed(11.0, Patch { hz: 48.0, mod_depth: 35.0 / 63.0, ..patch() }), 60, SR as usize / 2);
    let start = hz_between(&x, SR, 0.0, 20.0);
    assert!((1380.0..1450.0).contains(&start), "{start}");
}

/// Pitch around `seconds` into `x`, from whole cycles in a window of `width` seconds.
fn hz_at(x: &[f32], seconds: f64, width: f64) -> f64 {
    let (at, half) = ((seconds * SR) as usize, (width * SR / 2.0) as usize);
    tuned_hz(&x[at.saturating_sub(half)..at + half], SR)
}

/// A sweep recorded from the hardware at its slowest speed: a 103.65 Hz pitch with Depth near the
/// middle (0.547 is the depth that gives the recorded start). Its pitch was 1428 Hz at the start, then
/// 1118, 846, 611 and 415 Hz after 1, 2, 3 and 4 seconds.
#[test]
fn the_envelope_follows_the_slow_recording() {
    let p = at_speed(0.0, Patch { hz: 103.65, mod_depth: 0.5474, decay_s: 8.6, ..patch() });
    let x = run(SR, p, 60, 5 * SR as usize);
    for (seconds, hz) in [(0.03, 1425.0), (1.0, 1118.0), (2.0, 846.0), (3.0, 611.0), (4.0, 415.0)] {
        let got = hz_at(&x, seconds, 0.05);
        assert!((got - hz).abs() < 0.02 * hz, "{seconds} s: {got} Hz, recorded {hz}");
    }
}

/// A second recording, at full Depth on a 54.2 Hz pitch, whose sweep took 0.39 s: 7555 Hz at the
/// start, then 6494, 4561, 2961 and 1704 Hz after 32, 92, 152 and 213 ms.
#[test]
fn the_envelope_follows_the_full_depth_recording() {
    let p = Patch { hz: 54.2, mod_depth: 1.0, env_rate: 1.0 / 0.39, decay_s: 8.6, ..patch() };
    let x = run(SR, p, 60, SR as usize);
    for (seconds, hz) in [(0.004, 7555.0), (0.032, 6494.0), (0.092, 4561.0), (0.152, 2961.0), (0.213, 1704.0)] {
        let got = hz_at(&x, seconds, 0.006);
        assert!((got - hz).abs() < 0.03 * hz, "{seconds} s: {got} Hz, recorded {hz}");
    }
    assert!((hz_at(&x, 0.7, 0.4) - 54.2).abs() < 0.5);
}

/// The depth curve passes through the three recorded swings: 168 Hz at 17 of 63, 1367 Hz at 35
/// and 7623 Hz at 63.
#[test]
fn depth_follows_the_recorded_swings() {
    for (depth, hz) in [(17.0, 168.0), (35.0, 1367.0), (63.0, 7623.0)] {
        let got = swing_hz(depth / 63.0);
        assert!((got - hz).abs() < 0.04 * hz, "depth {depth}: {got} Hz, recorded {hz}");
    }
    assert!((swing_hz(-0.5) + swing_hz(0.5)).abs() < 1e-9);
    let start = |depth: f64| {
        let x = run(SR, at_speed(0.0, Patch { hz: 2000.0, mod_depth: depth, ..patch() }), 60, 4800);
        hz_at(&x, 0.05, 0.09) - 2000.0
    };
    assert!((start(1.0) / start(0.5) - 2f64.powf(2.9)).abs() < 0.2, "{} vs {}", start(1.0), start(0.5));
    assert!((start(-17.0 / 63.0) + 168.0).abs() < 10.0, "{}", start(-17.0 / 63.0));
}

/// The envelope's length at six speeds, as recorded: 7.5 s at 0, then 5.8 s, 2.3 s, 0.40 s, 62 ms
/// and 13 ms at 11, 37, 65, 94 and 119.
#[test]
fn the_envelope_takes_the_recorded_times() {
    for (s, seconds) in [(0.0, 7.5), (11.0, 5.8), (37.0, 2.3), (65.0, 0.40), (94.0, 0.062), (119.0, 0.0127)] {
        let got = 1.0 / env_rate(s / 127.0);
        assert!((got - seconds).abs() < 0.08 * seconds, "speed {s}: {got} s, recorded {seconds}");
    }
}

/// A downward swing larger than the pitch doesn't pass through zero or come back up: the oscillator
/// idles at 17.6 Hz, as recorded, then rises to the pitch as the envelope lands (0.4 s at speed 65).
#[test]
fn a_negative_envelope_idles_then_rises() {
    let hit = |depth: f64| run(SR, at_speed(65.0, Patch { hz: 76.3, mod_depth: depth / 63.0, decay_s: 8.6, ..patch() }), 60, SR as usize);
    for depth in [-35.0, -62.0] {
        let x = hit(depth);
        let idle = hz_at(&x, 0.15, 0.25);
        assert!((idle - 17.6).abs() < 1.0, "depth {depth}: idles at {idle}");
        let landed = hz_at(&x, 0.7, 0.4);
        assert!((landed - 76.3).abs() < 0.5, "depth {depth}: lands on {landed}");
    }
    assert!(hz_at(&hit(35.0), 0.02, 0.02) > 1300.0);
}

/// The sweep lands on the pitch and stays there: it doesn't creep toward it for ever.
#[test]
fn the_envelope_lands_on_the_pitch() {
    let x = run(SR, at_speed(94.0, Patch { mod_depth: 0.5, ..patch() }), 60, SR as usize / 2);
    // Speed 94 lands in 62 ms.
    let after = tuned_hz(&x[(0.08 * SR) as usize..(0.4 * SR) as usize], SR);
    assert!((after - 440.0).abs() < 0.2, "{after}");
}

/// Speed changes the hit well past the point where the ear can follow the sweep.
#[test]
fn a_faster_envelope_changes_the_hit() {
    let drum = Patch { hz: 48.0, mod_depth: 0.5, ..patch() };
    let hit = |s: f64| run(SR, at_speed(s, drum), 60, 4800);
    let (a, b, c) = (hit(65.0), hit(94.0), hit(119.0));
    let differ = |x: &[f32], y: &[f32]| x.iter().zip(y).map(|(p, q)| (p - q).abs()).fold(0.0, f32::max);
    assert!(differ(&a, &b) > 0.5 && differ(&b, &c) > 0.2, "{} {}", differ(&a, &b), differ(&b, &c));
}

/// The level of the tone at `hz` in `x` (the amplitude of the best-fitting sine) and the rms of
/// everything else.
fn tone_and_hiss(x: &[f32], hz: f64) -> (f64, f64) {
    let n = ((x.len() as f64 * hz / SR).floor() * SR / hz) as usize;
    let (mut a, mut b) = (0.0, 0.0);
    for (i, &v) in x[..n].iter().enumerate() {
        let w = TAU * hz * i as f64 / SR;
        a += v as f64 * w.sin();
        b += v as f64 * w.cos();
    }
    let (a, b) = (2.0 * a / n as f64, 2.0 * b / n as f64);
    let rest = x[..n].iter().enumerate().map(|(i, &v)| {
        let w = TAU * hz * i as f64 / SR;
        (v as f64 - a * w.sin() - b * w.cos()).powi(2)
    });
    (a.hypot(b), (rest.sum::<f64>() / n as f64).sqrt())
}

/// Noise, as recorded from the hardware on a 76.3 Hz pitch: the tone stays on its pitch with hiss
/// laid over it. The hiss was 13 dB under the tone at depth 17 of 63, level with it at 35, and at 62
/// the tone had gone.
#[test]
fn noise_lays_hiss_over_the_tone() {
    let ratio = |depth: f64| {
        let p = Patch { hz: 76.3, mod_type: ModType::Noise, mod_depth: depth / 63.0, mod_hz: 0.05, decay_s: 8.6, ..patch() };
        let x = run(SR, p, 60, 4800);
        let (tone, hiss) = tone_and_hiss(&x, 76.3);
        hiss / (tone / 2f64.sqrt())
    };
    assert!((0.15..0.32).contains(&ratio(17.0)), "depth 17: {}", ratio(17.0));
    assert!((0.6..1.4).contains(&ratio(35.0)), "depth 35: {}", ratio(35.0));
    assert!((ratio(-35.0) / ratio(35.0) - 1.0).abs() < 0.2, "the sign makes no difference");
    assert!(ratio(62.0) > 2.5, "depth 62: {}", ratio(62.0));
}

/// The hiss swells and fades as a triangle twice a cycle: full at the hit, gone a quarter of a cycle
/// later, back at the half. (At 1.25 Hz the recording has no hiss at 0.2 s and all of it again at
/// 0.4 s.)
#[test]
fn the_hiss_pulses_at_the_speed() {
    let p = Patch { hz: 76.3, mod_type: ModType::Noise, mod_depth: 35.0 / 63.0, mod_hz: 1.25, decay_s: 60.0, ..patch() };
    let x = run(SR, p, 60, SR as usize / 2);
    let hiss = |seconds: f64| tone_and_hiss(&x[(seconds * SR) as usize..][..1300], 76.3).1;
    assert!(hiss(0.19) < 0.15 * hiss(0.0), "half way: {} vs {}", hiss(0.19), hiss(0.0));
    assert!(hiss(0.09) > 0.3 * hiss(0.0) && hiss(0.09) < 0.75 * hiss(0.0), "a quarter in: {} vs {}", hiss(0.09), hiss(0.0));
    assert!(hiss(0.385) > 0.8 * hiss(0.0), "the next cycle: {} vs {}", hiss(0.385), hiss(0.0));
}

/// The modulator's rate at four speeds, as recorded: 0.085 Hz at 11, 1.3 Hz at 37, 26.6 Hz at 65 and
/// 558 Hz at 94. It never passes 5 kHz.
#[test]
fn the_modulator_runs_at_the_recorded_rates() {
    for (s, hz) in [(11.0, 0.085), (37.0, 1.3), (65.0, 26.6), (94.0, 558.0)] {
        let got = lfo_hz(s / 127.0);
        assert!((got - hz).abs() < 0.12 * hz, "speed {s}: {got} Hz, recorded {hz}");
    }
    assert_eq!(lfo_hz(1.0), 5000.0);
}

#[test]
fn negative_depth_mirrors() {
    let x = run(SR, Patch { mod_depth: -0.4, mod_hz: 2.0, ..patch() }, 60, SR as usize / 2);
    let start = hz_between(&x, SR, 0.0, 20.0);
    assert!(start < 0.7 * 440.0, "{start}");
}

#[test]
fn square_alternates_two_pitches() {
    let x = run(SR, Patch { mod_type: ModType::Square, mod_hz: 2.0, mod_depth: 0.35, ..patch() }, 60, SR as usize / 2);
    let high = hz_between(&x, SR, 50.0, 200.0);
    let low = hz_between(&x, SR, 300.0, 450.0);
    // 440 Hz plus the swing at depth 0.35, 7600 * 0.35^2.9.
    assert!((high - 802.0).abs() < 0.03 * 802.0, "{high}");
    assert!((low - 440.0).abs() < 0.03 * 440.0, "{low}");
}

#[test]
fn saw_repeats() {
    let x = run(SR, Patch { mod_type: ModType::Saw, mod_hz: 4.0, mod_depth: 0.4, ..patch() }, 60, SR as usize);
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
        assert!(x.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{mod_type:?}");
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
        assert!(s.is_finite() && s.abs() <= 1.0, "{s}");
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

/// Nothing is added on top of that step: from the first sample the level only falls.
#[test]
fn no_extra_burst_at_the_start() {
    let x = run(SR, Patch { hz: 1000.0, decay_s: 4.0, ..patch() }, 60, 4800);
    assert!(x.iter().all(|v| v.abs() <= 1.0));
}

/// A hit that interrupts another replaces it outright: from its first sample it is the same as a hit
/// played alone, with nothing of the old one under it.
#[test]
fn an_interrupting_hit_replaces_the_old_one() {
    let p = Patch { hz: 100.0, ..patch() };
    let mut v = Voice::new(SR);
    v.trigger(60, 1.0);
    for _ in 0..(0.05 * SR) as usize {
        v.tick(&p, 0.0);
    }
    v.trigger(60, 1.0);
    let y: Vec<f32> = (0..480).map(|_| v.tick(&p, 0.0)).collect();
    assert_eq!(y, run(SR, p, 60, 480));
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

/// Sample-and-hold, as recorded on a 76.3 Hz pitch at depth 35 of 63 and speed 65: a new pitch 27
/// times a second, none above the pitch plus the swing (1443 Hz) where about a fifth of them sit, and
/// about a third down at the 17.6 Hz floor. The sign of the depth makes no difference.
#[test]
fn sample_and_hold_steps_as_recorded() {
    for depth in [35.0, -35.0] {
        let p = at_speed(65.0, Patch { hz: 76.3, mod_type: ModType::SampleHold, mod_depth: depth / 63.0, decay_s: 60.0, ..patch() });
        let step = SR / p.mod_hz;
        assert!((p.mod_hz - 26.6).abs() < 1.5, "{} steps a second", p.mod_hz);
        let mut v = Voice::new(SR);
        let (mut top, mut floor, mut between) = (0, 0, 0);
        // Many hits, each read over its first step: the pitch from the phase the oscillator covers.
        for _ in 0..300 {
            v.trigger(60, 1.0);
            let x: Vec<f32> = (0..step as usize - 2).map(|_| v.tick(&p, 0.0)).collect();
            let ups = (1..x.len()).filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0).count() as f64;
            let hz = ups * SR / x.len() as f64;
            assert!(hz < 1443.0 + 2.0 * SR / x.len() as f64, "depth {depth}: {hz} Hz is above the swing");
            match hz {
                h if h > 1380.0 => top += 1,
                h if h < 30.0 => floor += 1,
                _ => between += 1,
            }
        }
        assert!((30..100).contains(&top), "depth {depth}: {top} of 300 at the top");
        assert!((70..150).contains(&floor), "depth {depth}: {floor} of 300 at the floor");
        assert!(between > 100, "depth {depth}: {between} of 300 in between");
    }
}
