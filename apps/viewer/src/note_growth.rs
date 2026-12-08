//! A scene pattern grows to hold new notes put past its end (drawn, pasted or stepped
//! in there): by whole bars, and only when a note really starts past it. Edits of the
//! notes already in it (nudged, moved, transposed, lengthened) never change its length:
//! only the user does.

use deckard_model::Note;

/// The length a pattern playing from `start` for `length` ticks grows to so that the new
/// notes `add` play, or `None` when every one starts within it. A note starting at or
/// past the pattern's end (`start + length`) grows it to the whole bars from `start` that
/// hold the note's start; a tail hanging over the end rings across the loop instead.
pub(crate) fn grown_length(start: i64, length: i64, add: &[Note], bar: i64) -> Option<i64> {
    let bar = bar.max(1);
    let furthest = add.iter().map(|n| n.position).max()?;
    if furthest < start.saturating_add(length) {
        return None;
    }
    let bars = furthest.saturating_sub(start).div_euclid(bar).saturating_add(1);
    Some(bars.saturating_mul(bar).max(length))
}
