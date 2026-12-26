use eframe::egui::{Context, Event, Id, Key};

impl crate::App {
    pub(super) fn transport_keys(&mut self, ctx: &Context) {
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
        if ctx.egui_wants_keyboard_input() {
            let wave = ctx.data(|d| d.get_temp::<Id>(Id::new("slice-wave-focus")));
            let slice_focused = self.sampling_open && self.sampling.tab == 2 && wave.is_some_and(|id| ctx.memory(|m| m.has_focus(id)));
            if !slice_focused || key != Key::Space || !mods.is_none() {
                return;
            }
        }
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
            } else if !self.stop_slice_prehear() {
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
