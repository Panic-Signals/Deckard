//! Side-chain bookkeeping: which sounds feed a side-chain, who listens, and the
//! buffer each source gets.

use super::sound_bus_id;
use deckard_model::Project;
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
/// active effects listen to it. Computed directly from `project` rather than `fresh.fx`,
/// because incremental [`Engine::new_after`] edits leave reused sound chains as `None`
/// in `fresh.fx` until [`Engine::keep_parts`] runs.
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
                if snd.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) {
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

/// Whether sound (`g`, `s`) feeds any active effect's side-chain.
pub(crate) fn sound_feeds_sidechain(project: &Project, g: usize, s: usize) -> bool {
    let feeds = |src| sidechain_sources(project, src).into_iter().any(|(sg, ss, _)| (sg, ss) == (g, s));
    project.groups.iter().enumerate().any(|(gi, grp)| {
        grp.channel.sidechain.iter().any(|&(slot, src)| {
            src != deckard_model::ScSource::Group(gi) && grp.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) && feeds(src)
        }) || grp.sounds.iter().enumerate().any(|(si, snd)| {
            (gi, si) != (g, s)
                && snd
                    .channel
                    .sidechain
                    .iter()
                    .any(|&(slot, src)| snd.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) && feeds(src))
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
                if s.slots.get(slot).is_some_and(|x| x.active && !x.is_instrument()) {
                    add(src);
                }
            }
        }
    }
    sc_index
}
