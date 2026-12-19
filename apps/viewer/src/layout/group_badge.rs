//! A group's ID badge (A1, B1 …), on its tile in the Ideas view and its row in the
//! group list: a click mutes or unmutes the group and a right-click solos it, as in
//! Maschine. The rest of the tile or row focuses the group.

use super::{Act, Channel, note_rect};
use deckard_doc::Target;
use eframe::egui::{Pos2, Rect, Sense, Ui, Vec2};

/// Where a group row's badge sits: its left end, after the colour strip.
pub(super) fn in_row(row: Rect) -> Rect {
    Rect::from_min_size(Pos2::new(row.left() + 4.0, row.top()), Vec2::new(28.0, row.height() - 1.0))
}

/// Where a group tile's badge sits: around its ID, centred at `id`.
pub(super) fn on_tile(id: Pos2) -> Rect {
    Rect::from_center_size(id, Vec2::new(36.0, 20.0))
}

pub(super) struct Badge {
    pub hovered: bool,
    pub clicked: bool,
}

/// The clicks on group `g`'s badge at `area` (shown inside `clip`). Call it after the
/// tile's or row's own `interact`, so the badge is on top.
pub(super) fn input(ui: &mut Ui, g: usize, area: Rect, clip: Rect, acts: &mut Vec<Act>) -> Badge {
    note_rect(ui, &format!("group badge {g}"), area);
    let resp = ui
        .interact(area.intersect(clip), ui.id().with(("group-badge", g)), Sense::click())
        .on_hover_text("Click to mute, right-click to solo");
    if resp.clicked() {
        acts.push(Act::ToggleMute(Target::Group(g)));
    } else if resp.secondary_clicked() {
        acts.push(Act::Solo(Channel::Group(g)));
    }
    Badge { hovered: resp.hovered(), clicked: resp.clicked() || resp.secondary_clicked() }
}
