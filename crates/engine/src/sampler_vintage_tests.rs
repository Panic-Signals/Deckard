//! The Sampler's vintage engines (MP60, S1200 and its channels) as its voices play
//! through them.

use super::*;

const SR: f64 = 48_000.0;

/// `seconds` of a sine at `hz`, sampled at `rate`.
fn sine(hz: f64, rate: u32, seconds: f64) -> Arc<Sample> {
    let n = (f64::from(rate) * seconds) as usize;
    Arc::new(Sample {
        rate,
        frames: (0..n).map(|i| [(std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin() as f32 * 0.5; 2]).collect(),
    })
}

/// A Sampler in engine mode `mode` whose one zone is `sample`, on every key from C3.
fn sampler(sample: Arc<Sample>, mode: usize) -> SamplerRt {
    sampler_in(sample, mode, None)
}

/// The same, its zone in Sync when given.
fn sampler_in(sample: Arc<Sample>, mode: usize, sync: Option<ZoneSync>) -> SamplerRt {
    let n = sample.frames.len();
    let zone = ZoneRt {
        sample,
        root: 60,
        keys: (0, 127),
        vels: (0, 127),
        gain: 1.0,
        pan: 0.0,
        tune: 0.0,
        play: (0, n),
        looped: None,
        x_fade: 0,
        fade_in: 0,
        fade_out: 0,
        sync,
        lanes: None,
        reverse: false,
        once: false,
        tail_ms: 0.0,
        layer: None,
    };
    let mut smp = SamplerRt::new(Settings::new(&deckard_model::Sampler::default(), SR), vec![zone], (1.0, 1.0), SR);
    smp.settings.mode = mode;
    smp
}

/// `seconds` of note `note`, the left channel.
fn play(smp: &mut SamplerRt, note: i64, seconds: f64) -> Vec<f32> {
    smp.note_on(1, note, 100, &Context { tempo: 120.0, beats: 0.0, live: false });
    let mut out = vec![0.0; (SR * seconds) as usize * 2];
    smp.render(&mut out);
    out.chunks(2).map(|f| f[0]).collect()
}

/// How much of a tone at `hz` is in the middle of `x`: its level there.
fn tone(x: &[f32], hz: f64) -> f64 {
    let mid = &x[x.len() / 4..x.len() * 3 / 4];
    let w = hz / SR * std::f64::consts::TAU;
    let (s, c) = mid
        .iter()
        .enumerate()
        .fold((0.0, 0.0), |(s, c), (i, v)| (s + f64::from(*v) * (w * i as f64).sin(), c + f64::from(*v) * (w * i as f64).cos()));
    2.0 * (s * s + c * c).sqrt() / mid.len() as f64
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// Every engine plays a note at its pitch: on the sample's own key, an octave down, and
/// two octaves up (past what a vintage engine pitches itself), whatever rate the sample
/// was recorded at.
#[test]
fn every_engine_plays_a_note_at_its_pitch() {
    for mode in 0..=6 {
        for rate in [48_000, 44_100] {
            for (note, want) in [(60, 440.0), (48, 220.0), (84, 1760.0), (67, 659.26)] {
                let mut smp = sampler(sine(440.0, rate, 2.0), mode);
                let out = play(&mut smp, note, 0.4);
                let level = f64::from(peak(&out[out.len() / 4..]));
                assert!(level > 0.1, "mode {mode}, note {note}: heard ({level})");
                let at = tone(&out, want);
                assert!(at > level * 0.7, "mode {mode}, a {rate} Hz sample, note {note}: {at} of {level} at {want} Hz");
            }
        }
    }
}

/// The vintage engines change the sound: each differs from Standard, and S1200's
/// channels from each other.
#[test]
fn the_engines_sound_different() {
    let render = |mode: usize| play(&mut sampler(sine(9000.0, 48_000, 1.0), mode), 53, 0.3);
    let outs: Vec<Vec<f32>> = (0..=6).map(render).collect();
    for a in 0..outs.len() {
        for b in a + 1..outs.len() {
            let diff = outs[a].iter().zip(&outs[b]).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max);
            assert!(diff > 0.01, "modes {a} and {b} differ: {diff}");
        }
    }
}

/// A voice ends when its sample has, with what the engine still held played out: no
/// click at the end, and no voice left over.
#[test]
fn a_voice_ends_after_its_sample() {
    for mode in 0..=6 {
        let mut smp = sampler(sine(440.0, 48_000, 0.1), mode);
        let out = play(&mut smp, 60, 0.5);
        assert!(smp.voices.is_empty(), "mode {mode}: {} voices left", smp.voices.len());
        assert!(peak(&out[..4000]) > 0.1, "mode {mode}: heard");
        assert_eq!(peak(&out[9600..]), 0.0, "mode {mode}: silent well after the end");
    }
}

/// Changing the engine while a note sounds takes effect, starting that engine from rest.
#[test]
fn the_engine_changes_under_a_held_note() {
    let mut smp = sampler(sine(440.0, 48_000, 2.0), 0);
    let _ = play(&mut smp, 60, 0.1);
    assert!(!smp.voices[0].vintage.on());
    smp.settings.mode = 4;
    let mut out = vec![0.0; 9600];
    smp.render(&mut out);
    assert!(smp.voices[0].vintage.on() && smp.voices[0].vintage.mode() == 4);
    assert!(out.iter().all(|v| v.is_finite()));
}

/// A zone stretched as it plays doesn't go through a vintage engine, and still ends
/// when its sample has.
#[test]
fn a_stretched_voice_still_ends() {
    for mode in [0, 1, 4] {
        let sync = ZoneSync { tempo: 100.0, live: Some(0.0), ..ZoneSync::default() };
        let mut smp = sampler_in(sine(440.0, 48_000, 0.5), mode, Some(sync));
        smp.set_song(0.0, 100.0);
        let out = play(&mut smp, 60, 0.1);
        assert!(peak(&out) > 0.1, "mode {mode}: heard");
        assert!(smp.voices[0].live != NO_LIVE, "mode {mode}: it plays through a stretcher");
        let mut rest = vec![0.0; 96_000 * 2];
        smp.render(&mut rest);
        assert!(smp.voices.is_empty(), "mode {mode}: {} voices left", smp.voices.len());
    }
}
