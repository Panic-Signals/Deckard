use super::*;
use deckard_engine::{Engine, Mode, SampleCache};
use deckard_model::new_sampler::PlayMode;

fn stem_samples(frames: usize) -> Vec<deckard_stems::Stem> {
    deckard_stems::Kind::ALL
        .iter()
        .enumerate()
        .map(|(k, &kind)| deckard_stems::Stem { kind, frames: vec![[0.25 * (k + 1) as f32; 2]; frames] })
        .collect()
}

fn peak(buf: &[f32]) -> f32 {
    buf.iter().copied().fold(0.0f32, |m, x| m.max(x.abs()))
}

#[test]
fn stems_export_as_pad_playable_sync_samplers_by_default() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = App::default();
    app.new_project();
    app.path = Some(tmp.path().join("x.mxprj"));
    assert!(app.settings.stems_as_samplers, "Samplers by default so pads play immediately");

    let groups = app.doc.as_ref().unwrap().borrow().project().groups.len();
    // 1 bar (4 beats) at 120 BPM and 44.1 kHz = 88,200 frames.
    app.finish_stems("Song", 44_100, stem_samples(88_200), Some(4.0));

    let p = app.doc.as_ref().unwrap().borrow().project().clone();
    assert_eq!(p.groups.len(), groups + 1, "{}", app.status);
    let g = &p.groups[groups];
    assert_eq!(g.name, "Song");
    let names: Vec<&str> = g.sounds[..4].iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, ["Song Drums", "Song Bass", "Song Other", "Song Vocal"]);

    for (k, s) in g.sounds[..4].iter().enumerate() {
        assert_eq!(s.instrument, "Sampler");
        let smp = s.sampler.as_ref().expect("a Sampler module");
        assert_eq!(smp.get("polyphony") as i64, 1, "retriggers cleanly without stacking");
        assert_eq!(smp.envelope_type, 0, "One-shot plays on a pad tap");
        let z = smp.zones.first().expect("stem zone");
        assert!(std::path::Path::new(&z.sample.path).exists(), "{}", z.sample.path);
        let meta = z.meta.as_ref().expect("Sync zone metadata");
        assert_eq!(meta.mode, PlayMode::Sync);
        assert_eq!(meta.beats, Some(4.0));
        assert!((meta.bpm.unwrap() - 120.0).abs() < 0.01, "{:?}", meta.bpm);
        assert!(g.patterns[0].notes.iter().any(|n| n.sound == k && n.position == 0), "cued in Pattern 1");
    }

    assert!(p.scenes[app.scene].patterns.iter().any(|&(sg, _)| sg == groups), "playing in the scene");
    assert_eq!(app.group, groups, "the new group in focus");
    assert!(!app.surface_view().groups[groups].sounds[0].loop_mode, "pads trigger notes instead of toggling Audio loops");

    // Pad hits while stopped trigger each stem immediately, and Pattern 1 plays on transport start.
    let mut cache = SampleCache::default();
    for k in 0..4 {
        let (mut engine, _) = Engine::new(&p, app.path.as_deref(), 44_100, Mode::Scene(app.scene), &mut cache);
        engine.sequencing = false;
        engine.note_on(groups, k, 60, 100, PPQ);
        let mut out = vec![0.0; 2048 * 2];
        engine.process(&mut out);
        assert!(peak(&out) > 0.01, "pad {} should play when hit while stopped", k + 1);
    }
    let (mut engine, _) = Engine::new(&p, app.path.as_deref(), 44_100, Mode::Scene(app.scene), &mut cache);
    engine.sequencing = true;
    let mut seq_out = vec![0.0; 2048 * 2];
    engine.process(&mut seq_out);
    assert!(peak(&seq_out) > 0.01, "Pattern 1 should also play on transport start");

    app.undo();
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().groups.len(), groups, "one undo step");
}

#[test]
fn stems_export_as_audio_loops_when_preference_is_off() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = App::default();
    app.new_project();
    app.settings.stems_as_samplers = false;
    app.path = Some(tmp.path().join("x.mxprj"));

    let groups = app.doc.as_ref().unwrap().borrow().project().groups.len();
    app.finish_stems("Song", 44_100, stem_samples(4410), Some(4.0));

    let p = app.doc.as_ref().unwrap().borrow().project().clone();
    assert_eq!(p.groups.len(), groups + 1, "{}", app.status);
    let g = &p.groups[groups];
    for (k, s) in g.sounds[..4].iter().enumerate() {
        assert_eq!(s.instrument, "AudioModule");
        let a = s.audio.as_ref().expect("an Audio plug-in");
        assert_eq!(a.takes.len(), 1);
        assert_eq!(a.takes[0].beats, 4.0);
        assert!(std::path::Path::new(&a.takes[0].sample.path).exists(), "{}", a.takes[0].sample.path);
        assert!(g.patterns[0].audio.iter().any(|c| c.sound == k), "on in its pattern");
    }
    assert!(app.surface_view().groups[groups].sounds[0].loop_mode);

    app.undo();
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().groups.len(), groups, "one undo step");
}
