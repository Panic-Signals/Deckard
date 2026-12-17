use eframe::egui::{Context, Event, Key};

impl crate::App {
    pub(super) fn transport_keys(&mut self, ctx: &Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        // A held key must not repeatedly punch in and out of a take.
        let press = ctx.input(|i| {
            i.events.iter().find_map(|event| match event {
                Event::Key { key: key @ (Key::Space | Key::Enter), pressed: true, repeat: false, modifiers, .. } => {
                    Some((*key, *modifiers))
                }
                _ => None,
            })
        });
        let Some((key, mods)) = press else { return };
        if mods.alt {
            return;
        }
        if key == Key::Space {
            if mods.shift {
                let stopped = self.playing.is_none();
                self.set_recording(stopped || !self.recording, mods.ctrl);
                // Count-in starts playback itself. Ordinary REC only arms from a stop.
                if stopped && !mods.ctrl && self.recording {
                    self.toggle_play();
                }
            } else if mods.ctrl {
                self.restart();
            } else {
                self.toggle_play();
            }
        } else if self.sampling_open
            && mods.shift_only()
            && let Some(pitch) = self.audition_key()
        {
            self.audition_toggle(pitch);
        }
    }
}
