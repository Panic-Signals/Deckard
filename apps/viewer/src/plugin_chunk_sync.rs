//! The focused plug-in takes the project's state for its slot when that changed there
//! (an undo, a redo): the engine does that once it runs, and nothing else did before.
//!
//! Checking means holding the instance, and while it's held the audio thread skips it
//! (a block of silence: a click). So it's held only when the project's state for the
//! slot is not the one last synced. Every other edit (a pattern's length, a note, a
//! knob of another plug-in) leaves the state alone and the instance free.

use std::hash::{Hash, Hasher};

/// What [`crate::App::follow_plugin_chunk`] last synced to a view's instance: the
/// document revision, and a fingerprint of the slot's state in the project then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChunkSync {
    rev: u64,
    state: Option<u64>,
}

impl ChunkSync {
    /// Nothing synced yet: the first check holds the instance.
    pub(crate) const NEVER: ChunkSync = ChunkSync { rev: u64::MAX, state: None };
}

/// A fingerprint of a plug-in's saved state.
fn fingerprint(chunk: &[u8]) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    chunk.hash(&mut h);
    h.finish()
}

impl crate::App {
    /// Load the project's state for slot `key` into its instance `p` if it differs from
    /// what the instance was loaded from or last saved (as [`deckard_plugins::Host::instance`]
    /// does, so it's no edit); not while the audio thread holds it (again next time).
    /// Returns what was synced, if the check ran (or was already current).
    pub(crate) fn follow_plugin_chunk(
        &mut self,
        key: (deckard_doc::Chain, usize),
        p: &deckard_plugins::Shared,
        synced: ChunkSync,
    ) -> Option<ChunkSync> {
        let doc = self.doc.clone()?;
        let d = doc.borrow();
        let rev = d.revision();
        if rev == synced.rev {
            return Some(synced);
        }
        let pr = d.chain_slots(key.0).and_then(|s| s.get(key.1)).and_then(|s| s.plugin.as_ref())?;
        let state = Some(fingerprint(&pr.chunk));
        // An edit elsewhere: the slot's state is the one already synced.
        if state == synced.state {
            return Some(ChunkSync { rev, state });
        }
        // Already holding it (its own edit, stored): nothing to load, nothing to park.
        if p.chunk_is(&pr.chunk) {
            return Some(ChunkSync { rev, state });
        }
        let mut g = p.try_park(deckard_plugins::Why::LoadState)?;
        if let Err(e) = g.load_chunk(&pr.chunk) {
            self.status = format!("{}: {e}", pr.name);
        }
        Some(ChunkSync { rev, state })
    }
}

#[cfg(test)]
#[path = "plugin_chunk_sync_tests.rs"]
mod tests;
