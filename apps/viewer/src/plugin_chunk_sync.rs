//! The focused plug-in takes the project's state for its slot when that changed there
//! (an undo, a redo): the engine does that once it runs, and nothing else did before.
//!
//! While the instance is held the audio thread skips it (a block of silence: a click).
//! So it's held only to load a state: whether the project's state for the slot is the
//! one the instance was last loaded from or saved as is told without it
//! ([`deckard_plugins::SharedPlugin::chunk_is`]). Every other edit (a pattern's length,
//! a note, a knob of another plug-in) leaves the instance free.
//!
//! The instance is asked each time, not what was last synced here: while the view
//! wasn't focused the instance may have changed (its knob turned, then undone).

/// What [`crate::App::follow_plugin_chunk`] last synced to a view's instance: the
/// document revision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ChunkSync {
    rev: u64,
}

impl ChunkSync {
    /// Nothing synced yet.
    pub(crate) const NEVER: ChunkSync = ChunkSync { rev: u64::MAX };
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
        // Already holding it (an edit elsewhere, or its own edit, stored): nothing to load,
        // nothing to park.
        if p.chunk_is(&pr.chunk) {
            return Some(ChunkSync { rev });
        }
        let mut g = p.try_park(deckard_plugins::Why::LoadState)?;
        if let Err(e) = g.load_chunk(&pr.chunk) {
            self.status = format!("{}: {e}", pr.name);
        }
        self.plugin_params.borrow_mut().remove(&key);
        Some(ChunkSync { rev })
    }
}

#[cfg(test)]
#[path = "plugin_chunk_sync_tests.rs"]
mod tests;
