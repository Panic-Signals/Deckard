//! A Looper at play: it hears its sound's input (the song stopped or not), and only it
//! decides whether that input is heard.

use super::*;
use deckard_model::{AudioSource, PluginRef, SlotInfo};
use deckard_plugins::Slot;
use deckard_plugins::looper::{CLASS, MONITOR, START, STOP};
use deckard_plugins::native::LooperState;

const SR: u32 = 48_000;

/// The test project, its one sound a Looper on In 2 L+R, with no notes.
fn looper_project() -> Project {
    let mut p = project();
    p.groups[0].patterns[0].notes.clear();
    let pr = PluginRef { id: CLASS.plugin_id(), name: CLASS.name.into(), ..Default::default() };
    let snd = &mut p.groups[0].sounds[0];
    snd.sampler = None;
    snd.plugin = Some(pr.clone());
    snd.slots = vec![SlotInfo { module: "PluginHost".into(), name: pr.name.clone(), active: true, plugin: Some(pr), params: vec![] }];
    snd.channel.audio_in = AudioSource::Ext(1);
    p
}

/// A stopped engine for `p` with a real Looper on its sound, and the input it takes.
fn engine(p: &Project) -> (Engine, Shared, LiveIn) {
    let mut cache = SampleCache::default();
    let plugin = split_plugin(&CLASS);
    cache.test_plugins.push((Slot::Sound { group: 0, sound: 0 }, plugin.clone()));
    let (mut e, _) = Engine::new(p, None, SR, Mode::Arrangement, &mut cache);
    e.sequencing = false;
    let live: LiveIn = Default::default();
    e.live_in = Some(live.clone());
    (e, plugin, live)
}

/// `frames` more, with (`l`, `r`) on In 2; the main output.
fn run(e: &mut Engine, live: &LiveIn, frames: usize, (l, r): (f32, f32)) -> Vec<f32> {
    let mut out = Vec::new();
    for _ in 0..frames / 64 {
        let mut frame = [0f32; 32];
        (frame[2], frame[3]) = (l, r);
        live.lock().unwrap().extend(std::iter::repeat_n(frame, 64));
        let mut block = vec![0f32; 128];
        let mut ext = vec![vec![0f32; 128]; 16];
        e.process_outputs(&mut block, &mut ext);
        out.extend(block);
    }
    out
}

fn press(plugin: &Shared, id: u32) {
    let mut p = plugin.lock().unwrap();
    p.set_param(id, 1.0);
    p.set_param(id, 0.0);
}

#[test]
fn a_project_with_a_looper_takes_the_interfaces_input() {
    assert!(crate::project_takes_input(&looper_project()));
    let (e, ..) = engine(&looper_project());
    assert!(e.takes_input());
}

/// With the song stopped, Start to Stop records what came in on the sound's input.
#[test]
fn a_looper_records_its_sounds_input() {
    let p = looper_project();
    let (mut e, plugin, live) = engine(&p);
    run(&mut e, &live, 640, (0.0, 0.0));
    press(&plugin, START);
    run(&mut e, &live, 9_600, (0.5, -0.25));
    assert_eq!(plugin.lock().unwrap().looper().unwrap().state, LooperState::Recording);
    press(&plugin, STOP);
    run(&mut e, &live, 640, (0.0, 0.0));
    let g = plugin.lock().unwrap();
    assert_eq!(g.looper().unwrap().state, LooperState::Loaded);
    let mut frames = vec![[0f32; 2]; 9_600];
    assert_eq!(g.loop_copy(0, &mut frames), 9_600);
    assert_eq!(frames[4_800], [0.5, -0.25]);
}

/// The input is heard through the Looper's Monitor, once, and not at all with it off.
#[test]
fn only_the_loopers_monitor_passes_the_input() {
    let p = looper_project();
    let (mut e, plugin, live) = engine(&p);
    let out = run(&mut e, &live, 1_280, (0.5, 0.5));
    let heard = out[out.len() - 2];
    plugin.lock().unwrap().set_param(MONITOR, 0.0);
    let out = run(&mut e, &live, 1_280, (0.5, 0.5));
    assert!(out[640..].iter().all(|&v| v == 0.0), "Monitor off: silent");
    // What Monitor passes is the input once (not also as an input sound's).
    let mut p2 = looper_project();
    p2.groups[0].sounds[0].channel.audio_in = AudioSource::None;
    let (mut e2, _, live2) = engine(&p2);
    assert!(run(&mut e2, &live2, 1_280, (0.5, 0.5)).iter().all(|&v| v == 0.0), "no input set: nothing heard");
    assert!(heard > 0.0, "Monitor on: heard");
    let unity = {
        let mut p3 = looper_project();
        p3.groups[0].sounds[0].channel.input_gain = 0.75;
        let (mut e3, _, live3) = engine(&p3);
        let out = run(&mut e3, &live3, 1_280, (0.25, 0.25));
        out[out.len() - 2]
    };
    assert!((heard / unity - 2.0).abs() < 0.01, "twice the input, twice as loud: {heard} and {unity}");
}

/// The loop sounds while the song plays and is silent while it is stopped; a stop keeps it.
#[test]
fn a_looper_follows_the_songs_transport() {
    let p = looper_project();
    let (mut e, plugin, live) = engine(&p);
    press(&plugin, START);
    run(&mut e, &live, 9_600, (0.5, 0.5));
    press(&plugin, STOP);
    run(&mut e, &live, 640, (0.0, 0.0));
    plugin.lock().unwrap().set_param(MONITOR, 0.0);
    let quiet = run(&mut e, &live, 1_280, (0.0, 0.0));
    assert!(quiet.iter().all(|&v| v == 0.0), "the song is stopped: the loop is silent");
    e.sequencing = true;
    let out = run(&mut e, &live, 2_560, (0.0, 0.0));
    assert!(out[1_280..].iter().any(|&v| v != 0.0), "the song plays: so does the loop");
    e.stop();
    run(&mut e, &live, 640, (0.0, 0.0));
    let quiet = run(&mut e, &live, 1_280, (0.0, 0.0));
    assert!(quiet.iter().all(|&v| v == 0.0), "stopped again: silent");
    assert_eq!(plugin.lock().unwrap().looper().unwrap().state, LooperState::Loaded, "the loop is kept");
}

/// An engine built for a project (an export, a bounce, the song started before the
/// app has looked) gives a Looper the loop its state names, from the project's
/// Recordings folder.
#[test]
fn an_engine_gives_a_looper_its_loop_from_its_file() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("Recordings")).unwrap();
    let spec = hound::WavSpec { channels: 2, sample_rate: SR, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::create(tmp.path().join("Recordings").join("Loop 1.wav"), spec).unwrap();
    for _ in 0..2 * 9_600 {
        w.write_sample(0.25f32).unwrap();
    }
    w.finalize().unwrap();
    let mut p = looper_project();
    let id = deckard_plugins::state::PluginId::parse(&CLASS.plugin_id(), CLASS.name).unwrap();
    let mut named = deckard_plugins::Plugin::native(&CLASS, id, CLASS.name, f64::from(SR));
    named.set_loop_file("Loop 1.wav");
    let chunk = named.save_chunk();
    let snd = &mut p.groups[0].sounds[0];
    snd.plugin.as_mut().unwrap().chunk = chunk.clone().into();
    snd.slots[0].plugin.as_mut().unwrap().chunk = chunk.into();
    let mut cache = SampleCache::default();
    let (mut e, _) = Engine::new(&p, Some(&tmp.path().join("Song.mxprj")), SR, Mode::Arrangement, &mut cache);
    let pr = p.groups[0].sounds[0].plugin.clone().unwrap();
    let plugin = cache.loaded_plugin(Slot::Sound { group: 0, sound: 0 }, &pr.id, &pr.name).expect("the Looper's instance");
    assert_eq!(plugin.lock().unwrap().looper().unwrap().state, LooperState::Loaded);
    // And it plays with the song.
    plugin.lock().unwrap().set_param(MONITOR, 0.0);
    e.sequencing = true;
    let mut out = vec![0f32; 4_096];
    let mut ext = vec![vec![0f32; 4_096]; 16];
    e.process_outputs(&mut out, &mut ext);
    assert!(out[2_048..].iter().any(|&v| v != 0.0), "the loop is in what the engine plays");
}
