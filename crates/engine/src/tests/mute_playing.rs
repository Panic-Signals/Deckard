//! Muting what plays while it plays, as the app does it (an edit, adopted by the
//! engine playing): it goes silent without a stop and start.

use super::*;
use deckard_model::{Group, Note, Pattern, PluginRef, Scene, Section, SlotInfo, Sound};

/// One sound playing DECKARD's own synth: a note as long as its one-bar pattern.
fn synth_project() -> Project {
    let class = deckard_plugins::native::CLASSES[0];
    let plugin = PluginRef { id: class.plugin_id(), name: class.name.into(), ..Default::default() };
    let note = Note {
        ratchet: Default::default(),
        expr: None,
        sound: 0,
        position: 0,
        length: 4 * PPQ,
        pitch: 60,
        velocity: 100,
        probability: 100,
    };
    Project {
        tempo: 120.0,
        numerator: 4,
        denominator: 4,
        groups: vec![Group {
            level: 0.75,
            sounds: vec![Sound {
                level: 0.75,
                instrument: "PluginHost".into(),
                plugin: Some(plugin.clone()),
                slots: vec![SlotInfo {
                    module: "PluginHost".into(),
                    name: class.name.into(),
                    active: true,
                    plugin: Some(plugin),
                    params: Vec::new(),
                }],
                ..Default::default()
            }],
            patterns: vec![Pattern { length: 4 * PPQ, notes: vec![note], ..Default::default() }],
            ..Default::default()
        }],
        scenes: vec![Scene { patterns: vec![(0, 0)], ..Default::default() }],
        sections: vec![Section { scene: Some(0), length: 4 * PPQ, auto: false }],
        ..Default::default()
    }
}

/// As in Maschine: a muted plug-in sound plays the note it holds to its end and starts
/// no more; with Audio Mute, or its group muted, it is silent at once.
#[test]
fn a_looping_synth_muted_while_it_plays_ends_its_note_and_starts_no_more() {
    let p = synth_project();
    let chains0 = Engine::new(&p, None, 48_000, Mode::Arrangement, &mut SampleCache::default()).1.chains;
    let mutes: [(&str, bool, fn(&mut Project)); 3] = [
        ("sound", true, |p| p.groups[0].sounds[0].muted = true),
        ("sound, audio mute", false, |p| {
            p.groups[0].sounds[0].muted = true;
            p.groups[0].sounds[0].channel.audio_mute = true;
        }),
        ("group", false, |p| p.groups[0].muted = true),
    ];
    for (what, rings, mute) in mutes {
        for ahead in [None, Some(4096)] {
            let mut muted = p.clone();
            mute(&mut muted);
            // Muted half a second in; the note ends (and the loop comes round) at 2 s.
            let out = render_with(&p, ahead, 256, 6.0, |k, e, cache| {
                if k != 94 {
                    return;
                }
                let (fresh, _) = Engine::new_after(&muted, Some((&p, chains0.as_slice())), None, 48_000, e.mode(), cache);
                drop(e.adopt(fresh, &muted));
            });
            let peak = |a: f64, b: f64| out[(a * 96_000.0) as usize..(b * 96_000.0) as usize].iter().fold(0f32, |m, x| m.max(x.abs()));
            let said = format!("{what}, ahead {ahead:?}");
            assert!(peak(0.1, 0.4) > 0.01, "{said}: it played before the mute");
            if rings {
                assert!(peak(1.0, 1.9) > 0.01, "{said}: its note plays on to its end: {}", peak(1.0, 1.9));
            } else {
                assert!(peak(1.0, 1.9) < 1e-4, "{said}: silent at once: {}", peak(1.0, 1.9));
            }
            assert!(peak(3.5, 6.0) < 1e-4, "{said}: no note after the mute: {}", peak(3.5, 6.0));
        }
    }
}
