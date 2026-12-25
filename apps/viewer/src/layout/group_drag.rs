//! Reorder groups from their Ideas tiles or mixer tabs.
use super::{Act, group_tab, hscroll, ink};
use eframe::egui::{self, PointerButton, Rect, Response, Stroke, Ui};

struct DraggedGroup(usize);

/// Scroll the columns under a held group at the ends of the tile strip.
pub(super) fn scroll(ui: &Ui, id: &str, columns: Rect, tiles: Rect, width: f32) -> f32 {
    let offset = hscroll(ui, id, columns, width);
    if egui::DragAndDrop::has_payload_of_type::<DraggedGroup>(ui.ctx())
        && let Some(pos) = ui.input(|i| i.pointer.hover_pos()).filter(|p| tiles.contains(*p))
    {
        let edge = 24.0;
        let speed = (pos.x - tiles.right() + edge).max(0.0) - (tiles.left() + edge - pos.x).max(0.0);
        let next = (offset + speed * 20.0 * ui.input(|i| i.stable_dt)).clamp(0.0, (width - columns.width()).max(0.0));
        if next != offset {
            ui.data_mut(|d| d.insert_temp(ui.id().with(id), next));
            ui.ctx().request_repaint();
            return next;
        }
    }
    offset
}

/// The whole tile is a drop target, including the mute/solo badge.
pub(super) fn tile(ui: &Ui, resp: &Response, g: usize, tile: Rect, tiles: Rect, acts: &mut Vec<Act>) {
    if resp.drag_started_by(PointerButton::Primary) {
        resp.dnd_set_drag_payload(DraggedGroup(g));
    }
    let Some(source) = egui::DragAndDrop::payload::<DraggedGroup>(ui.ctx()) else {
        return;
    };
    let painter = ui.painter_at(tiles);
    if source.0 == g {
        painter.rect_filled(tile, 2.0, super::black(80));
    } else if resp.contains_pointer() {
        let (edge, side) = if source.0 < g { (tile.right(), "after") } else { (tile.left(), "before") };
        painter.vline(edge, tile.y_range(), Stroke::new(3.0, ink()));
        resp.show_tooltip_text(format!("Move {} {side} {}", group_tab(source.0), group_tab(g)));
        if ui.input(|i| i.pointer.primary_released()) {
            acts.push(Act::MoveGroup(source.0, g));
        }
    }
}
