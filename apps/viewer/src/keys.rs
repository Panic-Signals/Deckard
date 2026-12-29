//! The computer keyboard as a MIDI keyboard (Keys, ⌘K), as Maschine's (software
//! manual, "Using your computer keyboard as a MIDI keyboard"): the two rows A W S E D F
//! T G Y H U J K O L P ; ' play 18 keys, C to F an octave and a half up, from C3; Z / X
//! move them an octave down / up, C / V the velocity down / up. They play the focused
//! sound at their pitch, and REC records them as it records the pads.

use eframe::egui::{self, Key};
use std::sync::{Arc, Weak};

const C3: i64 = 60;

/// The keys of the two rows, in pitch order from the bottom C.
const ROW: [Key; 18] = [
    Key::A,
    Key::W,
    Key::S,
    Key::E,
    Key::D,
    Key::F,
    Key::T,
    Key::G,
    Key::Y,
    Key::H,
    Key::U,
    Key::J,
    Key::K,
    Key::O,
    Key::L,
    Key::P,
    Key::Semicolon,
    Key::Quote,
];

/// Semitones above the range's bottom key that `key` plays.
pub fn offset(key: Key) -> Option<i64> {
    ROW.iter().position(|k| *k == key).map(|i| i as i64)
}

/// Velocity steps (C / V).
const VELOCITY_STEP: i64 = 16;

pub struct Keys {
    pub on: bool,
    /// The bottom key's pitch (C3 = 60).
    pub base: i64,
    pub velocity: i64,
    /// Pitches held, by the key holding each.
    pub held: Vec<(Key, i64)>,
    /// Last time QWERTY note or octave input was used.
    pub last_used: Option<std::time::Instant>,
    pub(crate) slice: Option<SliceKeyEdit>,
}

pub(crate) struct SliceKeyEdit {
    pub sample: Weak<deckard_engine::sample::Sample>,
    pub index: usize,
    pub start: usize,
    pub remainder: f64,
    pub nudging: bool,
}

impl Default for Keys {
    fn default() -> Keys {
        Keys { on: false, base: C3, velocity: 100, held: Vec::new(), last_used: None, slice: None }
    }
}

impl crate::App {
    pub(super) fn keyboard_keys(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::K)) {
            self.toggle_keys();
        }
        let slicing = self.keys.on && self.qwerty_slicing_active();
        if !slicing {
            self.keys.slice = None;
        }
        if !self.keys.on {
            return;
        }
        if slicing {
            let wave = ctx.data(|d| d.get_temp::<egui::Id>(egui::Id::new("slice-wave-focus")));
            if self.renaming.is_some() || ctx.memory(|m| m.top_modal_layer().is_some() || m.focused().is_some_and(|id| Some(id) != wave)) {
                return;
            }
        } else if ctx.egui_wants_keyboard_input() {
            return;
        }
        let events = ctx.input(|i| i.events.clone());
        let mut consumed = Vec::new();
        for (event_index, event) in events.into_iter().enumerate() {
            let egui::Event::Key { key, pressed: down, repeat, modifiers, .. } = event else { continue };
            if slicing && down && modifiers.is_none() && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                self.sampling.zoom_slice_waveform(key == Key::ArrowUp);
                consumed.push(event_index);
                continue;
            }
            if slicing && matches!(key, Key::ArrowLeft | Key::ArrowRight) && (modifiers.is_none() || modifiers.shift_only()) {
                if down && self.qwerty_nudge(key == Key::ArrowRight, modifiers.shift) {
                    consumed.push(event_index);
                }
                continue;
            }
            let note_offset = offset(key);
            if repeat || !(modifiers.is_none() || slicing && modifiers.shift_only() && note_offset.is_some()) {
                continue;
            }
            if slicing
                && down
                && let Some(offset) = note_offset
            {
                if let Ok(index) = usize::try_from(self.keys.base + offset - C3)
                    && let Some(start) = self.qwerty_slice(index, !modifiers.shift)
                    && let Some(sample) = self.sampling.sample.as_ref()
                {
                    let sample = Arc::downgrade(sample);
                    let remainder = self
                        .keys
                        .slice
                        .as_ref()
                        .filter(|s| s.index == index && s.start == start && s.sample.ptr_eq(&sample))
                        .map_or(0.0, |s| s.remainder);
                    self.keys.slice = Some(SliceKeyEdit { sample, index, start, remainder, nudging: false });
                }
                continue;
            }
            // Releases still go through Keys, so notes held before switching to
            // Manual can end. Slice presses never register as held MIDI notes.
            match self.keys.key(key, down) {
                Some(KeyAct::NoteOn(pitch, velocity)) => self.key_note(pitch, velocity),
                Some(KeyAct::NoteOff(pitch)) => self.key_note(pitch, 0),
                Some(KeyAct::Changed) => self.status = self.keys.summary(),
                None => {}
            }
        }
        if !consumed.is_empty() {
            ctx.input_mut(|i| {
                let mut index = 0;
                i.events.retain(|_| {
                    let keep = consumed.binary_search(&index).is_err();
                    index += 1;
                    keep
                });
            });
        }
    }
}

/// What a key does with Keys on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyAct {
    NoteOn(i64, i64),
    NoteOff(i64),
    /// The range or the velocity moved (shown briefly).
    Changed,
}

impl Keys {
    /// A key pressed (`down`) or released: the notes to start or end, or a setting.
    pub fn key(&mut self, key: Key, down: bool) -> Option<KeyAct> {
        if let Some(o) = offset(key) {
            if down {
                self.last_used = Some(std::time::Instant::now());
            }
            let pitch = (self.base + o).clamp(0, 127);
            return if down {
                if self.held.iter().any(|(k, _)| *k == key) {
                    return None;
                }
                self.held.push((key, pitch));
                Some(KeyAct::NoteOn(pitch, self.velocity))
            } else {
                let i = self.held.iter().position(|(k, _)| *k == key)?;
                Some(KeyAct::NoteOff(self.held.remove(i).1))
            };
        }
        if !down {
            return None;
        }
        match key {
            Key::Z => self.base = (self.base - 12).max(0),
            Key::X => self.base = (self.base + 12).min(120),
            Key::C => self.velocity = (self.velocity - VELOCITY_STEP).max(1),
            Key::V => self.velocity = (self.velocity + VELOCITY_STEP).min(127),
            _ => return None,
        }
        self.last_used = Some(std::time::Instant::now());
        Some(KeyAct::Changed)
    }

    /// What the overlay says: the range and the velocity.
    pub fn summary(&self) -> String {
        format!("Keys: {} – {}, velocity {}", note_name(self.base), note_name(self.base + 17), self.velocity)
    }
}

/// "C3" for 60 (Maschine's names).
pub fn note_name(pitch: i64) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    format!("{}{}", NAMES[pitch.rem_euclid(12) as usize], pitch.div_euclid(12) - 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_play_eighteen_keys_from_c3() {
        assert_eq!(offset(Key::A), Some(0));
        assert_eq!(offset(Key::W), Some(1));
        assert_eq!(offset(Key::K), Some(12));
        assert_eq!(offset(Key::Quote), Some(17));
        assert_eq!(offset(Key::Q), None);
        let k = Keys::default();
        assert_eq!(k.summary(), "Keys: C3 – F4, velocity 100");
    }

    #[test]
    fn keys_hold_notes_and_move_the_range_and_velocity() {
        let mut k = Keys::default();
        assert_eq!(k.key(Key::S, true), Some(KeyAct::NoteOn(62, 100)));
        assert_eq!(k.key(Key::S, true), None, "a held key's repeat plays nothing");
        assert_eq!(k.key(Key::S, false), Some(KeyAct::NoteOff(62)));
        assert_eq!(k.key(Key::Z, true), Some(KeyAct::Changed));
        assert_eq!(k.key(Key::A, true), Some(KeyAct::NoteOn(48, 100)));
        // A note keeps its pitch to its release even if the range moves meanwhile.
        k.key(Key::X, true);
        k.key(Key::X, true);
        assert_eq!(k.key(Key::A, false), Some(KeyAct::NoteOff(48)));
        k.key(Key::V, true);
        assert_eq!(k.velocity, 116);
        for _ in 0..10 {
            k.key(Key::C, true);
        }
        assert_eq!(k.velocity, 1);
    }
}
