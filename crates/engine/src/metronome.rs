//! The metronome: a short synthesized sound on every beat while the sequencer runs,
//! higher on the first beat of each bar. Optional eighth-note off-beats can play quieter
//! between beats for tighter timing practice. Nothing is loaded.

use std::f64::consts::TAU;

/// Base level for a main-beat click.
const LEVEL: f32 = 0.3;
/// Off-beat eighth notes are quieter than the main beat.
const EIGHTH_LEVEL: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sound {
    #[default]
    Click,
    Beep,
    Clave,
    Rimshot,
    Cowbell,
    SoftTick,
    HiHat,
}

impl Sound {
    pub fn parse(s: &str) -> Self {
        match s {
            "beep" => Self::Beep,
            "clave" => Self::Clave,
            "rimshot" => Self::Rimshot,
            "cowbell" => Self::Cowbell,
            "soft_tick" => Self::SoftTick,
            "hihat" => Self::HiHat,
            _ => Self::Click,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Click => "click",
            Self::Beep => "beep",
            Self::Clave => "clave",
            Self::Rimshot => "rimshot",
            Self::Cowbell => "cowbell",
            Self::SoftTick => "soft_tick",
            Self::HiHat => "hihat",
        }
    }

    pub const ALL: [Self; 7] = [Self::Click, Self::Beep, Self::Clave, Self::Rimshot, Self::Cowbell, Self::SoftTick, Self::HiHat];
}

#[derive(Clone, Copy)]
struct Voice {
    n: u32,
    pitch: f64,
    offbeat: bool,
    sound: Sound,
}

pub(crate) struct Click {
    /// The sound currently ringing.
    sounding: Option<Voice>,
    /// Its volume, 0..1 (the metronome VOLUME setting).
    pub(crate) volume: f32,
    /// Which synthesized sound to play.
    pub(crate) sound: Sound,
    /// Play quieter eighth-note off-beats between main beats.
    pub(crate) eighths: bool,
    /// Off-beat offset from straight, -100..=100 (0 = straight).
    pub(crate) swing: i8,
    /// Deterministic noise state for percussive sounds.
    noise: u32,
}

impl Default for Click {
    fn default() -> Click {
        Click { sounding: None, volume: 1.0, sound: Sound::Click, eighths: false, swing: 0, noise: 0x1357_9BDF }
    }
}

impl Click {
    /// Add the clicks for `out` (interleaved stereo), which starts at timeline frame
    /// `frame` (`None`: the sequencer is stopped, so only a click still ringing sounds).
    /// A beat is `beat_frames` long; `beats_per_bar` beats make a bar.
    pub(crate) fn mix(&mut self, out: &mut [f32], frame: Option<u64>, beat_frames: f64, beats_per_bar: i64, sr: f64) {
        if out.is_empty() {
            return;
        }
        // Fast path: skip silent blocks with no onset.
        if self.sounding.is_none() {
            let Some(start) = frame.filter(|_| beat_frames >= 1.0) else {
                return;
            };
            let end = start + (out.len() / 2) as u64;
            let beat = ((start as f64 + 0.5) / beat_frames).floor() as i64;
            let mut has = (0..=1).any(|d| {
                let b = beat + d;
                let bs = (b as f64 * beat_frames).round() as u64;
                bs >= start && bs < end
            });
            if !has && self.eighths {
                let swing = 0.5 + (self.swing.clamp(-100, 100) as f64) * 0.0025;
                has = (0..=1).any(|d| {
                    let b = beat + d;
                    let off = (b as f64 * beat_frames + beat_frames * swing).round() as u64;
                    off >= start && off < end
                });
            }
            if !has {
                return;
            }
        }
        for (k, pair) in out.chunks_exact_mut(2).enumerate() {
            if let Some(f) = frame.filter(|_| beat_frames >= 1.0) {
                let f = f + k as u64;
                let beat = ((f as f64 + 0.5) / beat_frames).floor() as i64;
                let beat_start = (beat as f64 * beat_frames).round() as u64;
                if f == beat_start {
                    let accent = beat.rem_euclid(beats_per_bar.max(1)) == 0;
                    let pitch = pitch_for(self.sound, accent);
                    self.sounding = Some(Voice { n: 0, pitch, offbeat: false, sound: self.sound });
                } else if self.eighths {
                    let swing = 0.5 + (self.swing.clamp(-100, 100) as f64) * 0.0025;
                    let off = (beat as f64 * beat_frames + beat_frames * swing).round() as u64;
                    if f == off {
                        let pitch = pitch_for(self.sound, false);
                        self.sounding = Some(Voice { n: 0, pitch, offbeat: true, sound: self.sound });
                    }
                }
            }
            let Some(v) = self.sounding.as_mut() else {
                continue;
            };
            let len = ((seconds_for(v.sound) * sr) as u32).max(1);
            let t = v.n as f64 / sr;
            let env = (1.0 - v.n as f32 / len as f32).max(0.0);
            let env = env.powi(env_pow(v.sound));
            let mut s = synth(v.sound, v.pitch, t, env, &mut self.noise);
            let level = if v.offbeat { LEVEL * EIGHTH_LEVEL } else { LEVEL };
            s *= env * level * self.volume;
            pair[0] += s;
            pair[1] += s;
            v.n += 1;
            if v.n >= len {
                self.sounding = None;
            }
        }
    }
}

fn pitch_for(sound: Sound, accent: bool) -> f64 {
    match sound {
        Sound::Click => {
            if accent {
                1500.0
            } else {
                1000.0
            }
        }
        Sound::Beep => {
            if accent {
                1320.0
            } else {
                880.0
            }
        }
        Sound::Clave => {
            if accent {
                2600.0
            } else {
                2400.0
            }
        }
        // 808 rimshot/cowbell/hat use fixed recipe frequencies; accent is handled in synth.
        Sound::Rimshot | Sound::Cowbell | Sound::HiHat => {
            if accent {
                1.0
            } else {
                0.0
            }
        }
        Sound::SoftTick => {
            if accent {
                700.0
            } else {
                560.0
            }
        }
    }
}

fn seconds_for(sound: Sound) -> f64 {
    match sound {
        Sound::Click => 0.03,
        Sound::Beep => 0.06,
        Sound::Clave => 0.07,
        Sound::Rimshot => 0.09,
        Sound::Cowbell => 0.2,
        Sound::SoftTick => 0.018,
        Sound::HiHat => 0.18,
    }
}

fn env_pow(sound: Sound) -> i32 {
    match sound {
        Sound::Click => 3,
        Sound::Beep => 2,
        Sound::Clave => 3,
        Sound::Rimshot => 3,
        Sound::Cowbell => 2,
        Sound::SoftTick => 4,
        Sound::HiHat => 3,
    }
}

fn noise(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state as f32 / u32::MAX as f32) * 2.0 - 1.0
}

fn synth(sound: Sound, pitch: f64, t: f64, env: f32, nz: &mut u32) -> f32 {
    match sound {
        Sound::Click => (TAU * pitch * t).sin() as f32,
        Sound::Beep => {
            // Phase modulation for a clear electronic beep.
            let modulator = (TAU * pitch * 2.0 * t).sin();
            (TAU * pitch * t + 1.8 * env as f64 * modulator).sin() as f32
        }
        Sound::Clave => {
            // Bright, penetrating clave.
            let accent = pitch > 2500.0;
            let p = if accent { pitch * 1.08 } else { pitch };
            let pm = (TAU * p * 2.0 * t).sin() * (if accent { 1.6 } else { 1.1 }) * env as f64;
            let body = (TAU * p * t + pm).sin() as f32;
            let gain = if accent { 1.6 } else { 0.95 };
            body * gain
        }
        Sound::Rimshot => {
            // 808/909-style rimshot: bridged-T resonators + noise snap.
            let accent = pitch > 0.5;
            let ap = if accent { 1.18 } else { 1.0 };
            let g = if accent { 1.0 } else { 0.82 };
            // 808 body + 909 resonator ring (220/500/1000 Hz character).
            let r1 = (TAU * 180.0 * ap * t).sin() as f32 * (-t * 55.0 * g).exp() as f32;
            let r2 = (TAU * 360.0 * ap * t).sin() as f32 * (-t * 50.0 * g).exp() as f32;
            let r3 = (TAU * 560.0 * ap * t).sin() as f32 * (-t * 38.0 * g).exp() as f32;
            let r4 = (TAU * 1200.0 * ap * t).sin() as f32 * (-t * 28.0 * g).exp() as f32;
            // Noise burst shaped into a high snap (AM gives a band-limited feel).
            let n1 = noise(nz);
            let n2 = noise(nz);
            let snap_env = (-t * (if accent { 120.0 } else { 170.0 })).exp() as f32;
            let snap = (n1 * 0.7 + (TAU * 4200.0 * ap * t).sin() as f32 * n2 * 0.6) * snap_env;
            let gain = if accent { 1.7 } else { 1.0 };
            (r1 * 0.26 + r2 * 0.22 + r3 * 0.2 + r4 * 0.14 + snap * 0.6) * gain
        }
        Sound::Cowbell => {
            // 808-style cowbell: 540 Hz + 800 Hz inharmonic partials (detuned fifth).
            let accent = pitch > 0.5;
            let p = if accent { 1.08 } else { 1.0 };
            let a = (TAU * 540.0 * p * t).sin() as f32;
            let b = (TAU * 800.0 * p * t).sin() as f32;
            let hit = (a + b) * 0.55;
            let gain = if accent { 1.7 } else { 0.92 };
            hit * gain
        }
        Sound::SoftTick => {
            let pm = (TAU * pitch * 1.5 * t).sin() * 0.8 * env as f64;
            (TAU * pitch * t + pm).sin() as f32
        }
        Sound::HiHat => {
            // 808-style closed hi-hat: 3-layer FM metallics + stepped noise burst.
            let accent = pitch > 0.5;
            // 808 oscillator freqs: 205.3, 304.4, 369.6, 522.7, 540, 800 Hz.
            let p = if accent { 1.45 } else { 1.28 }; // raised, brighter on accent
            let m3 = (TAU * 304.4 * p * t).sin();
            let m2 = (TAU * 522.7 * p * t + 9.0 * m3).sin();
            let m1 = (TAU * 800.0 * p * t + 8.0 * m2).sin() as f32;
            let layer2 = (TAU * 540.0 * p * t + 6.0 * (TAU * 369.6 * p * t + 4.0 * (TAU * 205.3 * p * t).sin()).sin()).sin() as f32;
            // Resonant ring (bandpass-like emphasis) to keep it from feeling too snappy.
            let res = (TAU * 8600.0 * t + 2.5 * (TAU * 540.0 * p * t).sin()).sin() as f32;
            let metallic = m1 * 0.55 + layer2 * 0.25 + res * 0.2;
            // Stepped on/off gate gives a crunchy noisy hat texture, fading like a closed hat.
            let step = (t * 18000.0) as u32;
            let fade = (t / 0.18).min(1.0) as f32;
            let threshold = (fade * if accent { 62.0 } else { 72.0 }) as u32;
            let on = ((step.wrapping_mul(2654435761)) % 100) > threshold;
            let gate = if on { 1.0f32 } else { 0.1 };
            let n = noise(nz) * gate * (1.0 - fade * 0.2);
            let gain = if accent { 1.55 } else { 1.0 };
            (metallic * 0.68 + n * 0.55) * gain
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Clicks start on each beat, the bar's first higher, and ring out after a stop.
    #[test]
    fn clicks_fall_on_the_beats() {
        let sr = 48_000.0;
        let beat = sr / 2.0; // 120 BPM
        let mut c = Click::default();
        let mut out = vec![0.0f32; 48_000 * 2 * 2];
        c.mix(&mut out, Some(0), beat, 4, sr);
        let onsets: Vec<usize> = (0..out.len() / 2)
            .filter(|&k| out[k * 2] == 0.0 && out.get(k * 2 + 2).is_some_and(|v| *v != 0.0) && (k == 0 || out[k * 2 - 2] == 0.0))
            .collect();
        // Each click starts at a beat (its first sample is sin(0) = 0).
        assert_eq!(onsets, [0, 24_000, 48_000, 72_000]);
        let mut silence = vec![0.0f32; 4096];
        c.mix(&mut silence, None, beat, 4, sr);
        assert!(silence.iter().all(|v| *v == 0.0), "nothing new while stopped");
    }

    /// The click's level follows the metronome's volume.
    #[test]
    fn the_click_follows_the_volume() {
        let peak = |volume: f32| {
            let mut c = Click { volume, ..Click::default() };
            let mut out = vec![0.0f32; 4096];
            c.mix(&mut out, Some(0), 24_000.0, 4, 48_000.0);
            out.iter().fold(0.0f32, |m, v| m.max(v.abs()))
        };
        assert!(peak(1.0) > 0.1);
        assert!((peak(0.5) - peak(1.0) / 2.0).abs() < 1e-6, "half");
        assert_eq!(peak(0.0), 0.0, "silent");
    }

    /// Eighth-note off-beats fall between main beats and are quieter.
    #[test]
    fn eighth_notes_fall_between_beats() {
        let sr = 48_000.0;
        let beat = sr / 2.0; // 120 BPM
        let mut c = Click { eighths: true, ..Click::default() };
        let mut out = vec![0.0f32; 48_000 * 2]; // 1 second
        c.mix(&mut out, Some(0), beat, 4, sr);
        let onsets: Vec<usize> = (0..out.len() / 2)
            .filter(|&k| out[k * 2] == 0.0 && out.get(k * 2 + 2).is_some_and(|v| *v != 0.0) && (k == 0 || out[k * 2 - 2] == 0.0))
            .collect();
        assert_eq!(onsets, [0, 12_000, 24_000, 36_000]);
        // Off-beat should be quieter than main beat.
        let main = out[20 * 2].abs().max(out[40 * 2].abs());
        let off = out[12_020 * 2].abs().max(out[12_040 * 2].abs());
        assert!(off > 0.0, "off-beat should sound");
        assert!(off < main, "off-beat should be quieter than main beat");
    }

    /// Complex metronome sounds should render cheaply (smoke/perf sanity).
    #[test]
    fn complex_sounds_render_with_low_overhead() {
        let sr = 48_000.0;
        let beat = sr / 2.0; // 120 BPM
        let seconds = 10usize;
        let blocks = seconds * 48_000 / 256;
        for sound in [Sound::HiHat, Sound::Cowbell, Sound::Rimshot, Sound::Clave] {
            let mut c = Click { sound, eighths: true, swing: 20, ..Click::default() };
            let mut frame = 0u64;
            let mut peak = 0.0f32;
            let start = std::time::Instant::now();
            for _ in 0..blocks {
                let mut out = vec![0.0f32; 256 * 2];
                c.mix(&mut out, Some(frame), beat, 4, sr);
                peak = peak.max(out.iter().fold(0.0f32, |m, v| m.max(v.abs())));
                frame += 256;
            }
            let elapsed = start.elapsed();
            assert!(peak > 0.0, "{sound:?} should produce audio");
            assert!(elapsed.as_secs_f32() < 5.0, "{sound:?} too slow: {elapsed:?}");
        }
    }

    /// Swing moves the off-beat earlier/later within the beat.
    #[test]
    fn swing_moves_the_offbeat() {
        let sr = 48_000.0;
        let beat = sr / 2.0; // 120 BPM
        let onset = |swing: i8| {
            let mut c = Click { eighths: true, swing, ..Click::default() };
            let mut out = vec![0.0f32; 48_000 * 2];
            c.mix(&mut out, Some(0), beat, 4, sr);
            (0..out.len() / 2).find(|&k| k > 1000 && out[k * 2] == 0.0 && out.get(k * 2 + 2).is_some_and(|v| *v != 0.0)).unwrap()
        };
        assert_eq!(onset(0), 12_000);
        assert!(onset(66) > 12_000);
        assert_eq!(onset(100), 18_000);
        assert!(onset(-50) < 12_000);
    }
}
