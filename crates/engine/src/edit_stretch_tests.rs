//! EDIT ▸ STRETCH: its TUNE moves the pitch, down as well as up, of a long sample and
//! of a short one, and leaves the length to SPEED (or the tempos).

use crate::edit::stretch;
use crate::sample::Sample;

const RATE: u32 = 44_100;

/// `seconds` of a sine at `hz`.
fn tone(hz: f32, seconds: f32) -> Sample {
    let n = (seconds * RATE as f32) as usize;
    Sample { rate: RATE, frames: (0..n).map(|i| (i as f32 * hz * std::f32::consts::TAU / RATE as f32).sin()).map(|x| [x, x]).collect() }
}

/// The pitch of the middle of `s`, by its zero crossings.
fn hz(s: &Sample) -> f64 {
    let n = s.frames.len();
    let mid = &s.frames[n / 8..n - n / 8];
    let crossings = mid.windows(2).filter(|w| (w[0][0] >= 0.0) != (w[1][0] >= 0.0)).count() as f64;
    crossings / 2.0 / (mid.len() as f64 / f64::from(RATE))
}

#[test]
fn tune_pitches_a_long_sample_down_at_its_length() {
    let s = tone(440.0, 1.0);
    let down = stretch(&s, (0, s.frames.len()), 1.0, -12.0);
    assert!((down.frames.len() as f64 / s.frames.len() as f64 - 1.0).abs() < 0.02, "{}", down.frames.len());
    assert!((hz(&down) - 220.0).abs() < 12.0, "an octave down: {}", hz(&down));
    let fifth = stretch(&s, (0, s.frames.len()), 1.0, -7.0);
    assert!((hz(&fifth) - 293.66).abs() < 14.0, "a fifth down: {}", hz(&fifth));
}

/// A short sample (a drum hit, a single cycle's few repeats) is pitched too: it was
/// handed back as it came.
#[test]
fn tune_pitches_a_short_sample() {
    for seconds in [0.06, 0.03, 0.01] {
        let s = tone(880.0, seconds);
        let down = stretch(&s, (0, s.frames.len()), 1.0, -12.0);
        assert!((hz(&down) - 440.0).abs() < 60.0, "{seconds} s, an octave down: {}", hz(&down));
        let up = stretch(&s, (0, s.frames.len()), 1.0, 12.0);
        assert!((hz(&up) - 1760.0).abs() < 240.0, "{seconds} s, an octave up: {}", hz(&up));
        // Its length is SPEED's to change, where there's enough of it to stretch.
        if seconds >= 0.03 {
            assert!((down.frames.len() as f64 / s.frames.len() as f64 - 1.0).abs() < 0.1, "{seconds} s: {}", down.frames.len());
        }
        let slow = stretch(&s, (0, s.frames.len()), 2.0, 0.0);
        assert!((slow.frames.len() as f64 / s.frames.len() as f64 - 2.0).abs() < 0.1, "{seconds} s: {}", slow.frames.len());
    }
}

/// Only the range is stretched: what's before and after it stays.
#[test]
fn tune_leaves_the_rest_of_the_sample() {
    let s = tone(440.0, 1.0);
    let (a, b) = (10_000, 30_000);
    let out = stretch(&s, (a, b), 1.0, -5.0);
    assert_eq!(out.frames[..a], s.frames[..a]);
    let tail = s.frames.len() - b;
    assert_eq!(out.frames[out.frames.len() - tail..], s.frames[b..]);
}

#[test]
fn stretch_range_extracts_stretched_selection_and_handles_micro_clips() {
    use crate::edit::stretch_range;

    let s = tone(440.0, 1.0);
    let part = stretch_range(&s, (10_000, 30_000), 1.5, 5.0);
    assert_eq!(part.rate, s.rate);
    assert_eq!(part.frames.len(), 30_000, "1.5x of 20,000 frames");

    let micro = tone(440.0, 0.002);
    assert!(micro.frames.len() < 128);
    let slowed = stretch_range(&micro, (0, micro.frames.len()), 2.0, 0.0);
    assert_eq!(slowed.frames.len(), micro.frames.len() * 2);
}
