//! The dock's contract, with no window and no controller: one column, its 320-900 edge, the width
//! it seeds itself with, and the heights it divides between the panels stacked in it.
//!
//! What the two panels *draw* is their own painters' business and is tested there; what is under
//! test here is the arrangement the human plays — the MK3 on top, the Jam directly beneath it, both
//! in the window's right column so the body keeps its workspace.

use crate::dock;
use eframe::egui;
use egui_kittest::Harness;

/// The MK3's surface as height over width (`mk3_layout::WIDTH` x `HEIGHT`, landscape).
const MK3: f32 = 1382.0 / 1518.0;
/// The Jam's surface as height over width: the canvas it is drawn on, which is the MK3's stage —
/// so the two panels dock as one shape.
const JAM: f32 = crate::jam_layout::CANVAS_HEIGHT / crate::jam_layout::WIDTH;

/// The window the app opens with, before any controller column: 1500 x 930.
const WINDOW: egui::Vec2 = egui::Vec2 { x: 1500.0, y: 930.0 };

#[test]
fn the_column_opens_at_the_width_its_stack_draws_at_natural_size() {
    // A window the body already fills: two surfaces want 1.49 window-heights of column between them,
    // so it opens that much narrower than it is tall — both panels drawn whole.
    let both = dock::width(WINDOW, &[MK3, JAM]);
    assert!((both - WINDOW.y / (MK3 + JAM)).abs() < 1e-3, "the seed fits both surfaces' heights: {both}");
    assert!((both - 930.0 / (2.0 * MK3)).abs() < 1.0, "a 1500 x 930 window opens the column at 511: {both}");
    assert!(both < WINDOW.x * 0.45, "and the body keeps its share of the width");
    // One panel alone wants less height, so it opens wider: the column is that panel's own.
    // (A window tall enough that the body's own cap does not bind either way.)
    let tall = egui::vec2(4000.0, 1000.0);
    let mk3 = dock::width(tall, &[MK3]);
    let jam = dock::width(tall, &[JAM]);
    assert!((mk3 - tall.y / MK3).abs() < 1e-3, "the MK3 alone fills the window's height: {mk3}");
    assert!((jam - tall.y / JAM).abs() < 1e-3, "and so does the Jam alone: {jam}");
    assert!(mk3 > both && jam > both, "a stack opens narrower than either panel alone: {mk3}, {jam} vs {both}");
    // A window with height to spare: the stack's own heights would claim more than the body can
    // spare, so the cap binds and the body keeps 55% of the width.
    let wide = dock::width(egui::vec2(4000.0, 4000.0), &[MK3, JAM]);
    assert!(4000.0 / (MK3 + JAM) > wide, "the height alone would ask for more: {wide}");
    assert!((wide - 4000.0 * 0.45).abs() < 1e-3, "a window with height to spare caps the column at the body's share: {wide}");
}

#[test]
fn a_stack_that_fits_keeps_each_panel_at_its_natural_height() {
    // A window tall enough for both at full size: each panel gets exactly its own height and the
    // rest of the column letterboxes below the stack.
    let tall = egui::vec2(600.0, 2000.0);
    let shares = dock::shares(tall, &[MK3, JAM]);
    assert_eq!(shares.len(), 2, "one slot per panel, top to bottom");
    assert!((shares[0] - 600.0 * MK3).abs() < 1e-3, "the MK3 at its natural height: {}", shares[0]);
    assert!((shares[1] - 600.0 * JAM).abs() < 1e-3, "the Jam at its natural height: {}", shares[1]);
    assert!(shares.iter().sum::<f32>() < tall.y, "and the leftover is left alone");
}

#[test]
fn a_stack_too_tall_for_the_column_shrinks_both_by_one_factor() {
    // The common case: both surfaces are near-square and a right column is tall and narrow, so the
    // stack does not fit at full size. Neither panel is cropped and neither is favoured.
    let avail = egui::vec2(900.0, 700.0);
    let shares = dock::shares(avail, &[MK3, JAM]);
    let total: f32 = shares.iter().sum();
    assert!((total - avail.y).abs() < 1e-2, "the stack fills the column it cannot overflow: {total}");
    assert!((shares[0] / shares[1] - MK3 / JAM).abs() < 1e-3, "both shrink by the same factor: {shares:?}");
    assert!(shares[0] < avail.x * MK3, "the MK3 gives up height to fit: {}", shares[0]);
    assert!(shares[1] < avail.x * JAM, "and so does the Jam: {}", shares[1]);
    assert!((shares[0] - shares[1]).abs() < 1e-2, "both canvases are one shape, so the slots are equal: {shares:?}");
}

#[test]
fn the_stack_is_the_mk3_on_top_and_the_jam_beneath_it_in_one_column() {
    // The arrangement itself, in the app's own construction: one column, the MK3's slot first, the
    // Jam's immediately under it, both inside the column's width. Two side panels would put one of
    // them beside the other, which is the arrangement the human rejected.
    let mut harness = Harness::builder().with_size(egui::vec2(2000.0, 1400.0)).build_ui(|ui| {
        let inner = dock::column(600.0)
            .show(ui, |ui| {
                let column = ui.max_rect();
                let shares = dock::shares(ui.available_size(), &[MK3, JAM]);
                let mut slots: Vec<egui::Rect> = Vec::new();
                for &height in &shares {
                    // What the slot hands the panel's own `ui`: its rect and the space it is
                    // offered. The panel then scales its surface into exactly that.
                    dock::slot(ui, height, |ui| slots.push(ui.max_rect()));
                }
                (column, slots)
            })
            .inner;
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("dock_stack"), inner));
    });
    harness.run();
    let (column, slots) =
        harness.ctx.data(|d| d.get_temp::<(egui::Rect, Vec<egui::Rect>)>(egui::Id::new("dock_stack"))).expect("the column drew");
    assert_eq!(slots.len(), 2, "one slot per docked panel");
    // The MK3 first, at the column's top; the Jam under it, sharing its width.
    assert!((slots[0].top() - column.top()).abs() < 1.0, "the MK3 takes the column's top: {:?} vs {:?}", slots[0], column);
    // Flush but for the column's own item spacing: the Jam starts where the MK3 ends.
    let seam = slots[1].top() - slots[0].bottom();
    assert!((0.0..4.0).contains(&seam), "the Jam starts where the MK3 ends: {:?} vs {:?}", slots[1], slots[0]);
    assert!((slots[1].left() - slots[0].left()).abs() < 1.0, "the two are one column, not two: {:?}", slots);
    assert!((slots[1].width() - slots[0].width()).abs() < 1.0, "and the column's whole width, not half of it: {:?}", slots);
    assert!(slots[1].bottom() <= column.bottom() + 4.0, "the stack fits the column: {:?} vs {:?}", slots[1], column);
    // The column's inner width: what the panels are drawn in, less its own frame and resize handle
    // (`the_column_takes_the_width_it_is_given_and_a_drag_stays_in_its_limits` pins the numbering).
    assert!(column.width() > 280.0, "the column is a surface, not a sliver: {}", column.width());
}

/// The column's own width offering, as the painter sees it: the dock mounted the way the app mounts
/// it, at the width the app remembers.
fn offered_width(width: f32, window: egui::Vec2) -> f32 {
    let mut harness = Harness::builder().with_size(window).build_ui_state(
        move |ui, offered: &mut f32| {
            dock::column(width).show(ui, |ui| {
                *offered = ui.available_size().x;
                for &height in &dock::shares(ui.available_size(), &[MK3, JAM]) {
                    dock::slot(ui, height, |ui| {
                        ui.allocate_exact_size(egui::vec2(ui.available_width(), height), egui::Sense::hover());
                    });
                }
            });
        },
        0.0_f32,
    );
    harness.run();
    *harness.state()
}

#[test]
fn the_column_takes_the_width_it_is_given_and_a_drag_stays_in_its_limits() {
    assert_eq!((dock::MIN_WIDTH, dock::MAX_WIDTH), (320.0, 900.0), "the drag's limits are the ones the app remembers");
    // A window wide enough that the seed would ask for far more: the column still offers what it
    // was told, so a dragged width survives the next frame. The offered width is the column's
    // outer size less its own frame margins, which is why this is a band and not an equality.
    let seeded = offered_width(600.0, egui::vec2(2400.0, 1400.0));
    assert!((560.0..=600.0).contains(&seeded), "the column takes the width it was seeded with: {seeded}");
    let narrow = offered_width(dock::MIN_WIDTH, egui::vec2(2400.0, 1400.0));
    assert!(narrow < seeded, "a narrower seed draws a narrower column: {narrow} vs {seeded}");
    assert!(narrow > 300.0, "and it is still a surface to play: {narrow}");
}
