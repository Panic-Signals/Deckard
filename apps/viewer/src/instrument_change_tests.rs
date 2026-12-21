//! Change Instrument between the Sampler, the Sampler Preview and the Audio plug-in
//! keeps the sound's samples.

use crate::App;
use crate::layers_tests::tone;
use crate::layout::AddWhat;
use deckard_model::Note;
use std::path::{Path, PathBuf};

/// An app on a new project whose first sound is a plain Sampler playing `files`, a key
/// each from C3.
fn sampler(files: &[PathBuf]) -> App {
    let mut doc = deckard_doc::Document::new_project().unwrap();
    if doc.project().groups[0].sounds[0].slots.is_empty() {
        doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    }
    let specs: Vec<deckard_doc::ZoneSpec> = files
        .iter()
        .enumerate()
        .map(|(k, f)| deckard_doc::ZoneSpec {
            from: deckard_doc::ZoneFrom::Template,
            file: Some(f.clone()),
            set: vec![("root_key", 60.0 + k as f64), ("tune", -3.0)],
        })
        .collect();
    doc.set_zones(0, 0, &specs, "Load").unwrap();
    let mut app = App { analysis: crate::analysis::Jobs::new(None), ..App::default() };
    app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
    app
}

fn sound(app: &App) -> deckard_model::Sound {
    app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].clone()
}

fn name(path: &str) -> String {
    Path::new(path).file_name().unwrap().to_string_lossy().into_owned()
}

fn zone_files(app: &App) -> Vec<String> {
    sound(app).sampler.map(|s| s.zones.iter().map(|z| name(&z.sample.path)).collect()).unwrap_or_default()
}

fn take_files(app: &App) -> Vec<String> {
    sound(app).audio.map(|a| a.takes.iter().map(|t| name(&t.sample.path)).collect()).unwrap_or_default()
}

fn undo_steps(app: &App) -> usize {
    app.doc.as_ref().unwrap().borrow().undo_labels().len()
}

/// A Sampler changed to a Sampler Preview, and back: its zones stay, as Convert keeps
/// them. One undo step each.
#[test]
fn a_sampler_changed_to_a_sampler_preview_keeps_its_zones() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = sampler(&[tone(dir.path(), "a.wav", 220.0), tone(dir.path(), "b.wav", 330.0)]);
    let steps = undo_steps(&app);
    app.replace_slot(0, AddWhat::NewSampler);
    assert!(sound(&app).new_sampler.is_some(), "{}", app.status);
    assert_eq!(zone_files(&app), ["a.wav", "b.wav"]);
    assert_eq!(sound(&app).sampler.unwrap().zones[1].root_key, 61);
    assert_eq!(undo_steps(&app), steps + 1);
    app.replace_slot(0, AddWhat::Sampler);
    assert!(sound(&app).new_sampler.is_none(), "{}", app.status);
    assert_eq!(zone_files(&app), ["a.wav", "b.wav"]);
    assert_eq!(undo_steps(&app), steps + 2);
}

/// A Sampler changed to the Audio plug-in: its samples are the takes, the first on in
/// the patterns that played the sound (from its first note there). One undo step, and
/// undone it is the Sampler it was.
#[test]
fn a_sampler_changed_to_audio_keeps_its_samples_as_takes() {
    let dir = tempfile::tempdir().unwrap();
    for preview in [false, true] {
        let mut app = sampler(&[tone(dir.path(), "a.wav", 220.0), tone(dir.path(), "b.wav", 330.0)]);
        if preview {
            app.replace_slot(0, AddWhat::NewSampler);
        }
        let (played, silent) = {
            let doc = app.doc.clone().unwrap();
            let mut d = doc.borrow_mut();
            let played = d.add_pattern(0, usize::MAX, "Played").unwrap();
            let silent = d.add_pattern(0, played, "Silent").unwrap();
            let start = d.project().groups[0].patterns[played].start;
            let note = Note {
                sound: 0,
                position: start + 480,
                length: 960,
                pitch: 60,
                velocity: 100,
                probability: 100,
                expr: None,
                ratchet: Default::default(),
            };
            d.edit_notes("Notes", 0, played, &[], &[note]).unwrap();
            (played, silent)
        };
        let steps = undo_steps(&app);
        app.replace_slot(0, AddWhat::Audio);
        let snd = sound(&app);
        assert_eq!(snd.instrument, "AudioModule", "{}", app.status);
        assert_eq!(take_files(&app), ["a.wav", "b.wav"], "{}", app.status);
        let audio = snd.audio.unwrap();
        // Two seconds at the project's 120 BPM: four beats.
        assert!((audio.takes[0].beats - 4.0).abs() < 1e-6, "{:?}", audio.takes[0]);
        assert!((audio.tune + 3.0).abs() < 1e-6, "its tune comes along: {}", audio.tune);
        let p = app.doc.as_ref().unwrap().borrow().project().clone();
        let cue = p.groups[0].patterns[played].audio.iter().find(|c| c.sound == 0).copied().expect("on where it played");
        assert_eq!((cue.take, cue.offset), (0, p.groups[0].patterns[played].start + 480));
        assert!(p.groups[0].patterns[silent].audio.iter().all(|c| c.sound != 0), "not where it didn't");
        assert_eq!(undo_steps(&app), steps + 1, "one step");
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert_eq!(zone_files(&app), ["a.wav", "b.wav"]);
        assert_eq!(sound(&app).new_sampler.is_some(), preview);
    }
}

/// The Audio plug-in changed to a Sampler (a plain one, or a Sampler Preview): its takes
/// are the zones.
#[test]
fn audio_changed_to_a_sampler_keeps_its_takes_as_zones() {
    let dir = tempfile::tempdir().unwrap();
    for to in [AddWhat::Sampler, AddWhat::NewSampler] {
        let preview = matches!(to, AddWhat::NewSampler);
        let file = tone(dir.path(), "loop.wav", 220.0);
        let mut doc = deckard_doc::Document::new_project().unwrap();
        doc.audio_only(0, 0).unwrap();
        doc.set_takes(0, 0, &[deckard_doc::TakeSpec { file, frames: 96_000, rate: 48_000, beats: 4.0 }], "Load").unwrap();
        let mut app = App { analysis: crate::analysis::Jobs::new(None), ..App::default() };
        app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
        let steps = undo_steps(&app);
        app.replace_slot(0, to);
        let snd = sound(&app);
        assert_eq!(zone_files(&app), ["loop.wav"], "{}", app.status);
        assert_eq!(snd.new_sampler.is_some(), preview, "{}", app.status);
        assert!(snd.audio.is_none() || snd.instrument != "AudioModule");
        assert_eq!(undo_steps(&app), steps + 1, "one step");
        app.doc.as_ref().unwrap().borrow_mut().undo();
        assert_eq!(take_files(&app), ["loop.wav"]);
    }
}

/// With nothing loaded there is nothing to keep: the new instrument comes empty, as it
/// did. So does any other instrument, and a slot that isn't the sound's instrument.
#[test]
fn an_empty_instrument_is_replaced_as_before() {
    let mut app = sampler(&[]);
    app.replace_slot(0, AddWhat::Audio);
    assert_eq!(sound(&app).instrument, "AudioModule", "{}", app.status);
    assert!(take_files(&app).is_empty());
    app.replace_slot(0, AddWhat::NewSampler);
    assert!(sound(&app).new_sampler.is_some(), "{}", app.status);
    assert!(zone_files(&app).is_empty());
    // A Sampler with a sample, made a drum synth: the sample goes with the Sampler.
    let dir = tempfile::tempdir().unwrap();
    let mut app = sampler(&[tone(dir.path(), "a.wav", 220.0)]);
    app.replace_slot(0, AddWhat::Instrument("Kick"));
    assert!(sound(&app).sampler.is_none_or(|s| s.zones.is_empty()), "{}", app.status);
}

/// Sound-level Sampler tune combines with zone tune when switching to Audio.
#[test]
fn sampler_changed_to_audio_keeps_sound_and_zone_tune() {
    let dir = tempfile::tempdir().unwrap();
    let app = sampler(&[tone(dir.path(), "a.wav", 220.0)]);
    {
        let doc = app.doc.as_ref().unwrap();
        let mut d = doc.borrow_mut();
        d.set("Tune", deckard_doc::Target::Sampler(0, 0), "tune", mxprj::decode::Value::Float(5.0 / 36.0)).unwrap();
    }
    let mut app = app;
    let steps = undo_steps(&app);
    app.replace_slot(0, AddWhat::Audio);
    let audio = sound(&app).audio.unwrap();
    // Sound (+5 st) + Zone (-3 st) = +2 st.
    assert!((audio.tune - 2.0).abs() < 1e-6, "combined tune kept: {}", audio.tune);
    assert_eq!(undo_steps(&app), steps + 1, "one step");
    app.doc.as_ref().unwrap().borrow_mut().undo();
    assert!((sound(&app).sampler.unwrap().tune * 36.0 - 5.0).abs() < 1e-6);
}

/// A plug-in instrument changed to a fresh copy of itself (Change Instrument, the same
/// plug-in) plays the fresh one. The focused slot's knobs are read in the frame before
/// the engine takes the edit, which makes the new instance first; that instance holds
/// what the document now holds (nothing yet), and the engine took it for the one
/// playing and kept the old instance, with the old sound.
#[test]
fn an_instrument_changed_to_a_fresh_copy_of_itself_plays_the_fresh_one() {
    use deckard_engine::{Engine, Mode};
    let class = deckard_plugins::native::CLASSES[1];
    let id = deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).unwrap();
    let preset = deckard_plugins::Plugin::native(class, id, class.name, 44_100.0).save_chunk();
    let mut app = App::default();
    app.new_project();
    app.output = Some(Err("hardware-free".into()));
    let doc = app.doc.clone().unwrap();
    let new = deckard_doc::NewModule::Plugin { id: class.plugin_id(), name: class.name.into(), chunk: preset };
    doc.borrow_mut().add_slot(0, 0, 0, &new).unwrap();
    (app.group, app.sound, app.chain_tab, app.channel) = (0, 0, crate::layout::ChainTab::Sound, false);
    let before = doc.borrow().project().clone();
    let (_playing, built) = Engine::new(&before, None, 44_100, Mode::Arrangement, &mut app.samples);
    assert_eq!(built.plugins.len(), 1, "{:?}", built.plugin_errors);

    app.replace_slot(0, AddWhat::Plugin(crate::layout::native_entry(class)));
    // As a frame goes on after the window's edits: the knobs, then the engine.
    app.update_slot_view();
    let after = doc.borrow().project().clone();
    assert!(after.groups[0].sounds[0].plugin.as_ref().is_some_and(|p| p.chunk.is_empty()), "a fresh copy");
    let (_fresh, rebuilt) = Engine::new_after(&after, Some((&before, &built.chains)), None, 44_100, Mode::Arrangement, &mut app.samples);
    assert_eq!(rebuilt.plugins.len(), 1, "the fresh instance plays, not the old one kept");
}
