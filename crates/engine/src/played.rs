//! Which plug-in instance an engine was given for each slot, so an edit keeps a
//! playing instance only when the slot still holds that very instance.
//!
//! A new instance can be put in a slot before the engine takes the edit (an instrument
//! changed to a fresh copy of itself, whose knobs the app reads first). That instance
//! already holds what the document now holds, which looks just like a knob turn saved
//! back into the document: without this record the engine kept the old instance
//! playing, with the old sound.
use deckard_plugins::{Shared, SharedPlugin, Slot};
use std::collections::HashMap;
use std::sync::{Arc, Weak};

#[derive(Default)]
pub(crate) struct Played(HashMap<Slot, Weak<SharedPlugin>>);

impl Played {
    /// `slot` is played by `p` from now on.
    pub(crate) fn note(&mut self, slot: Slot, p: &Shared) {
        self.0.insert(slot, Arc::downgrade(p));
    }

    /// Whether `p` is the instance an engine was last given for `slot`.
    pub(crate) fn is(&self, slot: Slot, p: &Shared) -> bool {
        self.0.get(&slot).is_some_and(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(p)))
    }
}

#[cfg(test)]
#[path = "played_tests.rs"]
mod tests;
