//! Side-chain bookkeeping: which sounds feed a side-chain, who listens, and the
//! buffer each source gets.

use super::sound_bus_id;
use crate::fx::sidechain::SidechainFilter;
use deckard_model::Project;
use deckard_plugins::MAX_BLOCK;
use std::collections::HashMap;

/// The sounds a side-chain source stands for: (group, sound, after its fader). As
/// Maschine taps them (docs/fx-*.md, null-tested): a sound before its fader (whatever
/// its output); a group as the sum of the sounds going into it, each after its fader.
pub(crate) fn sidechain_sources(project: &Project, src: deckard_model::ScSource) -> Vec<(usize, usize, bool)> {
    use deckard_model::AudioDest as D;
    match src {
        deckard_model::ScSource::Sound(g, s) => vec![(g, s, false)],
        deckard_model::ScSource::Group(g) => project
            .groups
            .iter()
            .enumerate()
            .flat_map(|(gi, grp)| grp.sounds.iter().enumerate().map(move |(si, snd)| (gi, si, snd)))
            .filter(|(gi, _, snd)| snd.channel.dest == D::Group(g) || (*gi == g && snd.channel.dest == D::Parent))
            .map(|(gi, si, _)| (gi, si, true))
            .collect(),
    }
}

/// Side-chain links between buses, as `(source, listener)` bus ids (a group's index, or
/// [`sound_bus_id`]): a sound that feeds a side-chain, and each group or sound whose
/// active effects (or plug-in instrument) listen to it. Computed directly from `project`
/// rather than `fresh.fx`, because incremental [`Engine::new_after`] edits leave reused
/// sound chains as `None` in `fresh.fx` until [`Engine::keep_parts`] runs.
///
/// [`Engine::new_after`]: crate::Engine::new_after
/// [`Engine::keep_parts`]: crate::Engine::keep_parts
pub(crate) fn sidechain_listeners(project: &Project) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (lg, grp) in project.groups.iter().enumerate() {
        for &(slot, src) in &grp.channel.sidechain {
            if src != deckard_model::ScSource::Group(lg) && grp.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) {
                for (sg, ss, _) in sidechain_sources(project, src) {
                    out.push((sound_bus_id(sg, ss), lg));
                }
            }
        }
        for (ls, snd) in grp.sounds.iter().enumerate() {
            for &(slot, src) in &snd.channel.sidechain {
                if snd.slots.get(slot).is_some_and(|x| slot_listens(slot, x)) {
                    for (sg, ss, _) in sidechain_sources(project, src) {
                        if (sg, ss) != (lg, ls) {
                            out.push((sound_bus_id(sg, ss), sound_bus_id(lg, ls)));
                        }
                    }
                }
            }
        }
    }
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether sound (`g`, `s`) feeds any side-chain listened to (see [`slot_listens`]).
pub(crate) fn sound_feeds_sidechain(project: &Project, g: usize, s: usize) -> bool {
    let feeds = |src| sidechain_sources(project, src).into_iter().any(|(sg, ss, _)| (sg, ss) == (g, s));
    project.groups.iter().enumerate().any(|(gi, grp)| {
        grp.channel.sidechain.iter().any(|&(slot, src)| {
            src != deckard_model::ScSource::Group(gi) && grp.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) && feeds(src)
        }) || grp.sounds.iter().enumerate().any(|(si, snd)| {
            (gi, si) != (g, s)
                && snd.channel.sidechain.iter().any(|&(slot, src)| snd.slots.get(slot).is_some_and(|x| slot_listens(slot, x)) && feeds(src))
        })
    })
}

/// Which sounds feed side-chains, each with its buffer: keys (group, sound, after the
/// fader).
pub(crate) fn sidechain_index(project: &Project) -> HashMap<(usize, usize, bool), usize> {
    let mut sc_index = HashMap::new();
    let mut add = |src| {
        for k in sidechain_sources(project, src) {
            let n = sc_index.len();
            sc_index.entry(k).or_insert(n);
        }
    };
    for (gi, g) in project.groups.iter().enumerate() {
        for &(slot, src) in &g.channel.sidechain {
            if src != deckard_model::ScSource::Group(gi) && g.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) {
                add(src);
            }
        }
        for s in &g.sounds {
            for &(slot, src) in &s.channel.sidechain {
                if s.slots.get(slot).is_some_and(|x| slot_listens(slot, x)) {
                    add(src);
                }
            }
        }
    }
    sc_index
}

/// Whether the module in a sound's slot `index` hears a side-chain routed to it: an
/// active effect, or an active plug-in in the instrument slot (the first). (Any
/// plug-in there: one without a side-chain input ignores what it is given. One a later
/// slot holds whose id says instrument is in no chain, and hears nothing.)
pub(crate) fn slot_listens(index: usize, slot: &deckard_model::SlotInfo) -> bool {
    slot.active && (!slot.is_instrument() || (index == 0 && slot.plugin.is_some()))
}

/// What a sound's plug-in instrument (its first slot) hears, as an edit compares it:
/// its routes and Side-Chain Input settings while it listens, else nothing. A change
/// makes the instrument anew, so a kept one never hears a route that has gone. (Its
/// slot's other settings don't: they leave it, and its filter's state, as it plays.)
pub(crate) fn instrument_routes(s: &deckard_model::Sound) -> Option<(Vec<deckard_model::ScSource>, Vec<(&str, f64)>)> {
    let slot = s.slots.first().filter(|x| slot_listens(0, x))?;
    let routes: Vec<_> = s.channel.sidechain.iter().filter(|(k, _)| *k == 0).map(|&(_, src)| src).collect();
    let filter = slot.params.iter().filter(|(k, _)| k.starts_with("side_chain_filter/")).map(|(k, v)| (k.as_str(), *v)).collect();
    (!routes.is_empty()).then_some((routes, filter))
}

/// What a plug-in instrument hears: its sources' buffers and its Side-Chain Input filter.
pub(crate) struct InstrumentListen {
    /// Indices into the engine's side-chain buffers.
    pub listen: Vec<usize>,
    pub filter: SidechainFilter,
    sl: Vec<f32>,
    sr: Vec<f32>,
}

impl InstrumentListen {
    pub fn new(listen: Vec<usize>, params: &[(String, f64)], sample_rate: f64) -> InstrumentListen {
        let mut filter = SidechainFilter::new(sample_rate);
        filter.set(params);
        InstrumentListen { listen, filter, sl: vec![0.0; MAX_BLOCK], sr: vec![0.0; MAX_BLOCK] }
    }

    /// What sound `s`'s instrument hears, given the side-chain buffers it would take
    /// (`listen`): `None` unless its slot listens and something is routed to it.
    pub fn of(s: &deckard_model::Sound, listen: Vec<usize>, sample_rate: f64) -> Option<InstrumentListen> {
        let slot = s.slots.first().filter(|x| slot_listens(0, x))?;
        (!listen.is_empty()).then(|| InstrumentListen::new(listen, &slot.params, sample_rate))
    }

    /// The side-chain for `n` frames (at most [`MAX_BLOCK`]) starting `offset` frames
    /// into the span: the sum of its sources in `bufs` (interleaved stereo, as
    /// `FxChain::run` reads them), filtered. `None` when it has no sources. No
    /// allocation: the audio thread runs this.
    pub fn take(&mut self, bufs: &[Vec<f32>], offset: usize, n: usize) -> Option<(&[f32], &[f32])> {
        if self.listen.is_empty() {
            return None;
        }
        let n = n.min(MAX_BLOCK);
        let (sl, sr) = (&mut self.sl[..n], &mut self.sr[..n]);
        sl.fill(0.0);
        sr.fill(0.0);
        for &b in &self.listen {
            let Some(buf) = bufs.get(b) else { continue };
            for f in 0..n {
                if let Some(x) = buf.get((offset + f) * 2..(offset + f) * 2 + 2) {
                    sl[f] += x[0];
                    sr[f] += x[1];
                }
            }
        }
        self.filter.process(sl, sr);
        Some((&self.sl[..n], &self.sr[..n]))
    }
}
