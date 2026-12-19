//! Whether a sound has been set up: what lights its pad and colours its row.

use crate::Sound;

impl Sound {
    /// Something in it: a plug-in, samples, a name of its own, a MIDI output or an audio
    /// input. (Notes in its patterns count too; the project knows those.)
    pub fn in_use(&self) -> bool {
        // (A Sampler whose module didn't become a slot still has samples.)
        !self.slots.is_empty()
            || !self.instrument.is_empty()
            || self.sampler.as_ref().is_some_and(|sm| sm.zones.iter().any(|z| !z.sample.path.is_empty()))
            || self.has_own_name()
            || self.channel.midi_out != crate::MidiDest::None
            || self.channel.audio_in != crate::AudioSource::None
    }
}

#[cfg(test)]
#[path = "sound_use_tests.rs"]
mod tests;
