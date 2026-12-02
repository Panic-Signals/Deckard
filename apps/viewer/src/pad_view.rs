//! The pattern editor's Audition (the speaker over the sound list) and Pad view: what
//! their buttons and the Pad view's settings do. Drawn in `layout/pad_view.rs`; the
//! switches are the app's settings (`Settings::audition`, `pad_view`, `focus_pinned`).

use crate::App;

/// What the Audition and Pad View buttons and the Pad view's settings ask for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PadAct {
    /// Audition on or off.
    Audition(bool),
    /// The Pad view in place of the sound list, or the list.
    Open(bool),
    /// On Focus: Pinned, or On Trigger.
    FocusPinned(bool),
    /// A setting (`base_key`, `choke_group`, `choke_mode`, `link_group`, `link_mode`) of
    /// every selected sound.
    Setting(&'static str, i64),
    /// Every selected sound's base key moved by so many semitones.
    KeyBy(i64),
}

impl App {
    pub(crate) fn pad_act(&mut self, a: PadAct) {
        match a {
            PadAct::Audition(on) => self.settings.audition = on,
            PadAct::Open(on) => self.settings.pad_view = on,
            PadAct::FocusPinned(on) => self.settings.focus_pinned = on,
            // (As the controller's knobs set them: every selected sound, one undo step.)
            PadAct::Setting(field, v) => return self.surface_act(deckard_surface::Action::SoundSetting(field, v)),
            PadAct::KeyBy(by) => return self.move_base_keys(by),
        }
        // (Tests don't write to the user's own settings.)
        if !cfg!(test) {
            self.settings.save();
        }
    }
}

/// The fields of a sound's channel the Pad view sets.
fn setting(c: &deckard_model::SoundChannel, field: &str) -> Option<i64> {
    Some(match field {
        "base_key" => c.base_key,
        "choke_group" => c.choke_group,
        "choke_mode" => c.choke_mode,
        "link_group" => c.link_group,
        "link_mode" => c.link_mode,
        _ => return None,
    })
}

/// A key as typed into the Pad view's Key: a note's name (C3 is 60, as the app names
/// them) or its number, kept to a MIDI key's 0–127. `None`: neither.
pub(crate) fn key_typed(typed: &str) -> Option<i64> {
    let t = typed.trim().to_ascii_uppercase();
    if let Ok(n) = t.parse::<i64>() {
        return Some(n.clamp(0, 127));
    }
    let split = t.find(|c: char| c == '-' || c.is_ascii_digit())?;
    let (name, octave) = t.split_at(split);
    let semitone = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"].iter().position(|n| *n == name)? as i64;
    let key = (octave.parse::<i64>().ok()? + 2) * 12 + semitone;
    (0..=127).contains(&key).then_some(key)
}

impl App {
    /// The sounds the Pad view's settings are for: the selection, or the focused sound.
    fn pad_sounds(&self) -> Vec<usize> {
        let n = self.group_len();
        self.selected_sounds_for(self.group, self.sound, n).unwrap_or_else(|| if self.sound < n { vec![self.sound] } else { Vec::new() })
    }

    /// A setting (`base_key`, `choke_group`, `choke_mode`, `link_group`, `link_mode`)
    /// of the selected sounds: the value they share, or `None` where they differ (the
    /// Pad view's MULTI) or there's none to show.
    pub(crate) fn pad_setting_shown(&self, field: &str) -> Option<i64> {
        let doc = self.doc.as_ref()?.borrow();
        let sounds = &doc.project().groups.get(self.group)?.sounds;
        let mut values = self.pad_sounds().into_iter().map(|s| sounds.get(s).and_then(|s| setting(&s.channel, field)));
        let first = values.next()??;
        values.all(|v| v == Some(first)).then_some(first)
    }

    /// Every selected sound's base key moved by `by` semitones, each kept to 0–127, as
    /// one undo step.
    fn move_base_keys(&mut self, by: i64) {
        let Some(doc) = self.doc.clone() else { return };
        let g = self.group;
        let edits: Vec<_> = {
            let d = doc.borrow();
            let Some(group) = d.project().groups.get(g) else { return };
            self.pad_sounds()
                .into_iter()
                .filter_map(|s| Some((s, group.sounds.get(s)?.channel.base_key)))
                .map(|(s, key)| (deckard_doc::Target::Sound(g, s), "base_key", mxprj::decode::Value::Int((key + by).clamp(0, 127))))
                .collect()
        };
        if edits.is_empty() {
            return;
        }
        if let Err(e) = doc.borrow_mut().set_many("Base Key", &edits) {
            self.status = format!("Base Key: {e}");
        }
    }
}
