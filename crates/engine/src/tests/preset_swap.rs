//! A sound whose plug-in was put in a new instance before the engine took the edit
//! (holding the document's new state) plays the new instance, not the old one.

use super::*;
use deckard_model::{PluginRef, SlotInfo};

fn with_plaits(chunk: &[u8]) -> Project {
    let class = deckard_plugins::native::CLASSES[1];
    let mut p = project();
    let pr = PluginRef { id: class.plugin_id(), name: class.name.into(), chunk: chunk.to_vec().into(), ..Default::default() };
    let snd = &mut p.groups[0].sounds[0];
    snd.sampler = None;
    snd.plugin = Some(pr.clone());
    snd.slots = vec![SlotInfo { module: "PluginHost".into(), name: pr.name.clone(), active: true, plugin: Some(pr), params: vec![] }];
    p
}

fn playing(e: &Engine) -> Shared {
    e.instruments[0][0].as_ref().map(|i| i.plugin.clone()).expect("an instrument plays")
}

#[test]
fn a_preset_loaded_into_a_new_instance_plays_that_instance() {
    let class = deckard_plugins::native::CLASSES[1];
    let slot = Slot::Sound { group: 0, sound: 0 };
    let p1 = with_plaits(&[]);
    let mut cache = SampleCache::default();
    let (mut e1, r1) = Engine::new(&p1, None, 48_000, Mode::Arrangement, &mut cache);
    assert!(r1.plugin_errors.is_empty(), "{:?}", r1.plugin_errors);
    let old = playing(&e1);

    // Another state, in a new instance the app made first.
    let preset = deckard_plugins::Plugin::native(
        class,
        deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).unwrap(),
        class.name,
        48_000.0,
    )
    .save_chunk();
    let p2 = with_plaits(&preset);
    cache.plugins.retain(|_| false);
    let new = cache.plugins.instance(slot, &class.plugin_id(), class.name, &preset, 48_000.0).unwrap();
    assert!(!Arc::ptr_eq(&old, &new));

    let (e2, _) = Engine::new_after(&p2, Some((&p1, &r1.chains)), None, 48_000, Mode::Arrangement, &mut cache);
    let mut timelines = Timelines::default();
    let _old = e1.adopt_with(e2, &mut timelines);
    assert!(Arc::ptr_eq(&playing(&e1), &new), "the sound plays the instance holding the new preset");
}

#[test]
fn a_knob_turn_saved_back_keeps_the_playing_instance() {
    let slot = Slot::Sound { group: 0, sound: 0 };
    let p1 = with_plaits(&[]);
    let mut cache = SampleCache::default();
    let (mut e1, r1) = Engine::new(&p1, None, 48_000, Mode::Arrangement, &mut cache);
    let old = playing(&e1);

    // The app stores the playing instance's state into the document.
    let saved = {
        let mut p = old.park(deckard_plugins::Why::Test);
        let c = p.save_chunk();
        p.mark_saved(c.clone());
        c
    };
    assert!(Arc::ptr_eq(&cache.plugins.existing(slot).unwrap(), &old));
    let p2 = with_plaits(&saved);
    let (e2, _) = Engine::new_after(&p2, Some((&p1, &r1.chains)), None, 48_000, Mode::Arrangement, &mut cache);
    let mut timelines = Timelines::default();
    let _old = e1.adopt_with(e2, &mut timelines);
    assert!(Arc::ptr_eq(&playing(&e1), &old));
}
