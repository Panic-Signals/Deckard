//! The controller dock: one right column, and the on-screen panels stacked in it.
//!
//! The MK3 and the Jam are two surfaces of one controller arrangement, not two more panels beside
//! the body. The MK3 sits on top and the Jam directly beneath it, in the window's right column,
//! and the column has one edge to drag. Two side panels claiming an edge each squeezed the body
//! between them — at the widths both ask for, 320-900 apiece, the body loses its workspace — and
//! reading "the Jam docks after the MK3" as a column order put the two panels *beside* each other,
//! which is not a stack and is not what the arrangement looks like on a desk.
//!
//! Nothing here draws. The panels paint themselves ([`crate::onscreen_mk3_paint`] and
//! [`crate::onscreen_jam_paint`] read their own tables), and each already fits its surface into
//! whatever space it is offered; this module only says which column they share and how much of the
//! height each is given. Every rectangle stays in a table.

use eframe::egui;

/// The narrowest and widest the user may drag the column's edge: narrower than this a surface is a
/// legend nobody can hit, wider and the body has nothing left to work in.
pub(crate) const MIN_WIDTH: f32 = 320.0;
pub(crate) const MAX_WIDTH: f32 = 900.0;

/// The most of the window's width the column may claim before the body letterboxes beside it: a
/// narrow window keeps a workspace.
const MAX_FRACTION: f32 = 0.45;

/// The column itself: a resizable right panel with the 320-900 edge. One construction, so the app
/// and its tests pin the same call rather than copies of it.
pub(crate) fn column(width: f32) -> egui::Panel {
    egui::Panel::right("controller_dock").resizable(true).default_size(width).size_range(egui::Rangef::new(MIN_WIDTH, MAX_WIDTH))
}

/// The width to seed the column with: the one at which every panel it stacks draws at its natural
/// size, capped to [`MAX_FRACTION`] of the width on offer so the body keeps its share.
///
/// `aspects` is each stacked panel's height over its width, top to bottom. The MK3's 1518 x 1382
/// and the Jam's 1518 x 1349.5 are both close to square, so between them they want about 1.8
/// window-heights of column — which is why the column opens much narrower than the window is tall,
/// and why the seed is smaller with both panels docked than with one. Neither panel needs a width
/// of its own.
///
/// A side panel with no declared size takes egui's default (200 px), and a painter that faithfully
/// fits its surface to the space on offer would draw a 200 px surface nobody can play: the width
/// has to reach the panel, and only this function knows the stacked surfaces' aspects.
pub(crate) fn width(avail: egui::Vec2, aspects: &[f32]) -> f32 {
    let sum: f32 = aspects.iter().sum();
    (avail.y / sum.max(f32::MIN_POSITIVE)).min(avail.x * MAX_FRACTION)
}

/// The height each stacked panel is allotted, top to bottom, in a column of `avail`.
///
/// A panel's natural height is `avail.x * aspect`. When they all fit, each takes its own and the
/// leftover letterboxes below the stack. When they do not — the common case, since both surfaces
/// are near-square and a right column is tall and narrow — every panel shrinks by the same factor,
/// so neither is cropped and neither is favoured: the stack fits the window, it does not overflow
/// it.
pub(crate) fn shares(avail: egui::Vec2, aspects: &[f32]) -> Vec<f32> {
    let natural: Vec<f32> = aspects.iter().map(|aspect| avail.x * aspect).collect();
    let total: f32 = natural.iter().sum();
    if total <= avail.y {
        return natural;
    }
    let fit = avail.y / total.max(f32::MIN_POSITIVE);
    natural.into_iter().map(|height| height * fit).collect()
}

/// One panel's slot in the column: the height it was allotted, drawn from the top down.
///
/// The panels measure the space they are offered ([`crate::onscreen_mk3_paint::docked_scale`] and
/// its Jam twin), so the slot's height is what makes a panel scale — nothing here knows a surface's
/// size, and nothing here draws.
pub(crate) fn slot(ui: &mut egui::Ui, height: f32, draw: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), height), egui::Layout::top_down(egui::Align::Min), |ui| {
        // A slot holds its ground: the panel drawn in it is scaled to fit, so it usually draws less
        // than the slot is tall, and the next panel must not be pulled up into the space it left.
        ui.set_min_height(height);
        draw(ui);
    });
}
