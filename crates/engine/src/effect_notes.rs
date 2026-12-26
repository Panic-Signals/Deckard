//! A Sound's notes also reach hosted inserts with an event input.
use crate::{Engine, FxChain, FxUnit, Shared, Unit};

impl Unit {
    pub(crate) fn note_input(&self) -> Option<&Shared> {
        match &self.fx {
            FxUnit::Plugin { plugin, .. } if plugin.has_note_input() => Some(plugin),
            _ => None,
        }
    }
}

impl FxChain {
    pub(crate) fn note_on(&mut self, pitch: i64, velocity: i64, id: u64) -> bool {
        let Some(notes) = &mut self.notes else { return false };
        let mut sent = false;
        for plugin in self.units.iter().filter(|u| u.target > 0.0).filter_map(Unit::note_input) {
            sent |= plugin.audio_note_on(pitch, velocity);
        }
        if sent {
            notes[pitch.clamp(0, 127) as usize] = id;
        }
        sent
    }

    /// A finite note-off belongs to its own hit, even when a Sampler plays both
    /// hits of a retrigger. An explicit key release ends the current hit.
    pub(crate) fn note_off(&self, pitch: i64, id: Option<u64>) {
        let Some(notes) = &self.notes else { return };
        if id.is_none_or(|id| id == notes[pitch.clamp(0, 127) as usize]) {
            for plugin in self.units.iter().filter_map(Unit::note_input) {
                plugin.audio_note_off(pitch);
            }
        }
    }

    pub(crate) fn release_notes(&self) {
        if self.notes.is_some() {
            for plugin in self.units.iter().filter_map(Unit::note_input) {
                plugin.audio_all_notes_off();
            }
        }
    }

    pub(crate) fn carry_notes(&mut self, old: &Self) {
        if let (Some(notes), Some(was)) = (&mut self.notes, &old.notes) {
            **notes = **was;
            for plugin in old.units.iter().filter_map(Unit::note_input) {
                if !self.units.iter().filter_map(Unit::note_input).any(|p| std::sync::Arc::ptr_eq(p, plugin)) {
                    plugin.audio_all_notes_off();
                }
            }
        } else {
            old.release_notes();
        }
    }
}

impl Engine {
    pub(crate) fn sound_effects(&self, group: usize, sound: usize) -> Option<&FxChain> {
        self.fx.get(group)?.get(sound)?.as_ref()
    }

    pub(crate) fn release_effect_notes(&self) {
        for chain in self.fx.iter().flatten().flatten() {
            chain.release_notes();
        }
    }
}
