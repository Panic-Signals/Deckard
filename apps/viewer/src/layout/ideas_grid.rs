//! The grid behind the Ideas view's patterns: every place in a group's column is outlined,
//! filled or not, like a spreadsheet with a column per group. Nothing is drawn past the
//! last group.

use super::{IDEA_W, ROW, white};
use eframe::egui::{Painter, Rect, Stroke};

/// Space between the top of the cells and the first place, as `ideas_view` puts them.
const TOP: f32 = 4.0;

/// Outlines the places of the column at `column` (as high as the cells on screen), scrolled
/// down by `scroll`. `first` is the leftmost column, which draws its left edge too; the
/// others share their neighbour's.
pub(super) fn column(painter: &Painter, column: Rect, scroll: f32, first: bool) {
    let line = Stroke::new(1.0, white(16));
    let start = column.top() + TOP - scroll;
    let right = column.left() + IDEA_W;
    let across = column.left()..=right;
    let down = start.max(column.top())..=column.bottom();
    let mut row = ((column.top() - start) / ROW).ceil().max(0.0);
    while start + row * ROW <= column.bottom() {
        painter.hline(across.clone(), start + row * ROW, line);
        row += 1.0;
    }
    painter.vline(right, down.clone(), line);
    if first {
        painter.vline(column.left(), down, line);
    }
}
