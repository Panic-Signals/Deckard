//! The mark on a muted sound's pad and a muted group's tile: a dark wash over it, and a
//! crossed-out speaker, so what's muted shows at a glance.

use super::{note_rect, white};
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke, Ui, Vec2};

/// The wash: dark enough to tell from the others, light enough to see what's under it.
const WASH: u8 = 150;

/// The mark over `r` (rounded by `corner`), its speaker in `glyph`; noted as `name` for
/// tests. It takes no clicks: what's under it still does.
pub(super) fn paint(ui: &Ui, painter: &Painter, r: Rect, corner: f32, glyph: Rect, name: &str) {
    note_rect(ui, name, r);
    painter.rect_filled(r, corner, Color32::from_black_alpha(WASH));
    speaker_off(painter, glyph, white(235));
}

/// A loudspeaker, struck through, filling `r`'s square.
fn speaker_off(p: &Painter, r: Rect, c: Color32) {
    let s = r.width().min(r.height()) / 20.0;
    let at = |x: f32, y: f32| r.center() + Vec2::new(x, y) * s;
    p.add(egui::Shape::convex_polygon(
        vec![at(-8.0, -3.0), at(-4.0, -3.0), at(1.0, -8.0), at(1.0, 8.0), at(-4.0, 3.0), at(-8.0, 3.0)],
        c,
        Stroke::NONE,
    ));
    let line = |a: Pos2, b: Pos2, w: f32, c: Color32| p.line_segment([a, b], Stroke::new(w * s, c));
    // (A dark edge under the stroke keeps it apart from the speaker it crosses.)
    line(at(-9.0, -9.0), at(9.0, 9.0), 4.5, Color32::from_black_alpha(200));
    line(at(-9.0, -9.0), at(9.0, 9.0), 2.0, c);
}
