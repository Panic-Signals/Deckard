//! The side drawer, on the MK3's panel and the Jam's: a tab at the panel's left edge that
//! pulls out a column of keys that stay held, like a mobile terminal's row of Ctrl and Alt. For a pointer that can't
//! hold one button while it presses another (a mouse, or a touchscreen macOS reads as
//! one): tap SHIFT, then ERASE, and pads erase as SHIFT + ERASE + pad. A key lets go
//! when tapped again, here or on the panel.

use eframe::egui;

/// A panel whose buttons the drawer holds: by the names its keys carry.
pub(crate) trait Held {
    /// Whether button `id` is kept held.
    fn is_held(&self, id: &str) -> bool;
    /// Keep button `id` held, or let it go.
    fn set_held(&mut self, id: &'static str, on: bool);
}

impl Held for super::Panel {
    fn is_held(&self, id: &str) -> bool {
        super::Panel::is_held(self, id)
    }
    fn set_held(&mut self, id: &'static str, on: bool) {
        super::Panel::set_held(self, id, on);
    }
}

/// The drawer's keys: every button DECKARD's MK3 layer reads as held, for a combination
/// or for the page it shows while held, with its name on the key.
pub(crate) const MK3_KEYS: [(&str, &str); 13] = [
    ("BUTTON_SHIFT", "SHIFT"),
    ("BUTTON_TRANSPORT_ERASE", "ERASE"),
    ("BUTTON_SELECT", "SELECT"),
    ("BUTTON_SOLO", "SOLO"),
    ("BUTTON_MUTE", "MUTE"),
    ("BUTTON_VARIATION", "VARIATION"),
    ("BUTTON_MACRO", "MACRO"),
    ("BUTTON_PATTERN", "PATTERN"),
    ("BUTTON_SCENE", "SCENE"),
    ("BUTTON_EVENTS", "EVENTS"),
    ("BUTTON_NOTE_REPEAT", "NOTE REPEAT"),
    ("BUTTON_FOLLOW", "FOLLOW"),
    ("BUTTON_WHEEL", "WHEEL PUSH"),
];

/// The tab's width, always shown.
const TAB: f32 = 16.0;
/// The keys' column, while the drawer is out.
const COLUMN: f32 = 84.0;
/// A key's height, at most: a short panel shrinks them all to fit.
const KEY_HEIGHT: f32 = 24.0;
const GAP: f32 = 4.0;

/// The width the drawer takes at the left of the panel's space.
pub(crate) fn width(open: bool) -> f32 {
    if open { TAB + COLUMN } else { TAB }
}

/// Draw the drawer in `area` (the left strip [`width`] wide): its tab pulls it out or
/// back, and each of `keys` (a button's name, and its name on the key) keeps its button
/// held on `panel` until tapped again.
pub(crate) fn ui(ui: &mut egui::Ui, area: egui::Rect, open: &mut bool, keys: &[(&'static str, &str)], panel: &mut impl Held) {
    ui.painter_at(area).rect_filled(area, 0.0, egui::Color32::from_gray(22));
    let tab = egui::Rect::from_min_max(egui::pos2(area.right() - TAB, area.top()), area.max);
    let held = keys.iter().filter(|(id, _)| panel.is_held(id)).count();
    let arrow = if *open { "‹" } else { "›" };
    let tip = if *open { "Hide the held keys" } else { "Held keys: SHIFT, ERASE, MUTE… without holding them" };
    let tab_text = if held > 0 && !*open {
        egui::RichText::new(arrow).strong().color(egui::Color32::from_rgb(255, 170, 60))
    } else {
        egui::RichText::new(arrow)
    };
    if ui.put(tab, egui::Button::new(tab_text).frame(false)).on_hover_text(tip).clicked() {
        *open = !*open;
    }
    if !*open {
        return;
    }
    // Every key, and "Let go" below them, fits the panel's height.
    let fit = (area.height() - 16.0) / (keys.len() + 1) as f32 - GAP;
    let h = fit.clamp(12.0, KEY_HEIGHT);
    let mut y = area.top() + 8.0;
    for &(id, name) in keys {
        let r = egui::Rect::from_min_size(egui::pos2(area.left() + 6.0, y), egui::vec2(COLUMN - 10.0, h));
        let on = panel.is_held(id);
        let text = egui::RichText::new(name).small().strong();
        let key = egui::Button::new(if on { text.color(egui::Color32::BLACK) } else { text })
            .fill(if on { egui::Color32::from_rgb(255, 170, 60) } else { egui::Color32::from_gray(48) })
            .selected(on);
        if ui.put(r, key).on_hover_text(if on { "Held: tap to let go" } else { "Tap to hold" }).clicked() {
            panel.set_held(id, !on);
        }
        y += h + GAP;
    }
    if held > 0 {
        let r = egui::Rect::from_min_size(egui::pos2(area.left() + 6.0, y), egui::vec2(COLUMN - 10.0, h));
        if ui.put(r, egui::Button::new(egui::RichText::new("Let go").small())).on_hover_text("Let go of every held key").clicked() {
            for &(id, _) in keys {
                panel.set_held(id, false);
            }
        }
    }
}
