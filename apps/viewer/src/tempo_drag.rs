//! Dragging the header's BPM, as Maschine's: whole beats per minute, the hundredths
//! only with Shift.

/// The tempo after a drag has moved `dy` points more (up is more), and what's left of
/// the points for the next frame. `carry` is what the last frame left.
pub(crate) fn step(tempo: f64, carry: f64, dy: f64, fine: bool) -> (f64, f64) {
    let (points, by) = if fine { (1.0, 0.01) } else { (POINTS_A_BPM, 1.0) };
    let moved = carry + dy;
    let steps = (moved / points).trunc();
    (((tempo + steps * by) * 100.0).round() / 100.0, moved - steps * points)
}

/// How far a drag moves for one BPM.
const POINTS_A_BPM: f64 = 4.0;

/// The tempo a drag on a BPM value `resp` gives this frame, if it changes it. `moved`:
/// the points the drag went this frame, towards more.
pub(crate) fn dragged(ui: &eframe::egui::Ui, resp: &eframe::egui::Response, tempo: f64, moved: f32) -> Option<f64> {
    let id = resp.id.with("carry");
    if !resp.dragged() {
        ui.data_mut(|d| d.remove::<f64>(id));
        return None;
    }
    let fine = ui.input(|i| i.modifiers.shift);
    let carry = ui.data(|d| d.get_temp::<f64>(id)).unwrap_or(0.0);
    let (to, carry) = step(tempo, carry, moved as f64, fine);
    ui.data_mut(|d| d.insert_temp(id, carry));
    (to != tempo).then_some(to)
}
