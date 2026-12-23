//! The New Sampler's analysis: each zone's tempo and root note, worked out on a thread
//! of its own and kept in the settings folder's `analysis` cache by the audio's content
//! (docs/superpowers/plans/2026-11-12-new-sampler-metadata.md).

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use deckard_analysis::{Analysis, Cache, TempoSource, analyse};
use deckard_engine::sample::Sample;
use deckard_model::new_sampler::{BpmSource, PlayMode, ZoneMeta};

/// A zone's sample to analyse: its path as the zone saves it, its file name, its audio.
struct Ask {
    file: String,
    name: String,
    sample: Arc<Sample>,
}

/// An analysis done: the path it was asked for.
pub struct Done {
    pub file: String,
    pub analysis: Analysis,
}

/// The analysis thread, started on the first ask.
pub struct Jobs {
    cache: Option<PathBuf>,
    send: Option<Sender<Ask>>,
    done: Option<Receiver<Done>>,
    /// Every path asked for: each is analysed once a session.
    asked: HashSet<String>,
}

impl Jobs {
    /// Jobs keeping their results in `cache` (none: kept nowhere, as in tests).
    pub fn new(cache: Option<PathBuf>) -> Jobs {
        Jobs { cache, send: None, done: None, asked: HashSet::new() }
    }

    /// Analyse the sample a zone saves as `file` (once).
    pub fn want(&mut self, file: &str, name: &str, sample: Arc<Sample>) {
        if !self.asked.insert(file.to_string()) {
            return;
        }
        if self.send.is_none() {
            let (send, asks) = channel::<Ask>();
            let (tell, done) = channel();
            let cache = self.cache.clone().map(Cache::new);
            let started = std::thread::Builder::new().name("analysis".into()).spawn(move || {
                for ask in asks {
                    let key = content_key(&ask.sample);
                    let analysis = match cache.as_ref().and_then(|c| c.get(&key)) {
                        Some(a) => a,
                        None => {
                            let a = analyse(&ask.sample.frames, ask.sample.rate, &ask.name);
                            if let Some(c) = &cache {
                                let _ = c.put(&key, &a);
                            }
                            a
                        }
                    };
                    if tell.send(Done { file: ask.file, analysis }).is_err() {
                        return;
                    }
                }
            });
            if started.is_err() {
                return;
            }
            (self.send, self.done) = (Some(send), Some(done));
        }
        if let Some(s) = &self.send {
            let _ = s.send(Ask { file: file.to_string(), name: name.to_string(), sample });
        }
    }

    /// The analyses done since the last call.
    pub fn poll(&mut self) -> Vec<Done> {
        self.done.as_ref().map_or_else(Vec::new, |d| d.try_iter().collect())
    }
}

impl Default for Jobs {
    /// Jobs keeping their results in the settings folder's `analysis`.
    fn default() -> Jobs {
        Jobs::new(crate::menu::settings_dir().map(|d| d.join("analysis")))
    }
}

/// The key of a sample's audio (kept by it in the analysis cache).
pub fn content_key(s: &Sample) -> String {
    Cache::audio_key(&s.frames, s.rate)
}

/// A zone's meta from its analysis. The play mode follows Serato's Auto rule: Sync for a
/// sample with a tempo, unless it's under 3 s, or under 10 s with "808" in its name.
pub fn meta_from(a: &Analysis, file: &str, name: &str) -> ZoneMeta {
    let one_shot = a.seconds < 3.0 || (a.seconds < 10.0 && name.contains("808"));
    ZoneMeta {
        file: file.to_string(),
        mode: if a.tempo.is_some() && !one_shot { PlayMode::Sync } else { PlayMode::Repitch },
        bpm: a.tempo.map(|t| t.bpm),
        bpm_source: match a.tempo.map(|t| t.source) {
            Some(TempoSource::Hint) => BpmSource::Name,
            Some(TempoSource::Loop) => BpmSource::Loop,
            _ => BpmSource::Audio,
        },
        beats: a.tempo.map(|t| t.beats),
        grid_offset: a.tempo.map_or(0, |t| t.offset as u64),
        root: a.root.map(|r| r.note),
        cents: a.root.map_or(0.0, |r| r.cents),
        root_locked: false,
        root_guess: a.root.is_some_and(|r| r.guess),
        key_minor: a.root.and_then(|r| r.minor),
        warps: Vec::new(),
        start: Default::default(),
        stems: Default::default(),
        stems_only: false,
        reverse: false,
        speed: 0.0,
        once: false,
        tail: 0.0,
        layer: None,
    }
}

/// The file name at the end of a zone's saved path (either slash).
pub fn file_name_of(path: &str) -> String {
    path.rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

/// A note's name in DECKARD's naming (60 is C3).
pub fn note_name(note: u8) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[note as usize % 12], i32::from(note) / 12 - 2)
}

/// A key's name: "E min", "F# maj".
pub fn key_name(tonic: u8, minor: bool) -> String {
    let note = note_name(tonic);
    format!("{} {}", note.trim_end_matches(|c: char| c.is_ascii_digit() || c == '-'), if minor { "min" } else { "maj" })
}

/// The Sampling page's line for a New Sampler zone: "120.00 BPM · 16 beats · Root A1
/// −12 ct", or "Analysing…" (the play mode shows on its buttons).
pub fn readout(meta: Option<&ZoneMeta>) -> String {
    let Some(m) = meta else { return "Analysing…".into() };
    let mut parts = Vec::new();
    match (m.bpm, m.beats) {
        (Some(b), Some(n)) => parts.push(format!("{b:.2} BPM · {} beats", (n * 100.0).round() / 100.0)),
        (Some(b), None) => parts.push(format!("{b:.2} BPM")),
        _ => parts.push("No tempo".into()),
    }
    // Its key, when the root is a key's tonic.
    if let (Some(r), Some(minor)) = (m.root, m.key_minor) {
        parts.push(format!("Key {}{}", key_name(r, minor), if m.root_guess { "?" } else { "" }));
    }
    match m.root {
        // (A guess: no cents, it has no single note to be off.)
        Some(r) if m.root_guess => parts.push(format!("Root {}?", note_name(r))),
        Some(r) if m.cents.abs() >= 1.0 => parts.push(format!("Root {} {:+.0} ct", note_name(r), m.cents).replace('-', "−")),
        Some(r) => parts.push(format!("Root {}", note_name(r))),
        None => parts.push("No root".into()),
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use deckard_analysis::{Root, Tempo};

    fn tempo(bpm: f64, seconds: f64) -> Option<Tempo> {
        Some(Tempo { bpm, beats: seconds * bpm / 60.0, offset: 0, confidence: 1.0, source: TempoSource::Loop, candidates: [0.0; 2] })
    }

    #[test]
    fn the_auto_rule() {
        let loop4 = Analysis { tempo: tempo(120.0, 4.0), root: None, seconds: 4.0 };
        assert_eq!(meta_from(&loop4, "a", "Loop.wav").mode, PlayMode::Sync);
        let short = Analysis { tempo: tempo(120.0, 2.0), root: None, seconds: 2.0 };
        assert_eq!(meta_from(&short, "a", "Hit.wav").mode, PlayMode::Repitch);
        let eight = Analysis { tempo: tempo(120.0, 8.0), root: None, seconds: 8.0 };
        assert_eq!(meta_from(&eight, "a", "808 Long.wav").mode, PlayMode::Repitch);
        let pad =
            Analysis { tempo: None, root: Some(Root { note: 57, cents: 0.0, confidence: 1.0, guess: false, minor: None }), seconds: 6.0 };
        let m = meta_from(&pad, "a", "Pad.wav");
        assert_eq!((m.mode, m.root, m.bpm), (PlayMode::Repitch, Some(57), None));
    }

    #[test]
    fn the_readout() {
        let a = Analysis {
            tempo: tempo(120.0, 8.0),
            root: Some(Root { note: 45, cents: -12.4, confidence: 1.0, guess: false, minor: None }),
            seconds: 8.0,
        };
        assert_eq!(readout(Some(&meta_from(&a, "f", "x.wav"))), "120.00 BPM · 16 beats · Root A1 −12 ct");
        assert_eq!(readout(None), "Analysing…");
        // A guess says so, and has no cents.
        let a = Analysis { root: a.root.map(|r| Root { guess: true, ..r }), ..a };
        let m = meta_from(&a, "f", "x.wav");
        assert!(m.root_guess);
        assert_eq!(readout(Some(&m)), "120.00 BPM · 16 beats · Root A1?");
        // A root that's a key's tonic names the key too.
        let a = Analysis { root: a.root.map(|r| Root { note: 64, guess: false, minor: Some(true), ..r }), ..a };
        let m = meta_from(&a, "f", "x.wav");
        assert_eq!(m.key_minor, Some(true));
        assert_eq!(readout(Some(&m)), "120.00 BPM · 16 beats · Key E min · Root E3 −12 ct");
        let m = ZoneMeta { root_guess: true, key_minor: Some(false), ..m };
        assert_eq!(readout(Some(&m)), "120.00 BPM · 16 beats · Key E maj? · Root E3?");
        // Set by hand, it's a note again.
        assert_eq!(crate::beat::with_root(&m, 62).key_minor, None);
    }

    /// A root analysis wasn't sure of is heard again when the stems come (the bass alone
    /// has a note), and a stem's name gives the root as that stem has it; a root set by
    /// hand stays through both.
    #[test]
    fn the_bass_stem_gives_the_root() {
        use crate::App;
        use crate::layout::sampling::SamplingAct;
        use deckard_model::new_sampler::ZoneMeta;
        let dir = tempfile::tempdir().unwrap();
        let rate = 48_000u32;
        let tone = |hz: f32| -> Vec<[f32; 2]> {
            (0..96_000)
                .map(|i| {
                    let t = i as f32 / rate as f32 * std::f32::consts::TAU * hz;
                    [0.3 * (t.sin() + 0.5 * (2.0 * t).sin() + 0.25 * (3.0 * t).sin()); 2]
                })
                .collect()
        };
        // The bass on 55 Hz (note 33, an A), the leads on 164.81 Hz (note 52, an E), drums
        // and vocals silent.
        let stems = || -> Vec<deckard_stems::Stem> {
            deckard_stems::Kind::ALL
                .iter()
                .map(|&kind| deckard_stems::Stem {
                    kind,
                    frames: match kind {
                        deckard_stems::Kind::Bass => tone(55.0),
                        deckard_stems::Kind::Other => tone(164.81),
                        _ => vec![[0.0; 2]; 96_000],
                    },
                })
                .collect()
        };
        let file = dir.path().join("Loop.wav");
        let sample = deckard_engine::sample::Sample { rate, frames: tone(55.0) };
        deckard_engine::edit::write_wav_channels(&file, &sample, 2).unwrap();
        let app_with = |meta: &dyn Fn(String) -> ZoneMeta| {
            let mut doc = deckard_doc::Document::new_project().unwrap();
            if doc.project().groups[0].sounds[0].slots.is_empty() {
                doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
            }
            let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
            doc.set_zones(0, 0, &[spec], "Load").unwrap();
            doc.set_new_sampler(0, 0, Some(&Default::default())).unwrap();
            let path = doc.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].sample.path.clone();
            doc.note_zone_meta(0, 0, 0, &meta(path.clone())).unwrap();
            let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
            app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
            app.path = Some(dir.path().join("x.mxprj"));
            app.sampling.set_sample((0, 0, 0, path), std::sync::Arc::new(sample.clone()));
            app
        };
        let meta = |app: &App| {
            app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].meta.clone().unwrap()
        };
        // No root yet: the stems bring one (the bass's note).
        let mut app = app_with(&|file| ZoneMeta { file, ..Default::default() });
        app.finish_stem_lanes("Loop", rate, stems(), (0, 0, 0));
        let m = meta(&app);
        assert_eq!((m.root, m.root_guess), (Some(33), false), "{}", app.status);
        // A guess is heard again too; a root set by hand is left.
        let mut app = app_with(&|file| ZoneMeta { file, root: Some(60), root_guess: true, ..Default::default() });
        app.finish_stem_lanes("Loop", rate, stems(), (0, 0, 0));
        assert_eq!(meta(&app).root, Some(33));
        let mut app = app_with(&|file| ZoneMeta { file, root: Some(60), root_locked: true, ..Default::default() });
        app.finish_stem_lanes("Loop", rate, stems(), (0, 0, 0));
        assert_eq!(meta(&app).root, Some(60));
        // A stem's own root, asked for by its name: the leads' E, then the bass's A.
        let mut app = app_with(&|file| ZoneMeta { file, bpm: Some(120.0), beats: Some(4.0), ..Default::default() });
        app.finish_stem_lanes("Loop", rate, stems(), (0, 0, 0));
        // (Its lanes, as the Sampling view loads them.)
        let files = meta(&app).stems.map(|l| l.map(|l| l.file));
        app.sampling.set_lanes(files, |f| deckard_engine::sample::Sample::load(std::path::Path::new(f)).ok().map(std::sync::Arc::new));
        app.sampling.selection = None;
        app.sampling_act(SamplingAct::LaneHear(3, true, false));
        let m = meta(&app);
        assert_eq!((m.root, m.bpm), (Some(52), Some(120.0)), "{}", app.status);
        assert_eq!(app.status, format!("From the Leads stem: root {}", note_name(52)));
        assert!(app.doc.as_ref().unwrap().borrow().undo_labels().contains(&"Analyse Stem"));
        app.sampling_act(SamplingAct::LaneHear(2, true, false));
        assert_eq!(meta(&app).root, Some(33));
        // Drums that are silent have neither, and nothing changes.
        let before = meta(&app);
        app.sampling_act(SamplingAct::LaneHear(0, true, true));
        assert_eq!(meta(&app), before);
        assert_eq!(app.status, "From the Drums stem: no tempo heard, no root heard");
        // Set by hand, it stays.
        let locked = crate::beat::with_root(&before, 50);
        app.doc.as_ref().unwrap().borrow_mut().set_zone_meta(0, 0, 0, &locked, "Zone Root").unwrap();
        app.sampling_act(SamplingAct::LaneHear(2, true, false));
        assert_eq!(meta(&app).root, Some(50), "{}", app.status);
    }

    #[test]
    fn jobs_analyse_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut jobs = Jobs::new(Some(dir.path().to_path_buf()));
        let sample = Arc::new(Sample { rate: 44_100, frames: vec![[0.0; 2]; 44_100] });
        jobs.want("/a.wav", "a.wav", sample.clone());
        jobs.want("/a.wav", "a.wav", sample.clone());
        let mut done = Vec::new();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while done.is_empty() && std::time::Instant::now() < until {
            done.extend(jobs.poll());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        done.extend(jobs.poll());
        assert_eq!(done.len(), 1);
        assert_eq!((done[0].file.as_str(), done[0].analysis.tempo), ("/a.wav", None));
        // Kept by content.
        assert!(Cache::new(dir.path()).get(&content_key(&sample)).is_some());
    }
}

#[cfg(test)]
mod app_tests {
    use crate::App;
    use deckard_model::new_sampler::PlayMode;

    /// A New Sampler loaded with a 120 BPM loop: analysed on its own, and the zone shows
    /// the tempo with no undo step for it.
    /// In Original a loop isn't looked at (it plays as a Sampler plays it); made Advanced,
    /// it stays in Repitch until Sync is chosen.
    #[test]
    fn an_original_zone_is_not_put_in_sync() {
        use deckard_model::new_sampler::{NewSampler, SamplerMode};
        let dir = tempfile::tempdir().unwrap();
        let rate = 44_100u32;
        let beat = rate as usize / 2;
        let frames: Vec<[f32; 2]> =
            (0..beat * 16).map(|i| if i % beat < 200 { [0.8 * (1.0 - (i % beat) as f32 / 200.0); 2] } else { [0.0; 2] }).collect();
        let file = dir.path().join("Clicks.wav");
        deckard_engine::edit::write_wav_channels(&file, &deckard_engine::sample::Sample { rate, frames }, 2).unwrap();
        let mut doc = deckard_doc::Document::new_project().unwrap();
        if doc.project().groups[0].sounds[0].slots.is_empty() {
            doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
        }
        let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
        doc.set_zones(0, 0, &[spec], "Load").unwrap();
        doc.set_new_sampler(0, 0, Some(&NewSampler { mode: SamplerMode::Original, ..Default::default() })).unwrap();
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        let meta =
            |app: &App| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].meta.clone();
        let follow = |app: &mut App| {
            for _ in 0..150 {
                app.follow_analysis();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        follow(&mut app);
        assert_eq!(meta(&app), None, "Original: what a Sampler knows of it");
        app.doc.as_ref().unwrap().borrow_mut().set_sampler_mode(0, 0, SamplerMode::Advanced, None).unwrap();
        follow(&mut app);
        assert_eq!(meta(&app).map(|m| (m.mode, m.bpm)), Some((PlayMode::Repitch, None)), "as it played");
    }

    #[test]
    fn a_new_sampler_learns_its_loop() {
        let dir = tempfile::tempdir().unwrap();
        // Four bars of clicks at 120 BPM.
        let rate = 44_100u32;
        let beat = rate as usize / 2;
        let frames: Vec<[f32; 2]> =
            (0..beat * 16).map(|i| if i % beat < 200 { [0.8 * (1.0 - (i % beat) as f32 / 200.0); 2] } else { [0.0; 2] }).collect();
        let file = dir.path().join("Clicks.wav");
        deckard_engine::edit::write_wav_channels(&file, &deckard_engine::sample::Sample { rate, frames }, 2).unwrap();

        let mut doc = deckard_doc::Document::new_project().unwrap();
        if doc.project().groups[0].sounds[0].slots.is_empty() {
            doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
        }
        let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
        doc.set_zones(0, 0, &[spec], "Load").unwrap();
        doc.set_new_sampler(0, 0, Some(&Default::default())).unwrap();
        let steps = doc.undo_labels().len();
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));

        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let meta = loop {
            app.follow_analysis();
            let d = app.doc.as_ref().unwrap().borrow();
            if let Some(m) = d.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].meta.clone() {
                break m;
            }
            assert!(std::time::Instant::now() < until, "no analysis");
            drop(d);
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!((meta.bpm.unwrap() - 120.0).abs() < 0.05, "{meta:?}");
        assert_eq!(meta.mode, PlayMode::Sync);
        assert_eq!(app.doc.as_ref().unwrap().borrow().undo_labels().len(), steps);

        // In Sync it's stretched as it plays: nothing is asked for.
        {
            let d = app.doc.as_ref().unwrap().clone();
            drop(deckard_engine::Engine::new(d.borrow().project(), None, 48_000, deckard_engine::Mode::Arrangement, &mut app.samples));
            assert!(app.samples.wanted_renders().is_empty());
        }
        // Where renders are made ahead (a zone with warp markers): playback asks for its
        // render at the song's tempo; made on the render thread, it goes to the samples
        // and playback is built again to play it.
        app.samples.stretch_ahead(true);
        let build = |app: &mut App| {
            let d = app.doc.as_ref().unwrap().clone();
            let mut p = d.borrow().project().clone();
            p.tempo = 100.0;
            drop(deckard_engine::Engine::new(&p, None, 48_000, deckard_engine::Mode::Arrangement, &mut app.samples));
        };
        build(&mut app);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while app.seen_revision != u64::MAX {
            app.follow_renders();
            assert!(std::time::Instant::now() < until, "no render");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(app.built.is_none(), "built again in full");
        build(&mut app);
        assert!(app.samples.wanted_renders().is_empty(), "it plays the render");
    }

    /// An MP3 dropped on a sound: an Audio plug-in's take on an empty sound, a zone in a
    /// Sampler and in a New Sampler, and it sounds when its key is played.
    #[test]
    fn an_mp3_dropped_on_each_kind_of_sound() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("Tone.MP3");
        std::fs::copy(concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/engine/testdata/tone.mp3"), &file).unwrap();
        assert!(crate::is_sample_file(&file));
        assert_eq!(deckard_library::Kind::of_file(&file), Some(deckard_library::Kind::OneShot));

        let mut doc = deckard_doc::Document::new_project().unwrap();
        for s in [1, 2] {
            if doc.project().groups[0].sounds[s].sampler.is_none() {
                doc.add_slot(0, s, 0, &deckard_doc::NewModule::Sampler).unwrap();
            }
        }
        doc.set_new_sampler(0, 2, Some(&Default::default())).unwrap();
        // Sound 4 is left with nothing on it.
        let empty = (0..16).find(|&s| doc.project().groups[0].sounds[s].slots.is_empty()).expect("an empty sound");
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        for s in [empty, 1, 2] {
            app.drop_samples((0, s), std::slice::from_ref(&file));
            assert!(!app.status.contains("can't"), "{}", app.status);
        }
        let p = app.doc.as_ref().unwrap().borrow().project().clone();
        let sounds = &p.groups[0].sounds;
        let take = &sounds[empty].audio.as_ref().expect("an Audio plug-in").takes[0];
        assert!(take.sample.path.ends_with("Tone.MP3"), "{:?}", take.sample);
        for s in [1, 2] {
            let z = sounds[s].sampler.as_ref().unwrap().zones.last().unwrap();
            assert!(z.sample.path.ends_with("Tone.MP3"), "{:?}", z.sample);
            assert!((z.play_range.1 - 44_099).abs() <= 2, "{:?}", z.play_range);
            let key = z.root_key;
            let (mut e, _) = deckard_engine::Engine::new(&p, None, 44_100, deckard_engine::Mode::Arrangement, &mut app.samples);
            e.note_on(0, s, key, 127, 960);
            let mut out = vec![0.0f32; 2 * 8192];
            e.process(&mut out);
            assert!(out.iter().any(|v| v.abs() > 0.01), "sound {s} is silent");
        }
    }

    /// MARKERS puts warp markers on a loop's hits, QUANTIZE moves late ones onto the
    /// grid (one undo step each), CLEAR takes them away.
    #[test]
    fn warp_markers_on_the_hits_quantized() {
        use crate::layout::sampling::WarpAct;
        let dir = tempfile::tempdir().unwrap();
        let rate = 48_000u32;
        // Clicks on the beats at 120, the third 30 ms late.
        let mut frames = vec![[0.0f32; 2]; rate as usize * 2];
        for (k, at) in [0usize, 24_000, 48_000 + 1_440, 72_000].into_iter().enumerate() {
            for i in 0..400 {
                frames[at + i] = [0.9 * (1.0 - i as f32 / 400.0) * if k % 2 == 0 { 1.0 } else { -1.0 }; 2];
            }
        }
        let file = dir.path().join("Hits.wav");
        let sample = deckard_engine::sample::Sample { rate, frames };
        deckard_engine::edit::write_wav_channels(&file, &sample, 2).unwrap();
        let mut doc = deckard_doc::Document::new_project().unwrap();
        if doc.project().groups[0].sounds[0].slots.is_empty() {
            doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
        }
        let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
        doc.set_zones(0, 0, &[spec], "Load").unwrap();
        doc.set_new_sampler(0, 0, Some(&Default::default())).unwrap();
        let path = doc.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].sample.path.clone();
        use deckard_model::new_sampler::ZoneMeta;
        let meta = ZoneMeta { file: path, mode: PlayMode::Sync, bpm: Some(120.0), beats: Some(4.0), ..ZoneMeta::default() };
        doc.note_zone_meta(0, 0, 0, &meta).unwrap();
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        app.sampling.sample = Some(std::sync::Arc::new(sample));
        let warps = |app: &App| {
            app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].meta.clone().unwrap().warps
        };
        app.warp_act(WarpAct::Detect);
        let w = warps(&app);
        assert_eq!(w.len(), 4, "{w:?}");
        assert!((w[2].beat - 2.06).abs() < 0.02, "the late hit is late: {w:?}");
        app.warp_act(WarpAct::Quantize);
        let w = warps(&app);
        assert!(w.iter().enumerate().all(|(k, x)| (x.beat - k as f64).abs() < 1e-9), "on the grid: {w:?}");
        assert!(w[2].frame > 49_000, "the marker stays on its hit");
        assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Quantize Audio"));
        app.warp_act(WarpAct::Clear);
        assert!(warps(&app).is_empty());
        // STEMS on a New Sampler zone: the stems go on its lanes (Drums, Vocals, Bass,
        // Leads), all on; M mutes one; one undo step each.
        app.path = Some(dir.path().join("x.mxprj"));
        let stems = deckard_stems::Kind::ALL.iter().map(|&kind| deckard_stems::Stem { kind, frames: vec![[0.1; 2]; 96_000] }).collect();
        app.finish_stem_lanes("Hits", rate, stems, (0, 0, 0));
        let lanes = |app: &App| {
            app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].meta.clone().unwrap().stems
        };
        let l = lanes(&app);
        // By the path's own separator: a backslash on Windows.
        let names: Vec<String> =
            l.iter().map(|x| std::path::Path::new(&x.as_ref().unwrap().file).file_stem().unwrap().to_string_lossy().into_owned()).collect();
        assert_eq!(names, ["Hits Drums", "Hits Vocal", "Hits Bass", "Hits Other"], "{}", app.status);
        assert!(l.iter().flatten().all(|x| !x.mute && x.gain == 1.0 && std::path::Path::new(&x.file).exists()));
        assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Stems"));
        use crate::layout::sampling::LaneAct;
        app.lane_act(1, LaneAct::Mute);
        app.lane_act(3, LaneAct::Gain(0.5));
        let l = lanes(&app);
        assert_eq!(deckard_model::new_sampler::lane_levels(&l), [1.0, 0.0, 1.0, 0.5]);
        assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Stem Gain"));
        app.lane_act(0, LaneAct::Clear);
        assert!(lanes(&app).iter().all(Option::is_none));
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert!(lanes(&app).iter().all(Option::is_some), "back with one undo");
        // Stems of your own: by name onto their lanes; a short one padded, a long one
        // and one at another rate left out.
        app.lane_act(0, LaneAct::Clear);
        let own = |name: &str, rate: u32, n: usize| {
            let f = dir.path().join(name);
            deckard_engine::edit::write_wav_channels(&f, &deckard_engine::sample::Sample { rate, frames: vec![[0.2; 2]; n] }, 2).unwrap();
            f
        };
        app.load_stems(&[
            own("My Bass.wav", rate, 96_000),
            own("My Vox.wav", rate, 1000),
            own("Long.wav", rate, 96_001),
            own("Slow.wav", 44_100, 100),
        ]);
        let l = lanes(&app);
        assert!(l[0].is_none() && l[3].is_none(), "{l:?}");
        assert!(l[2].as_ref().unwrap().file.ends_with("My Bass.wav"));
        let padded = deckard_engine::sample::Sample::load(std::path::Path::new(&l[1].as_ref().unwrap().file)).unwrap();
        assert_eq!(padded.frames.len(), 96_000, "padded to the sample's length");
        assert!(app.status.contains("Long.wav") && app.status.contains("Slow.wav"), "{}", app.status);
        app.doc.as_ref().unwrap().borrow_mut().undo();
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert!(lanes(&app).iter().all(Option::is_some), "the separated stems again");
        // SLICE's Grid follows the sample's own beats (120 here), not the song's (90).
        app.doc.as_ref().unwrap().borrow_mut().set_tempo(90.0).unwrap();
        (app.sampling.slice_mode, app.sampling.grid) = (1, 0);
        app.compute_slices();
        let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
        assert_eq!(starts, [0, 24_000, 48_000, 72_000]);
        // The controller's MATCH KEY: a root of A1, 12 cents flat, in a song in C
        // plays at C2 (up 3, its cents back).
        let zone = |app: &App| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].clone();
        let m = ZoneMeta { root: Some(45), cents: -12.0, ..zone(&app).meta.unwrap() };
        app.sampling_act(crate::layout::sampling::SamplingAct::Meta(m));
        app.scale.0 = 60;
        app.sampling_call(deckard_lua_host::state::SamplingCall::MatchKey);
        assert_eq!(zone(&app).tune, 3.12);
        // Its START knob, on the SYNC page.
        use deckard_model::new_sampler::StartGrid;
        assert_eq!(zone(&app).meta.unwrap().start, StartGrid::Sixteenth);
        app.record_apply.insert("Beat.Start".into(), crate::sampling_hw::Apply::StartGrid);
        // The controller's BEATS: a length between beats goes to the next whole one that
        // way, the tempo following (2 s: 4.3 beats at 129, 5 at 150, 4 at 120).
        let kept = zone(&app).meta.unwrap();
        app.record_apply.insert("Beat.Bpm".into(), crate::sampling_hw::Apply::Bpm);
        app.record_apply.insert("Beat.Beats".into(), crate::sampling_hw::Apply::Beats);
        app.sampling_knob("Beat.Bpm", 129.0);
        let now = zone(&app).meta.unwrap().beats.unwrap();
        assert!((now - 4.3).abs() < 1e-9, "{now}");
        app.sampling_knob("Beat.Beats", now + 1.0);
        let m = zone(&app).meta.unwrap();
        assert_eq!((m.beats, m.bpm), (Some(5.0), Some(150.0)));
        app.sampling_knob("Beat.Bpm", 129.0);
        app.sampling_knob("Beat.Beats", now - 1.0);
        let m = zone(&app).meta.unwrap();
        assert_eq!((m.beats, m.bpm), (Some(4.0), Some(120.0)));
        app.sampling_knob("Beat.Beats", 8.0);
        assert_eq!(zone(&app).meta.unwrap().bpm, Some(240.0), "whole already: a beat a step");
        assert_eq!(crate::sampling_hw::beats_text(Some(8.0)), "8 (2 bars)");
        assert_eq!(crate::sampling_hw::beats_text(Some(4.0)), "4 (1 bar)");
        assert_eq!(crate::sampling_hw::beats_text(Some(6.0)), "6");
        assert_eq!(crate::sampling_hw::beats_text(Some(8.6)), "8.60");
        assert_eq!(crate::sampling_hw::beats_text(None), "-");
        app.sampling_act(crate::layout::sampling::SamplingAct::Meta(kept));
        app.sampling_knob("Beat.Start", 3.0);
        assert_eq!(zone(&app).meta.unwrap().start, StartGrid::Quarter);
        // The PLAYBACK page: its SPEED (percent) and REVERSE.
        app.record_apply.insert("Play.Speed".into(), crate::sampling_hw::Apply::Speed);
        app.record_apply.insert("Play.Reverse".into(), crate::sampling_hw::Apply::Reverse);
        app.sampling_knob("Play.Speed", 50.0);
        app.sampling_knob("Play.Reverse", 1.0);
        let m = zone(&app).meta.unwrap();
        assert_eq!((m.speed, m.reverse), (0.5, true));
        app.sampling_knob("Play.Speed", 100.0);
        app.sampling_knob("Play.Reverse", 0.0);
        // Slices to the next slice (a Sampler's way): each its own piece, one undo step.
        let zones = |app: &App| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones.clone();
        let envelope = |app: &App| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().envelope_type;
        let ranges = |app: &App| zones(app).iter().map(|z| z.play_range).collect::<Vec<_>>();
        let last = 95_999;
        app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 24_000, 48_000, 72_000], 96_000);
        app.sampling.pattern_mode = 2;
        app.sampling_act(crate::layout::sampling::SamplingAct::SliceToEnd(false));
        app.apply_slices();
        assert_eq!(ranges(&app), [(0, 23_999), (24_000, 47_999), (48_000, 71_999), (72_000, last)], "{}", app.status);
        assert_eq!(envelope(&app), 0, "still a one-shot");
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert_eq!(zones(&app).len(), 1);
        // A New Sampler's own way: start points, each playing on to the sample's end
        // while its pad is held (the notes end it: not a one-shot any more).
        app.sampling.slice_to_end = None;
        app.zone = 0;
        app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 24_000, 48_000, 72_000], 96_000);
        app.apply_slices();
        assert_eq!(ranges(&app), [(0, last), (24_000, last), (48_000, last), (72_000, last)], "{}", app.status);
        assert_eq!(envelope(&app), 2);
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert_eq!((zones(&app).len(), envelope(&app)), (1, 0), "one undo step");
        app.doc.as_ref().unwrap().borrow_mut().redo();
        // Slices keep the stems, each with mutes of its own.
        assert_eq!(zones(&app).len(), 4, "{}", app.status);
        assert!(zones(&app).iter().all(|z| z.meta.as_ref().is_some_and(|m| m.has_stems())), "each slice has the lanes");
        app.zone = 1;
        app.lane_act(0, LaneAct::Mute);
        let muted: Vec<bool> = zones(&app).iter().map(|z| z.meta.as_ref().unwrap().stems[0].as_ref().unwrap().mute).collect();
        assert_eq!(muted, [false, true, false, false]);
        // A slice of its own way with a note: a one-shot stops at the next slice, a loop
        // goes round the slice, held again it plays on to the end; each one undo step.
        use deckard_model::new_sampler::Plays;
        let plays = |app: &App| zones(app).iter().map(Plays::of).collect::<Vec<_>>();
        app.sampling_act(crate::layout::sampling::SamplingAct::Plays(Plays::Once));
        assert_eq!(plays(&app), [Plays::Held, Plays::Once, Plays::Held, Plays::Held], "{}", app.status);
        assert_eq!(ranges(&app)[1], (24_000, 47_999));
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert_eq!((plays(&app)[1], ranges(&app)[1]), (Plays::Held, (24_000, last)), "one undo step");
        app.doc.as_ref().unwrap().borrow_mut().redo();
        app.sampling_act(crate::layout::sampling::SamplingAct::Plays(Plays::Loop));
        let z = zones(&app)[1].clone();
        assert_eq!((Plays::of(&z), z.loop_range, z.meta.unwrap().once), (Plays::Loop, (24_000, 47_999), false));
        // (The controller's PLAYS knob.)
        app.record_apply.insert("Play.Plays".into(), crate::sampling_hw::Apply::Plays);
        app.sampling_knob("Play.Plays", 0.0);
        assert_eq!((plays(&app)[1], ranges(&app)[1]), (Plays::Held, (24_000, last)), "no one-shot now, it plays on to the end");
        app.sampling_knob("Play.Plays", 1.0);
        app.sampling_knob("Play.Plays", 0.0);
        assert_eq!((plays(&app)[1], ranges(&app)[1]), (Plays::Held, (24_000, last)), "held after a one-shot: on to the end");
        // The last slice loops to the sample's end.
        app.zone = 3;
        app.sampling_knob("Play.Plays", 2.0);
        assert_eq!(zones(&app)[3].loop_range, (72_000, last));
        // Its LOOP LENGTH knob, in beats of the sample's tempo (120: 24,000 frames a beat).
        app.record_apply.insert("Play.Loop".into(), crate::sampling_hw::Apply::LoopLength);
        app.sampling_knob("Play.Loop", 0.5);
        assert_eq!(zones(&app)[3].loop_range, (72_000, 83_999), "{}", app.status);
        app.sampling_knob("Play.Loop", 9.0);
        assert_eq!(zones(&app)[3].loop_range, (72_000, last), "no further than it plays");
    }

    /// REANALYZE hears the part selected: a sample that goes from 100 to 140 BPM halfway
    /// takes the second half's tempo, its grid from a beat of that half; a root set by
    /// hand stays; one undo step.
    #[test]
    fn reanalyze_hears_the_part_selected() {
        use crate::layout::sampling::SamplingAct;
        use deckard_model::new_sampler::ZoneMeta;
        let dir = tempfile::tempdir().unwrap();
        let rate = 48_000u32;
        let half = 8 * rate as usize;
        // A click a beat (and a softer one between), eight seconds at each tempo.
        let mut frames = vec![[0f32; 2]; 2 * half];
        for (from, bpm) in [(0, 100.0), (half, 140.0)] {
            let beat = 60.0 / bpm * f64::from(rate);
            let mut k = 0;
            while ((k as f64 * beat / 2.0) as usize) < half {
                let at = from + (k as f64 * beat / 2.0) as usize;
                let loud = if k % 2 == 0 { 0.8 } else { 0.3 };
                for i in 0..2000.min(2 * half - at) {
                    let v = loud * (i as f32 * 0.05).sin() * (-(i as f32) / 300.0).exp();
                    frames[at + i] = [v, v];
                }
                k += 1;
            }
        }
        let file = dir.path().join("Two Tempos.wav");
        let sample = deckard_engine::sample::Sample { rate, frames };
        deckard_engine::edit::write_wav_channels(&file, &sample, 2).unwrap();
        let mut doc = deckard_doc::Document::new_project().unwrap();
        if doc.project().groups[0].sounds[0].slots.is_empty() {
            doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
        }
        let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
        doc.set_zones(0, 0, &[spec], "Load").unwrap();
        doc.set_new_sampler(0, 0, Some(&Default::default())).unwrap();
        let path = doc.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].sample.path.clone();
        let meta = ZoneMeta {
            file: path.clone(),
            mode: PlayMode::Sync,
            bpm: Some(100.0),
            beats: Some(26.67),
            root: Some(57),
            root_locked: true,
            ..Default::default()
        };
        doc.note_zone_meta(0, 0, 0, &meta).unwrap();
        let steps = doc.undo_labels().len();
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        app.sampling.set_sample((0, 0, 0, path), std::sync::Arc::new(sample));
        app.sampling.selection = Some((half, 2 * half));
        app.sampling_act(SamplingAct::Reanalyze);
        let d = app.doc.as_ref().unwrap().borrow();
        let m = d.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].meta.clone().unwrap();
        assert!((m.bpm.unwrap() - 140.0).abs() < 0.5, "{m:?} {}", app.status);
        assert!((m.beats.unwrap() - 16.0 * 140.0 / 60.0).abs() < 0.2, "the file's length at that tempo: {m:?}");
        let beat = 60.0 / 140.0 * f64::from(rate);
        let off = (m.grid_offset as f64 - half as f64) / beat;
        assert!(m.grid_offset as usize >= half && (off - off.round()).abs() < 0.08, "on a beat of that half: {}", m.grid_offset);
        assert_eq!((m.root, m.mode), (Some(57), PlayMode::Sync), "the root set by hand stays");
        assert_eq!(d.undo_labels().len(), steps + 1);
        assert!(app.status.contains("BPM"), "{}", app.status);
    }

    /// A zone with stem lanes is four waveforms cut alike: TRUNCATE cuts its lanes with it
    /// (one undo step), its tempo kept. A lane deleted, the others are all that plays.
    #[test]
    fn an_edit_cuts_the_stems_alike() {
        use crate::layout::sampling::{EditOp, LaneAct, SamplingAct};
        use deckard_model::new_sampler::ZoneMeta;
        let dir = tempfile::tempdir().unwrap();
        let rate = 48_000u32;
        let file = dir.path().join("Loop.wav");
        let sample = deckard_engine::sample::Sample { rate, frames: (0..96_000).map(|i| [i as f32 / 96_000.0; 2]).collect() };
        deckard_engine::edit::write_wav_channels(&file, &sample, 2).unwrap();
        let mut doc = deckard_doc::Document::new_project().unwrap();
        if doc.project().groups[0].sounds[0].slots.is_empty() {
            doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
        }
        let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
        doc.set_zones(0, 0, &[spec], "Load").unwrap();
        doc.set_new_sampler(0, 0, Some(&Default::default())).unwrap();
        let path = doc.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].sample.path.clone();
        let meta = ZoneMeta {
            file: path.clone(),
            mode: PlayMode::Sync,
            bpm: Some(120.0),
            beats: Some(4.0),
            grid_offset: 1000,
            ..Default::default()
        };
        doc.note_zone_meta(0, 0, 0, &meta).unwrap();
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        app.path = Some(dir.path().join("x.mxprj"));
        app.sampling.set_sample((0, 0, 0, path.clone()), std::sync::Arc::new(sample));
        let stems = deckard_stems::Kind::ALL
            .iter()
            .enumerate()
            .map(|(k, &kind)| deckard_stems::Stem {
                kind,
                frames: (0..96_000).map(|i| [(k + 1) as f32 * i as f32 / 960_000.0; 2]).collect(),
            })
            .collect();
        app.finish_stem_lanes("Loop", rate, stems, (0, 0, 0));
        let zone = |app: &App| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].clone();
        let before = zone(&app);
        assert!(before.meta.as_ref().unwrap().stems.iter().all(Option::is_some), "{}", app.status);

        app.sampling.selection = Some((24_000, 72_000));
        app.sampling_act(SamplingAct::Edit(EditOp::Truncate));
        let z = zone(&app);
        assert_ne!(z.sample.path, before.sample.path, "{}", app.status);
        assert_eq!(z.play_range, (0, 47_999));
        let m = z.meta.clone().expect("its meta, on the new file");
        assert_eq!(m.file, z.sample.path);
        assert_eq!(
            (m.bpm, m.beats, m.grid_offset),
            (Some(120.0), Some(2.0), 1000),
            "the tempo kept, half the beats, the grid where it was"
        );
        for (k, l) in m.stems.iter().enumerate() {
            let l = l.as_ref().expect("every lane still there");
            assert_ne!(l.file, before.meta.as_ref().unwrap().stems[k].as_ref().unwrap().file);
            let cut = deckard_engine::sample::Sample::load(std::path::Path::new(&l.file)).unwrap();
            assert_eq!(cut.frames.len(), 48_000);
            // Each lane's own frames from 24 000 on.
            assert!(
                cut.frames[0][0] > 0.0 && (cut.frames[24_000][0] / cut.frames[0][0] - 2.0).abs() < 0.01,
                "lane {k}: {:?}",
                cut.frames[0]
            );
        }
        assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Truncate"));
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert_eq!(zone(&app).meta, before.meta, "one undo step");
        app.doc.as_ref().unwrap().borrow_mut().redo();

        // A stem deleted: what's left is all that plays, at unity too.
        app.lane_act(1, LaneAct::Delete);
        let m = zone(&app).meta.unwrap();
        assert!(m.stems[1].is_none() && m.stems_only);
        assert_eq!(m.stems.iter().flatten().count(), 3);
        assert!(ZoneMeta::from_text(&m.to_text()).unwrap().stems_only, "saved with the zone");
        app.doc.as_ref().unwrap().borrow_mut().undo();
        let m = zone(&app).meta.unwrap();
        assert!(m.stems[1].is_some() && !m.stems_only, "undo brings it back");
        // The last one deleted: the sample itself again.
        for k in 0..4 {
            app.lane_act(k, LaneAct::Delete);
        }
        let m = zone(&app).meta.unwrap();
        assert!(!m.has_stems() && !m.stems_only);
    }

    /// A groove on DECKARD's own drum synths: (kick, snare, hat) steps of 16 in a bar,
    /// `bars` long at `bpm`, the off sixteenths `swing` late (0.5: straight).
    fn groove(steps: (&[usize], &[usize], &[usize]), bpm: f64, bars: usize, swing: f64, rate: u32) -> Vec<[f32; 2]> {
        use deckard_engine::sampler::{Context, SamplerRt};
        let step = f64::from(rate) * 60.0 / bpm / 4.0;
        let len = (step * 16.0 * bars as f64).round() as usize;
        let mut mix = vec![0f32; len * 2];
        for (class, at, velocity) in [("Kick", steps.0, 120), ("Snare", steps.1, 105), ("Hihat", steps.2, 80)] {
            let mut synth = SamplerRt::synth(class, &[], (1.0, 1.0), f64::from(rate)).expect(class);
            let mut hits: Vec<usize> = (0..bars)
                .flat_map(|b| at.iter().map(move |&k| (b, k)))
                .map(|(b, k)| ((b * 16 + k) as f64 * step + if k % 2 == 1 { (swing - 0.5) * 2.0 * step } else { 0.0 }).round() as usize)
                .collect();
            hits.push(len);
            let mut out = vec![0f32; len * 2];
            let mut from = 0;
            for (n, &to) in hits.iter().enumerate() {
                synth.render(&mut out[from * 2..to * 2]);
                if to < len {
                    synth.note_on(n as u64 + 1, 60, velocity, &Context { tempo: bpm, beats: 0.0, live: false });
                }
                from = to;
            }
            for (m, o) in mix.iter_mut().zip(&out) {
                *m += o * 0.5;
            }
        }
        mix.chunks(2).map(|c| [c[0], c[1]]).collect()
    }

    /// The tempo corpus (roadmap 1a): grooves played by DECKARD's drum synths at known
    /// tempos. A loop cut on its bars: exact, or exactly twice or half (the fold into
    /// 85–170). The same with a second of silence after it (not a loop): within 1 %.
    #[test]
    fn the_tempo_of_grooves_on_our_own_drums() {
        let rate = 44_100u32;
        let grooves: [(&str, (&[usize], &[usize], &[usize]), f64); 6] = [
            ("four on the floor", (&[0, 4, 8, 12], &[4, 12], &[2, 6, 10, 14]), 0.5),
            ("boom bap", (&[0, 7, 10], &[4, 12], &[0, 2, 4, 6, 8, 10, 12, 14]), 0.58),
            ("break", (&[0, 10], &[4, 7, 9, 12], &[0, 2, 4, 6, 8, 10, 12, 14]), 0.5),
            ("half time", (&[0, 11], &[8], &[0, 2, 4, 6, 8, 10, 12, 14]), 0.5),
            ("two step", (&[0, 10], &[4, 12], &[2, 3, 6, 10, 11, 14]), 0.5),
            ("sixteenths", (&[0, 6, 8], &[4, 12], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]), 0.5),
        ];
        let mut wrong = Vec::new();
        for (name, steps, swing) in grooves {
            for bpm in [72.0, 86.0, 94.0, 103.0, 120.0, 128.0, 140.0, 160.0, 174.0] {
                for bars in [2, 4] {
                    let mut audio = groove(steps, bpm, bars, swing, rate);
                    let near = |got: f64, by: f64| [bpm, bpm * 2.0, bpm / 2.0].iter().any(|b| (got - b).abs() <= b * by);
                    let looped = deckard_analysis::tempo(&audio, rate, None);
                    if !looped.is_some_and(|t| near(t.bpm, 0.0005)) {
                        wrong.push((name, bpm, bars, "loop", looped.map(|t| t.bpm)));
                    }
                    audio.extend(std::iter::repeat_n([0.0; 2], rate as usize));
                    let free = deckard_analysis::tempo(&audio, rate, None);
                    if !free.is_some_and(|t| near(t.bpm, 0.01)) {
                        wrong.push((name, bpm, bars, "free", free.map(|t| t.bpm)));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{} wrong: {wrong:?}", wrong.len());
    }

    /// An Audio plug-in's take becomes a New Sampler zone in Sync at the take's tempo;
    /// converting back leaves a plain Sampler.
    #[test]
    fn an_audio_plugin_converts_and_back() {
        let dir = tempfile::tempdir().unwrap();
        let rate = 48_000u32;
        let frames = vec![[0.1f32; 2]; rate as usize * 2];
        let file = dir.path().join("Loop.wav");
        deckard_engine::edit::write_wav_channels(&file, &deckard_engine::sample::Sample { rate, frames }, 2).unwrap();
        let mut doc = deckard_doc::Document::new_project().unwrap();
        doc.audio_only(0, 0).unwrap();
        // Four beats in two seconds: 120 BPM.
        let spec = deckard_doc::TakeSpec { file: file.clone(), frames: rate as usize * 2, rate, beats: 4.0 };
        doc.set_takes(0, 0, &[spec], "Load").unwrap();
        let mut app = App { analysis: super::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        app.convert_instrument(true);
        {
            let d = app.doc.as_ref().unwrap().borrow();
            let snd = &d.project().groups[0].sounds[0];
            assert!(snd.new_sampler.is_some(), "{}", app.status);
            let m = snd.sampler.as_ref().unwrap().zones[0].meta.clone().unwrap();
            assert_eq!(m.mode, PlayMode::Sync);
            assert!((m.bpm.unwrap() - 120.0).abs() < 0.1, "{m:?}");
            assert_eq!(d.undo_label(), Some("Convert to Sampler Preview"));
        }
        app.convert_instrument(false);
        let d = app.doc.as_ref().unwrap().borrow();
        assert!(d.project().groups[0].sounds[0].new_sampler.is_none());
        assert!(app.status.contains("Sync"), "says what it dropped: {}", app.status);
    }
}
