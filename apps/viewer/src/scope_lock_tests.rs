//! The synth scope is asked for every frame: a look at a picture that hasn't changed
//! must leave the plug-in to the audio thread, which plays silence for a block when it
//! finds the instance taken.

use crate::App;
use crate::settings::Settings;
use deckard_doc::Chain;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// A new project with Replicant on its first sound, focused.
fn app_with_replicant() -> (App, deckard_plugins::Shared) {
    let mut app = App { settings: Settings::default(), ..App::default() };
    app.new_project();
    (app.group, app.sound, app.chain_tab, app.channel) = (0, 0, crate::layout::ChainTab::Sound, false);
    let class = deckard_plugins::native::CLASSES.iter().find(|c| c.name == "Replicant").unwrap();
    app.add_slot(crate::layout::AddWhat::Plugin(crate::layout::native_entry(class)));
    app.slot = Some(0);
    let inst = app.slot_plugin_in(Chain::Sound(0, 0), 0).unwrap();
    (app, inst)
}

#[test]
fn looking_at_an_unchanged_scope_never_takes_the_plugin_from_the_audio_thread() {
    let (app, inst) = app_with_replicant();
    let first = app.scope_view().expect("Replicant has a scope");
    // The audio thread, asking for its plug-in as fast as it can.
    let (stop, missed) = (AtomicBool::new(false), AtomicU64::new(0));
    std::thread::scope(|s| {
        s.spawn(|| {
            while !stop.load(Ordering::Relaxed) {
                if inst.try_audio().is_err() {
                    missed.fetch_add(1, Ordering::Relaxed);
                }
            }
        });
        for _ in 0..5_000 {
            assert_eq!(app.scope_view().as_ref(), Some(&first));
        }
        stop.store(true, Ordering::Relaxed);
    });
    assert_eq!(missed.load(Ordering::Relaxed), 0, "the audio thread found its plug-in taken");
}

#[test]
fn the_scope_still_follows_a_knob() {
    let (app, inst) = app_with_replicant();
    let first = app.scope_view().expect("Replicant has a scope");
    inst.park(deckard_plugins::Why::Test).set_param(11, 0.05); // Cutoff
    let second = app.scope_view().expect("still a scope");
    assert_ne!(second, first, "the cutoff closed: another picture");
    assert_eq!(app.scope_view(), Some(second), "and it stays");
}
