use eframe::egui::{self, Rect, Ui};

/// Horizontal scroll offset, moved by horizontal wheel/trackpad motion.
pub(crate) fn hscroll(ui: &Ui, id: &str, region: Rect, content: f32) -> f32 {
    let id = ui.id().with(id);
    let mut off: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    if ui.rect_contains_pointer(region) {
        off -= ui.input(|i| i.smooth_scroll_delta.x);
    }
    off = off.clamp(0.0, (content - region.width()).max(0.0));
    ui.data_mut(|d| d.insert_temp(id, off));
    off
}

/// Keep a menu submenu inside the current screen without showing a scrollbar. Wheel and
/// touch scrolling remain available when the submenu has more entries than fit.
pub(crate) fn menu_scroll<R>(ui: &mut Ui, enabled: bool, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !enabled {
        return add(ui);
    }
    let max_height = (ui.ctx().content_rect().height() - 32.0).max(160.0);
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .max_height(max_height)
        .show(ui, add)
        .inner
}
