//! The Sampler's vintage engines (docs/sampler-dsp.md §7): what each does to a tone, to
//! a steady level and to silence, at the pitches and host rates they treat differently.

use crate::vintage::{Vintage, internal_rate, pitch_split};

/// `seconds` of `engine` mode `mode` at host rate `host`, playing a sine of `hz` (as the
/// source sounds at pitch 1) at pitch factor `p` and level `level`; `hz` 0: a steady
/// `level`.
fn run(mode: usize, host: f64, hz: f64, p: f64, level: f32, seconds: f64) -> Vec<[f32; 2]> {
    let mut v = Vintage::default();
    v.start(mode, host);
    let (pc, rest) = pitch_split(p);
    // What the Standard resampler hands on: the source at the engine's own rate, the
    // pitch the engine doesn't do itself already in it.
    let step = hz * rest / internal_rate(mode) * std::f64::consts::TAU;
    let mut phase = 0f64;
    let mut pull = || {
        let x = if hz == 0.0 { level } else { level * phase.sin() as f32 };
        phase += step;
        [x, x * 0.5]
    };
    (0..(seconds * host) as usize).map(|_| v.tick(pc, &mut pull)).collect()
}

fn peak(x: &[[f32; 2]]) -> f32 {
    x.iter().map(|f| f[0].abs()).fold(0.0, f32::max)
}

/// How much of a tone at `hz` is in the last half of `x`: its level there. (Not by
/// counting crossings: S1200's steps cross zero more than once.)
fn tone(x: &[[f32; 2]], hz: f64, host: f64) -> f64 {
    let half = &x[x.len() / 2..];
    let w = hz / host * std::f64::consts::TAU;
    let (s, c) = half
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(s, c), (i, f)| (s + f64::from(f[0]) * (w * i as f64).sin(), c + f64::from(f[0]) * (w * i as f64).cos()));
    2.0 * (s * s + c * c).sqrt() / half.len() as f64
}

const MP60: usize = 1;
const S1200: usize = 2;

#[test]
fn only_the_vintage_modes_have_an_engine() {
    let mut v = Vintage::default();
    v.start(0, 44_100.0);
    assert!(!v.on(), "Standard has none");
    for mode in 1..=6 {
        v.start(mode, 44_100.0);
        assert!(v.on() && v.mode() == mode, "mode {mode}");
    }
    assert_eq!((internal_rate(MP60), internal_rate(S1200), internal_rate(6)), (88_200.0, 104_000.0, 104_000.0));
}

/// The engines pitch from an octave down to a fifth up themselves; the rest is the
/// Standard resampler's, so the whole pitch is never limited.
#[test]
fn the_engines_own_pitch_range_is_an_octave_down_to_a_fifth_up() {
    assert_eq!(pitch_split(1.0), (1.0, 1.0));
    assert_eq!(pitch_split(1.000_05), (1.0, 1.000_05), "as good as 1 is 1");
    let (pc, rest) = pitch_split(4.0);
    assert!((pc - 1.49831).abs() < 1e-6 && (f64::from(pc) * rest - 4.0).abs() < 1e-5);
    let (pc, rest) = pitch_split(0.125);
    assert!((pc - 0.5).abs() < 1e-6 && (rest - 0.25).abs() < 1e-6);
}

/// A steady level comes out at each engine's own gain, upside down (both invert):
/// MP60 −1.1155 (a fifth quieter still at a host rate other than 44.1 kHz), S1200 −1.141
/// whatever its output filter.
#[test]
fn a_steady_level_comes_out_at_the_engines_gain() {
    let last = |x: Vec<[f32; 2]>| x[x.len() - 1];
    let mp = last(run(MP60, 44_100.0, 0.0, 1.0, 0.5, 0.5));
    assert!((mp[0] + 0.5 * 1.1155).abs() < 0.006, "{mp:?}");
    assert!((mp[1] + 0.25 * 1.1155).abs() < 0.006, "its right channel is its own: {mp:?}");
    let mp48 = last(run(MP60, 48_000.0, 0.0, 1.0, 0.5, 0.5));
    assert!((mp48[0] + 0.5 * 1.1155 * 0.8).abs() < 0.006, "{mp48:?}");
    for mode in 2..=6 {
        for host in [44_100.0, 48_000.0, 96_000.0] {
            let sp = last(run(mode, host, 0.0, 1.0, 0.5, 0.5));
            assert!((sp[0] + 0.5 * 1.141).abs() < 0.008, "mode {mode} at {host}: {sp:?}");
        }
    }
}

#[test]
fn silence_stays_silent_and_nothing_blows_up() {
    for mode in 1..=6 {
        for host in [22_050.0, 44_100.0, 48_000.0, 96_000.0, 192_000.0] {
            assert_eq!(peak(&run(mode, host, 0.0, 1.0, 0.0, 0.1)), 0.0, "mode {mode} at {host}");
            for p in [0.1, 0.5, 1.0, 1.49831, 8.0] {
                let x = run(mode, host, 1000.0, p, 1.0, 0.2);
                assert!(x.iter().all(|f| f[0].is_finite() && f[1].is_finite()), "mode {mode} at {host}, pitch {p}");
                assert!(peak(&x) < 4.0, "mode {mode} at {host}, pitch {p}: {}", peak(&x));
            }
        }
    }
}

/// What is under half a step of the engine's converter is silence: MP60's 12 bits
/// (after its filter has turned the level down), S1200's ten and a half.
#[test]
fn a_level_under_half_a_step_is_silence() {
    assert_eq!(peak(&run(MP60, 44_100.0, 0.0, 1.0, 1e-4, 0.2)[2000..]), 0.0);
    assert!(peak(&run(MP60, 44_100.0, 0.0, 1.0, 0.01, 0.2)[2000..]) > 0.005, "and over it isn't");
    assert_eq!(peak(&run(S1200, 44_100.0, 0.0, 1.0, 2e-4, 0.2)[2000..]), 0.0);
    assert!(peak(&run(S1200, 44_100.0, 0.0, 1.0, 0.01, 0.2)[2000..]) > 0.005);
}

/// A tone plays at its pitch: at 1, inside the engines' own range, and past it.
#[test]
fn a_tone_plays_at_its_pitch() {
    for mode in [MP60, S1200, 4] {
        for host in [44_100.0, 48_000.0] {
            for p in [1.0, 0.5, 0.75, 1.49831, 3.0, 0.25] {
                let x = run(mode, host, 400.0, p, 0.5, 0.5);
                let want = 400.0 * p;
                assert!(tone(&x, want, host) > 0.4, "mode {mode} at {host}, pitch {p}: {} at {want} Hz", tone(&x, want, host));
                for other in [want * 2.0, want / 2.0, want * 1.5, 400.0, 400.0 * p * p] {
                    if (other - want).abs() > 1.0 {
                        assert!(tone(&x, other, host) < 0.1, "mode {mode} at {host}, pitch {p}: {} at {other} Hz", tone(&x, other, host));
                    }
                }
            }
        }
    }
}

/// S1200's channel filters are darker the lower the channel: L, LM, HM, H, and no filter
/// brightest. Below them all a tone passes each alike.
#[test]
fn s1200_channels_are_darker_from_h_down_to_l() {
    let level = |mode: usize, hz: f64| peak(&run(mode, 48_000.0, hz, 1.0, 0.5, 0.3)[4000..]);
    let high: Vec<f32> = (3..=6).map(|m| level(m, 12_000.0)).collect();
    assert!(high.windows(2).all(|w| w[0] < w[1] * 0.95), "L < LM < HM < H at 12 kHz: {high:?}");
    // (H lifts what's just under its cutoff a little: over the plain engine there.)
    let plain = level(2, 12_000.0);
    assert!(high[0] < plain * 0.3 && high[3] < plain * 1.4, "against no channel filter ({plain}): {high:?}");
    let low: Vec<f32> = (2..=6).map(|m| level(m, 500.0)).collect();
    assert!(low.iter().all(|l| (l - low[0]).abs() < 0.03), "alike at 500 Hz: {low:?}");
}

/// MP60's highs are gone by 20 kHz; a tone in the middle passes.
#[test]
fn mp60_passes_the_middle_and_stops_the_top() {
    let level = |hz: f64| peak(&run(MP60, 96_000.0, hz, 1.0, 0.5, 0.3)[8000..]);
    assert!((level(1000.0) - 0.5 * 1.1155 * 0.8).abs() < 0.05, "{}", level(1000.0));
    assert!(level(21_000.0) < 0.02, "{}", level(21_000.0));
}

/// S1200 pitched down repeats its samples: the steps ring above the tone (images of
/// its 26 kHz), which MP60's smoother pitching doesn't have.
#[test]
fn s1200_pitched_down_rings_and_mp60_does_not() {
    // How much of the output isn't the tone: what's left after taking the tone's own
    // sine and cosine out of it.
    let rest = |mode: usize| {
        let host = 96_000.0;
        let x = run(mode, host, 3000.0, 0.5, 0.5, 0.4);
        let x = &x[x.len() / 2..];
        let w = 1500.0 / host * std::f64::consts::TAU;
        let (mut s, mut c) = (0f64, 0f64);
        for (i, f) in x.iter().enumerate() {
            s += f64::from(f[0]) * (w * i as f64).sin();
            c += f64::from(f[0]) * (w * i as f64).cos();
        }
        let (s, c) = (2.0 * s / x.len() as f64, 2.0 * c / x.len() as f64);
        let left: f64 =
            x.iter().enumerate().map(|(i, f)| (f64::from(f[0]) - s * (w * i as f64).sin() - c * (w * i as f64).cos()).powi(2)).sum();
        (left / x.len() as f64).sqrt() / (s * s + c * c).sqrt()
    };
    let (sp, mp) = (rest(S1200), rest(MP60));
    assert!(sp > 0.03, "S1200's steps are heard: {sp}");
    assert!(mp < sp * 0.5, "MP60 is smoother: {mp} against {sp}");
}

/// A voice starts from rest: what the last one left in the engine isn't heard.
#[test]
fn starting_clears_what_was_playing() {
    let mut v = Vintage::default();
    v.start(S1200, 44_100.0);
    for _ in 0..2000 {
        v.tick(1.0, &mut || [0.9, 0.9]);
    }
    v.start(S1200, 44_100.0);
    let out: f32 = (0..2000).map(|_| v.tick(1.0, &mut || [0.0, 0.0])[0].abs()).fold(0.0, f32::max);
    assert_eq!(out, 0.0);
}
