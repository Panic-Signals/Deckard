//! A plug-in instrument hears the side-chain routed to its slot (as an effect does):
//! Tribe's ring and cross modulation by another sound.

use super::*;
use deckard_model::{AudioDest, ScSource};
use deckard_plugins::native::Class;

/// An instrument that plays what its side-chain brings it (silence without one).
struct Hear;

impl deckard_plugins::native::Engine for Hear {
    fn set_param(&mut self, _: u32, _: f64) {}
    fn note_on(&mut self, _: u8, _: u8) {}
    fn note_off(&mut self, _: u8) {}
    fn reset(&mut self) {}
    fn has_sidechain(&self) -> bool {
        true
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: &Transport) {
        left.fill(0.0);
        right.fill(0.0);
    }
    fn process_sc(&mut self, left: &mut [f32], right: &mut [f32], sidechain: Option<(&[f32], &[f32])>, t: &Transport) {
        match sidechain {
            Some((sl, sr)) => {
                left.copy_from_slice(&sl[..left.len()]);
                right.copy_from_slice(&sr[..right.len()]);
            }
            None => self.process(left, right, t),
        }
    }
}

static HEAR: Class = Class {
    cid: *b"DKRDTESTHEARIN01",
    name: "Hear",
    instrument: true,
    params: &[],
    pages: &[],
    make: |_| Box::new(Hear),
    scope: false,
    live_only: false,
};

/// An instrument that plays a steady 1.0 with no side-chain, and the side-chain when
/// it has one.
struct Gate;

impl deckard_plugins::native::Engine for Gate {
    fn set_param(&mut self, _: u32, _: f64) {}
    fn note_on(&mut self, _: u8, _: u8) {}
    fn note_off(&mut self, _: u8) {}
    fn reset(&mut self) {}
    fn has_sidechain(&self) -> bool {
        true
    }
    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: &Transport) {
        left.fill(1.0);
        right.fill(1.0);
    }
    fn process_sc(&mut self, left: &mut [f32], right: &mut [f32], sidechain: Option<(&[f32], &[f32])>, t: &Transport) {
        match sidechain {
            Some((sl, sr)) => {
                left.copy_from_slice(&sl[..left.len()]);
                right.copy_from_slice(&sr[..right.len()]);
            }
            None => self.process(left, right, t),
        }
    }
}

static GATE: Class = Class {
    cid: *b"DKRDTESTGATEIN01",
    name: "Gate",
    instrument: true,
    params: &[],
    pages: &[],
    make: |_| Box::new(Gate),
    scope: false,
    live_only: false,
};

/// The Side-Chain Input settings the effects' test (`sidechain_ducks_a_plugin_effect`)
/// uses, at `gain`.
fn sc_params(gain: f64) -> Vec<(String, f64)> {
    vec![("side_chain_filter/gain".into(), gain), ("side_chain_filter/center_freq".into(), 0.5), ("side_chain_filter/width".into(), 0.5)]
}

/// Make sound `s` of group 0 play `class` as its instrument (slot 0).
fn give_instrument(p: &mut Project, s: usize, class: &Class, params: Vec<(String, f64)>) {
    let snd = &mut p.groups[0].sounds[s];
    let mut slot = plugin_slot(class);
    slot.params = params;
    snd.sampler = None;
    snd.instrument = "PluginHost".into();
    snd.plugin = slot.plugin.clone();
    snd.slots = vec![slot];
}

/// Sound 0 plays `class`, its instrument slot side-chained from sound 1 (a click
/// routed nowhere, so unheard), at Side-Chain Input gain `gain`.
fn listening(class: &Class, gain: f64) -> Project {
    let mut p = project();
    p.groups[0].patterns[0].notes.clear();
    let click = p.groups[0].sounds[0].clone();
    p.groups[0].sounds.push(click);
    p.groups[0].sounds[1].channel.dest = AudioDest::None;
    give_instrument(&mut p, 0, class, sc_params(gain));
    p.groups[0].sounds[0].channel.sidechain = vec![(0, ScSource::Sound(0, 1))];
    p
}

fn instance(class: &'static Class) -> Shared {
    let id = deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).expect("an id");
    deckard_plugins::Plugin::native(class, id, class.name, 48_000.0).shared()
}

/// A stopped engine for `p` whose sounds `plugins` play those classes, and whose
/// sounds with a Sampler (other than sound 0) play a one-frame click.
fn engine(p: &Project, plugins: &[(usize, &'static Class)]) -> (Engine, SampleCache, Vec<Vec<bool>>) {
    let mut frames = vec![[0f32; 2]; 100];
    frames[0] = [1.0, 1.0];
    engine_with(p, plugins.iter().map(|&(s, class)| (s, instance(class))).collect(), frames)
}

/// As [`engine`], with these plug-in instances, the Sampler sounds playing `frames`.
fn engine_with(p: &Project, plugins: Vec<(usize, Shared)>, frames: Vec<[f32; 2]>) -> (Engine, SampleCache, Vec<Vec<bool>>) {
    let mut cache = SampleCache::default();
    for (s, plugin) in plugins {
        cache.test_plugins.push((Slot::Sound { group: 0, sound: s }, plugin));
    }
    let (mut e, report) = Engine::new(p, None, 48_000, Mode::Arrangement, &mut cache);
    set_sample(&mut e, frames, &[], false);
    // (`set_sample` gives sound 0 the click too: it plays its plug-in only.)
    e.sounds[0][0] = None;
    e.sequencing = false;
    (e, cache, report.chains)
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |m, v| m.max(v.abs()))
}

/// The first block (`frames` long) of `p` with Hear on sound 0, the click on sound 1
/// played at frame 0 when `with_source`.
fn first_block(p: &Project, with_source: bool, frames: usize) -> Vec<f32> {
    let (mut e, _, _) = engine(p, &[(0, &HEAR)]);
    e.note_on(0, 0, 60, 127, 960);
    if with_source {
        e.note_on(0, 1, 60, 127, 960);
    }
    let mut out = vec![0f32; 2 * frames];
    e.process(&mut out);
    out
}

#[test]
fn an_instrument_hears_its_side_chain() {
    let p = listening(&HEAR, 0.5);
    let heard = peak(&first_block(&p, true, 4800));
    let alone = peak(&first_block(&p, false, 4800));
    assert!(heard > 0.5, "the click comes out of the instrument: {heard}");
    assert_eq!(alone, 0.0, "nothing without the source playing");
}

#[test]
fn it_hears_it_in_the_same_block() {
    let p = listening(&HEAR, 0.5);
    let out = first_block(&p, true, 512);
    let first = out[0].abs().max(out[1].abs());
    assert!(first > 0.5, "the click is in frame 0 of the output, not a block later: {first}");
    assert!(peak(&out[2..]) < first, "and it is the loudest frame: {} vs {first}", peak(&out[2..]));
}

#[test]
fn the_side_chain_gain_applies() {
    let default = peak(&first_block(&listening(&HEAR, 0.5), true, 4800));
    let lowest = peak(&first_block(&listening(&HEAR, 0.0), true, 4800));
    assert!(default > 0.5, "heard: {default}");
    assert!(lowest > 0.0 && lowest < default * 0.5, "Gain at its lowest is quieter: {lowest} vs {default}");
}

/// A steady level: the last frame of a few blocks.
fn level(e: &mut Engine) -> f32 {
    let mut out = vec![0f32; 2 * 512];
    for _ in 0..8 {
        e.process(&mut out);
    }
    out[1022].abs()
}

/// Gate on sound 0, side-chained from silent sound 1 when `routed`; sound 2's
/// Limiter listens to sound 1 too, so the side-chains' buffers are the same either
/// way and an edit between the two keeps sound 0's instrument as it plays.
fn gated(routed: bool) -> Project {
    let mut p = listening(&GATE, 0.5);
    if !routed {
        p.groups[0].sounds[0].channel.sidechain.clear();
    }
    let mut other = p.groups[0].sounds[1].clone();
    other.sampler = None;
    other.slots =
        vec![deckard_model::SlotInfo { module: "Limiter".into(), name: "Limiter".into(), active: true, plugin: None, params: Vec::new() }];
    other.channel.sidechain = vec![(0, ScSource::Sound(0, 1))];
    p.groups[0].sounds.push(other);
    p
}

/// Play `from`, then take up `to` as an edit while playing does: the level before
/// and after.
fn edit_gated(from: &Project, to: &Project) -> (f32, f32) {
    assert_eq!(
        crate::sidechain::sidechain_index(from),
        crate::sidechain::sidechain_index(to),
        "(the same side-chains: the edit keeps what plays)"
    );
    let (mut e, mut cache, chains) = engine(from, &[(0, &GATE)]);
    let before = level(&mut e);
    let (fresh, _) = Engine::new_after(to, Some((from, chains.as_slice())), None, 48_000, e.mode(), &mut cache);
    drop(e.adopt(fresh, to));
    (before, level(&mut e))
}

#[test]
fn removing_the_route_frees_the_instrument() {
    let (before, after) = edit_gated(&gated(true), &gated(false));
    assert_eq!(before, 0.0, "routed to a silent source: silence");
    assert!(after > 0.1, "no route: its own steady level: {after}");
}

#[test]
fn adding_a_route_reaches_a_kept_instrument() {
    let (before, after) = edit_gated(&gated(false), &gated(true));
    assert!(before > 0.1, "no route: its own steady level: {before}");
    assert_eq!(after, 0.0, "routed to a silent source: silence");
}

#[test]
fn a_bypassed_instrument_does_not_listen() {
    let mut p = listening(&HEAR, 0.5);
    p.groups[0].sounds[0].slots[0].active = false;
    assert!(crate::sidechain::sidechain_listeners(&p).is_empty());
    assert!(crate::sidechain::sidechain_index(&p).is_empty());
    // In the engine: its instrument has no side-chain, so it renders with the others
    // (not in the listening pass), and may be rendered ahead.
    let (e, _, _) = engine(&p, &[(0, &HEAR)]);
    assert!(e.instruments[0][0].as_ref().expect("its instrument").sidechain.is_none());
    assert!(!e.live_hint[0][0]);
}

#[test]
fn an_instrument_classified_plugin_in_a_later_slot_does_not_listen() {
    // Sound 0: its Sampler in slot 0, and a plug-in whose id says instrument in slot
    // 1, the route to that slot: nothing hears it, as before.
    let mut p = listening(&HEAR, 0.5);
    let sampler = p.groups[0].sounds[1].sampler.clone();
    let snd = &mut p.groups[0].sounds[0];
    snd.plugin = None;
    snd.instrument = "Sampler".into();
    snd.sampler = sampler;
    let mut later = plugin_slot(&HEAR);
    later.params = sc_params(0.5);
    let snd = &mut p.groups[0].sounds[0];
    snd.slots = vec![
        deckard_model::SlotInfo { module: "Sampler".into(), name: "Sampler".into(), active: true, plugin: None, params: Vec::new() },
        later,
    ];
    snd.channel.sidechain = vec![(1, ScSource::Sound(0, 1))];
    assert!(crate::sidechain::sidechain_index(&p).is_empty());
    assert!(crate::sidechain::sidechain_listeners(&p).is_empty());
    let (e, _, _) = engine(&p, &[]);
    assert!(!e.live_hint[0][0], "no reason to play live");
}

/// Hear on sound 0, side-chained from Gate on sound 1 (routed nowhere, a steady 1.0),
/// at Side-Chain Input gain `gain`; slot 0 has one setting besides, `other`.
fn hearing_gate(gain: f64, other: f64) -> Project {
    let mut p = listening(&HEAR, gain);
    p.groups[0].sounds[0].slots[0].params.push(("other".into(), other));
    give_instrument(&mut p, 1, &GATE, Vec::new());
    p
}

/// Play `from`, then take up `to` as an edit while playing: the level before and
/// after, and whether the edit kept sound 0's instrument.
fn edit_hearing(from: &Project, to: &Project) -> (f32, f32, bool) {
    let (mut e, mut cache, chains) = engine(from, &[(0, &HEAR), (1, &GATE)]);
    let before = level(&mut e);
    let (fresh, _) = Engine::new_after(to, Some((from, chains.as_slice())), None, 48_000, e.mode(), &mut cache);
    let kept = fresh.reuse[0][0].as_ref().is_some_and(|r| r.instrument);
    drop(e.adopt(fresh, to));
    (before, level(&mut e), kept)
}

#[test]
fn only_the_side_chain_settings_remake_a_listening_instrument() {
    let (before, after, kept) = edit_hearing(&hearing_gate(0.5, 0.0), &hearing_gate(0.5, 1.0));
    assert!(before > 0.1, "it hears Gate: {before}");
    assert!(kept, "another setting of its slot keeps the instrument (and its filter) as it plays");
    assert_eq!(after, before, "and it sounds the same");
    let (before, after, kept) = edit_hearing(&hearing_gate(0.5, 0.0), &hearing_gate(0.0, 0.0));
    assert!(!kept, "a Side-Chain Input setting makes it anew");
    assert!(after < before * 0.5, "with the new gain: {after} vs {before}");
}

#[test]
fn a_sampler_instrument_slot_does_not_listen() {
    let mut p = listening(&HEAR, 0.5);
    let snd = &mut p.groups[0].sounds[0];
    snd.plugin = None;
    snd.instrument = "Sampler".into();
    snd.slots =
        vec![deckard_model::SlotInfo { module: "Sampler".into(), name: "Sampler".into(), active: true, plugin: None, params: Vec::new() }];
    assert!(crate::sidechain::sidechain_index(&p).is_empty());
}

#[test]
fn a_listening_instrument_can_feed_another() {
    // Sound 0: Hear A, listening to the click (sound 2); sound 1: Hear B, listening
    // to A. Only B is heard.
    let mut p = listening(&HEAR, 0.5);
    let click = p.groups[0].sounds[1].clone();
    p.groups[0].sounds.push(click);
    let heard_dest = p.groups[0].sounds[0].channel.dest;
    p.groups[0].sounds[0].channel.sidechain = vec![(0, ScSource::Sound(0, 2))];
    p.groups[0].sounds[0].channel.dest = AudioDest::None;
    give_instrument(&mut p, 1, &HEAR, sc_params(0.5));
    p.groups[0].sounds[1].channel.dest = heard_dest;
    p.groups[0].sounds[1].channel.sidechain = vec![(0, ScSource::Sound(0, 0))];
    let (mut e, _, _) = engine(&p, &[(0, &HEAR), (1, &HEAR)]);
    let run = |e: &mut Engine, with_source: bool| {
        if with_source {
            e.note_on(0, 2, 60, 127, 960);
        }
        let mut out = vec![0f32; 2 * 4800];
        e.process(&mut out);
        peak(&out)
    };
    let silent = run(&mut e, false);
    let heard = run(&mut e, true);
    assert_eq!(silent, 0.0, "nothing without the click");
    assert!(heard > 0.5, "B's output carries the click, through A: {heard}");
}

#[test]
fn a_listening_instrument_plays_live() {
    let p = listening(&GATE, 0.5);
    let (e, _, _) = engine(&p, &[(0, &GATE)]);
    assert!(e.live_hint[0][0], "its instrument listens: it plays live, not rendered ahead");
    let mut q = p.clone();
    q.groups[0].sounds[0].channel.sidechain.clear();
    let (e, _, _) = engine(&q, &[(0, &GATE)]);
    assert!(!e.live_hint[0][0], "(with no route it may be rendered ahead)");
}

/// Tribe from the plug-in crate, as the app finds it.
fn tribe_class() -> &'static Class {
    deckard_plugins::native::CLASSES.iter().copied().find(|c| c.name == "Tribe").expect("Tribe is registered")
}

/// One hit of Tribe (Ring Mod at full) on sound 0, side-chained from sound 1 (a
/// 300 Hz tone, routed nowhere) when `routed`, the tone playing when `partner`.
fn tribe_hit(routed: bool, partner: bool) -> Vec<f32> {
    let class = tribe_class();
    let mut p = listening(class, 0.5);
    if !routed {
        p.groups[0].sounds[0].channel.sidechain.clear();
    }
    let id = deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).expect("an id");
    let mut tribe = deckard_plugins::Plugin::native(class, id, class.name, 48_000.0);
    tribe.set_param(20, 1.0); // Ring Mod
    let tone = (0..48_000).map(|i| [(0.8 * (std::f64::consts::TAU * 300.0 * i as f64 / 48_000.0).sin()) as f32; 2]).collect();
    let (mut e, _, _) = engine_with(&p, vec![(0, tribe.shared())], tone);
    e.note_on(0, 0, 60, 127, 960);
    if partner {
        e.note_on(0, 1, 60, 127, 960);
    }
    let mut out = vec![0f32; 2 * 4800];
    e.process(&mut out);
    out
}

#[test]
fn tribe_ring_mod_follows_its_partner() {
    let silent = peak(&tribe_hit(true, false));
    let alone = tribe_hit(false, false);
    let with = tribe_hit(true, true);
    assert_eq!(silent, 0.0, "Ring Mod at full with a silent partner: silence");
    assert!(peak(&alone) > 0.05, "no route: the hit sounds: {}", peak(&alone));
    assert!(peak(&with) > 0.05, "the partner sounding: the hit sounds: {}", peak(&with));
    let diff = alone.iter().zip(&with).fold(0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(diff > 0.05, "and differs from the unrouted hit: {diff}");
}
