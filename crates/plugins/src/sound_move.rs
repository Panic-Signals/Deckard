//! Loaded instances follow two sounds that trade places in their group.
use crate::{Host, Slot};

impl Host {
    /// Move loaded instances with two Sounds of group `g` without reloading their
    /// plug-ins.
    pub fn swap_sounds(&mut self, g: usize, a: usize, b: usize) {
        let remap = |group: usize, s: usize| {
            if group != g {
                s
            } else if s == a {
                b
            } else if s == b {
                a
            } else {
                s
            }
        };
        self.instances = self
            .instances
            .drain()
            .map(|(slot, instance)| {
                let slot = match slot {
                    Slot::Sound { group, sound } => Slot::Sound { group, sound: remap(group, sound) },
                    Slot::Chain { group, sound, slot } => Slot::Chain { group, sound: remap(group, sound), slot },
                    slot => slot,
                };
                (slot, instance)
            })
            .collect();
    }
}
