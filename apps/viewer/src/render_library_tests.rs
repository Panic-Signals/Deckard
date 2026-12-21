//! Exports and bounces find the samples playback finds: in the installed libraries too.
use super::*;
use deckard_doc::{ZoneFrom, ZoneSpec};
use deckard_model::Note;

/// An app whose sound 1 plays a sample that only an installed library holds.
fn app(dir: &Path) -> App {
    let library = dir.join("Expansion");
    std::fs::create_dir_all(library.join("Samples")).unwrap();
    let sample = deckard_engine::sample::Sample { rate: 44_100, frames: vec![[0.5; 2]; 22_050] };
    deckard_engine::edit::write_wav(&library.join("Samples/Installed hit.wav"), &sample).unwrap();
    let mut app = App::default();
    app.new_project();
    app.path = Some(dir.join("song/Song.mxprj"));
    app.song_view = false;
    let doc = app.doc.clone().unwrap();
    let mut d = doc.borrow_mut();
    d.sampler_only(0, 0).unwrap();
    let zone = ZoneSpec { from: ZoneFrom::Template, file: Some("Samples/Installed hit.wav".into()), set: Vec::new() };
    d.set_zones(0, 0, &[zone], "Sample").unwrap();
    if d.project().groups[0].patterns.is_empty() {
        d.add_pattern(0, usize::MAX, "Pattern 1").unwrap();
    }
    let note =
        Note { ratchet: Default::default(), expr: None, sound: 0, position: 0, length: PPQ, pitch: 60, velocity: 100, probability: 100 };
    d.edit_notes("Notes", 0, 0, &[], &[note]).unwrap();
    d.assign_pattern(0, 0, Some(0)).unwrap();
    drop(d);
    app.samples.set_installed_content(1, &[library]);
    app
}

fn peak(file: &Path) -> f32 {
    let sample = deckard_engine::sample::Sample::load(file).unwrap();
    sample.frames.iter().flatten().fold(0.0, |peak, v| peak.max(v.abs()))
}

#[test]
fn a_bounce_plays_samples_of_installed_libraries() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app(tmp.path());
    app.start_bounce(0, 0);
    app.finish_offline_now();
    let doc = app.doc.clone().unwrap();
    let p = doc.borrow().project().clone();
    let takes = &p.groups[0].sounds[0].audio.as_ref().unwrap_or_else(|| panic!("{}", app.status)).takes;
    assert!(peak(Path::new(&takes[0].sample.path)) > 0.1, "a silent take");
}

#[test]
fn an_export_plays_samples_of_installed_libraries() {
    let tmp = tempfile::tempdir().unwrap();
    let mut app = app(tmp.path());
    app.export.settings.folder = Some(tmp.path().join("export"));
    app.start_export();
    let files = app.export.running.take().unwrap_or_else(|| panic!("{}", app.status)).wait().unwrap();
    assert!(peak(&files[0]) > 0.1, "a silent export");
    app.pattern_audio(0, 0, false);
    let (_, job) = app.bounce.pattern.take().unwrap_or_else(|| panic!("{}", app.status));
    assert!(peak(&job.wait().unwrap()[0]) > 0.1, "a silent pattern");
}
