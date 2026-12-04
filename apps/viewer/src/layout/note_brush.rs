//! Draw mode's and the Erase tool's drags in the note grid, the way a step sequencer
//! brushes. In Draw, a drag from an empty step paints notes along the row it started
//! on, and a drag from a note erases the notes along that row. The Erase tool sweeps
//! away every note the pointer passes over, on any row.

use deckard_model::Note;
use eframe::egui::Pos2;

/// The points from `from` to `to`, at most two pixels apart, both ends included: a
/// quick drag skips no step between two frames.
pub(super) fn path(from: Pos2, to: Pos2) -> impl Iterator<Item = Pos2> {
    let n = ((to - from).length() / 2.0).ceil().max(1.0) as usize;
    (0..=n).map(move |k| from.lerp(to, k as f32 / n as f32))
}

/// `at` moved onto the row the drag started on (`origin`'s), when the drag is held to
/// it.
pub(super) fn on_row(at: Pos2, origin: Pos2, held: bool) -> Pos2 {
    if held { Pos2::new(at.x, origin.y) } else { at }
}

/// Paint `n`, unless a note is painted at its place already.
pub(super) fn paint(notes: &mut Vec<Note>, n: Note) {
    if !notes.iter().any(|m| m.sound == n.sound && m.pitch == n.pitch && m.position == n.position) {
        notes.push(n);
    }
}

/// Erase `n`, unless it's erased already.
pub(super) fn wipe(notes: &mut Vec<Note>, n: Note) {
    if !notes.contains(&n) {
        notes.push(n);
    }
}

/// The edit a finished wipe makes, named for how many notes it takes away.
pub(super) fn wipe_label(notes: &[Note]) -> &'static str {
    if notes.len() == 1 { "Delete Note" } else { "Delete Notes" }
}
