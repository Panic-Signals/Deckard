//! [`super::ChunkSync`]: the focused plug-in follows the project's state for its slot,
//! holding the instance (which the audio thread then skips) only when that state changed.

use super::ChunkSync;
use deckard_doc::Chain;

const KEY: (Chain, usize) = (Chain::Sound(0, 0), 0);

/// A project with one of DECKARD's plug-ins as Sound 1's instrument, and a pattern;
/// the instance, and one of its continuous parameters.
fn setup() -> (crate::App, deckard_plugins::Shared, u32) {
    let class = &deckard_plugins::native::CLASSES[0];
    let mut doc = deckard_doc::Document::new_project().unwrap();
    doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Plugin { id: class.plugin_id(), name: class.name.into(), chunk: Vec::new() }).unwrap();
    doc.add_pattern(0, 0, "One").unwrap();
    let mut app = crate::App { doc: Some(std::rc::Rc::new(std::cell::RefCell::new(doc))), ..Default::default() };
    let plugin = app
        .samples
        .plugins
        .instance(deckard_plugins::Slot::Sound { group: 0, sound: 0 }, &class.plugin_id(), class.name, &[], 44100.0)
        .unwrap();
    let id = plugin.park(deckard_plugins::Why::Test).parameters().iter().find(|p| p.steps == 0).unwrap().id;
    (app, plugin, id)
}

/// Once the document's revision has been synced, a refresh never takes the instance.
#[test]
fn an_unchanged_revision_leaves_the_instance_free() {
    let (mut app, plugin, _) = setup();
    let synced = app.follow_plugin_chunk(KEY, &plugin, ChunkSync::NEVER).expect("the first check takes the instance");
    let _audio = plugin.park(deckard_plugins::Why::Test);
    assert_eq!(app.follow_plugin_chunk(KEY, &plugin, synced), Some(synced));
}

/// SHIFT turning a pattern's LENGTH makes an edit per step. None of them touches the
/// plug-in's state, so none takes the instance: held, the audio thread would skip its
/// block (the clicks heard while turning it).
#[test]
fn an_edit_elsewhere_leaves_the_instance_free() {
    let (mut app, plugin, _) = setup();
    let synced = app.follow_plugin_chunk(KEY, &plugin, ChunkSync::NEVER).expect("the first check takes the instance");
    let doc = app.doc.clone().unwrap();
    let _audio = plugin.park(deckard_plugins::Why::Test);
    let mut last = synced;
    for sixteenths in 17..21 {
        doc.borrow_mut().set_pattern_length(0, 0, sixteenths * 240).unwrap();
        let now = app.follow_plugin_chunk(KEY, &plugin, last).expect("synced without the instance");
        assert_ne!(now, last, "at the new revision");
        last = now;
    }
}

/// The project's state for the slot changing (an undo, a redo) still reaches the
/// instance: once it's free, if the audio thread has it.
#[test]
fn a_changed_state_still_reaches_the_instance() {
    let (mut app, plugin, id) = setup();
    let synced = app.follow_plugin_chunk(KEY, &plugin, ChunkSync::NEVER).expect("the first check takes the instance");
    let saved = {
        let mut p = plugin.park(deckard_plugins::Why::Test);
        p.set_param(id, 0.25);
        let chunk = p.save_chunk();
        p.set_param(id, 0.75);
        chunk
    };
    let doc = app.doc.clone().unwrap();
    crate::store_chunk(&mut doc.borrow_mut(), deckard_plugins::Slot::Sound { group: 0, sound: 0 }, saved).unwrap();
    let audio = plugin.park(deckard_plugins::Why::Test);
    assert_eq!(app.follow_plugin_chunk(KEY, &plugin, synced), None, "it needs the instance: next time");
    drop(audio);
    assert!(app.follow_plugin_chunk(KEY, &plugin, synced).is_some());
    assert!((plugin.park(deckard_plugins::Why::Test).knob_value(id) - 0.25).abs() < 1e-6, "the project's state is loaded");
}

/// The instance changing while its view isn't focused (a knob turned and stored), then
/// that edit undone: on focus again it takes the project's state back, though that is
/// the state last synced here.
#[test]
fn an_undo_after_an_unfocused_edit_reaches_the_instance() {
    let (mut app, plugin, id) = setup();
    let doc = app.doc.clone().unwrap();
    let slot = deckard_plugins::Slot::Sound { group: 0, sound: 0 };
    let store = |value: f64| {
        let mut p = plugin.park(deckard_plugins::Why::Test);
        p.set_param(id, value);
        let chunk = p.save_chunk();
        p.mark_saved(chunk.clone());
        drop(p);
        crate::store_chunk(&mut doc.borrow_mut(), slot, chunk.clone()).unwrap();
        chunk
    };
    let first = store(0.25);
    let synced = app.follow_plugin_chunk(KEY, &plugin, ChunkSync::NEVER).expect("synced");
    // (Another edit between, so the two stores are two undo steps.)
    doc.borrow_mut().set_pattern_length(0, 0, 17 * 240).unwrap();
    // Not focused: turned and stored, nothing synced.
    store(0.75);
    assert!(doc.borrow_mut().undo());
    let undone = doc.borrow().chain_slots(KEY.0).unwrap()[KEY.1].plugin.as_ref().unwrap().chunk.to_vec();
    assert_eq!(undone, first, "the undo puts the first state back");
    assert!(app.follow_plugin_chunk(KEY, &plugin, synced).is_some());
    assert!((plugin.park(deckard_plugins::Why::Test).knob_value(id) - 0.25).abs() < 1e-6, "the instance took the undone state");
}
