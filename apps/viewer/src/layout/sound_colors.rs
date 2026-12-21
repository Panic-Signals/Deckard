//! Automatic sound colours: each of a group's 16 sound positions gets one of
//! the 16 colours from the palette used by the colour-change menu.

use crate::layout::PALETTE;
use eframe::egui::Color32;

/// The palette colour for a sound's position in the group (0..15).
pub(crate) fn auto_color(sound: usize) -> Color32 {
    let [red, green, blue] = PALETTE[sound % 16];
    Color32::from_rgb(red, green, blue)
}
