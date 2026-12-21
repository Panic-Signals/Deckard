//! A Zhora another thread holds: the audio thread gives it a moment, as any instrument
//! (`SharedPlugin::try_briefly`), and doesn't wait past that.

use crate::{Engine, Mode, PLUGIN_SKIPS, SampleCache};
use deckard_model::{PluginRef, SlotInfo};
use deckard_plugins::Shared;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

/// Far longer than a reader's moment, far shorter than the 3 s the holder keeps it.
const PROMPT: Duration = Duration::from_millis(250);

/// `f` while another thread holds `plugin` (for up to 3 s).
fn while_held(plugin: &Shared, f: impl FnOnce()) {
    std::thread::scope(|scope| {
        let (ready, acquired) = std::sync::mpsc::channel();
        let (done, release) = std::sync::mpsc::channel::<()>();
        scope.spawn(move || {
            let _held = plugin.park(deckard_plugins::Why::Test);
            ready.send(()).unwrap();
            let _ = release.recv_timeout(Duration::from_secs(3));
        });
        acquired.recv().unwrap();
        f();
        let _ = done.send(());
    });
}

/// An engine whose one sound is played by Zhora, and its instance.
fn zhora_engine(cache: &mut SampleCache) -> (Engine, Shared) {
    let class = &deckard_plugins::zhora::CLASS;
    let id = deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).unwrap();
    let mut p = deckard_plugins::Plugin::native(class, id, class.name, 1000.0);
    let pr = PluginRef { id: class.plugin_id(), name: class.name.into(), chunk: p.save_chunk().into(), ..Default::default() };
    let mut project = crate::tests::project();
    project.groups[0].patterns[0].notes.clear();
    let snd = &mut project.groups[0].sounds[0];
    snd.sampler = None;
    snd.plugin = Some(pr.clone());
    snd.slots = vec![SlotInfo { module: "PluginHost".into(), name: pr.name.clone(), active: true, plugin: Some(pr), params: vec![] }];
    let (mut e, _) = Engine::new(&project, None, 1000, Mode::Arrangement, cache);
    e.sequencing = false;
    let inst = e.instruments[0][0].as_ref().expect("Zhora's instrument");
    assert!(inst.cv_only, "Zhora is CV only");
    let plugin = inst.plugin.clone();
    (e, plugin)
}

fn block(e: &mut Engine) {
    let mut out = vec![0f32; 64 * 2];
    let mut ext = vec![vec![0f32; 64 * 2]; 16];
    e.process_outputs(&mut out, &mut ext);
}

/// A block, and Stop, go on while another thread holds the Zhora (a plain `lock` waited
/// for it, and every other sound with it); the skip is counted.
#[test]
fn the_engine_does_not_wait_for_a_held_zhora() {
    let mut cache = SampleCache::default();
    let (mut e, plugin) = zhora_engine(&mut cache);
    let skips = PLUGIN_SKIPS.load(Relaxed);
    while_held(&plugin, || {
        let started = Instant::now();
        block(&mut e);
        e.stop();
        assert!(started.elapsed() < PROMPT, "took {:?}", started.elapsed());
    });
    assert!(PLUGIN_SKIPS.load(Relaxed) > skips, "the skipped block is counted");
    let before = PLUGIN_SKIPS.load(Relaxed);
    block(&mut e);
    assert_eq!(PLUGIN_SKIPS.load(Relaxed), before, "free again, its next block plays");
}
