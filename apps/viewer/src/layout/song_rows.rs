//! The Song view's rows (docs/superpowers/specs, "Arranger tracks"): a row per Group,
//! and under an open Group a taller row per Sound. Everything that draws or hit-tests a
//! row takes its place from [`Rows`]. The Sound rows' headers and lanes, the Group's
//! disclosure triangle and a closed Group's strip of where its audio is are drawn here.

use super::*;
use deckard_engine::export::sound_is_empty;

/// A Sound's row: tall enough for a waveform to read.
pub(super) const SOUND_ROW: f32 = 40.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Row {
    Group(usize),
    /// (group, sound)
    Sound(usize, usize),
}

impl Row {
    fn height(self) -> f32 {
        match self {
            Row::Group(_) => ROW,
            Row::Sound(..) => SOUND_ROW,
        }
    }
}

/// Each row and its top, from 0 at the first Group's.
pub(super) struct Rows {
    rows: Vec<(Row, f32)>,
}

impl Rows {
    /// The rows of `p`'s Groups, with `open` Groups followed by their Sounds: each one
    /// up to the last that has something loaded (regions included).
    pub(super) fn of(p: &Project, open: &dyn Fn(usize) -> bool) -> Rows {
        let mut rows = Vec::new();
        let mut y = 0.0;
        for (g, grp) in p.groups.iter().enumerate() {
            rows.push((Row::Group(g), y));
            y += ROW;
            if open(g) {
                let listed = grp.sounds.iter().rposition(|s| !sound_is_empty(s)).map_or(0, |last| last + 1);
                for s in 0..listed {
                    rows.push((Row::Sound(g, s), y));
                    y += SOUND_ROW;
                }
            }
        }
        Rows { rows }
    }

    /// Group `g`'s top; past the last Group, the "+" row's.
    pub(super) fn group_top(&self, g: usize) -> f32 {
        self.rows.iter().find(|&&(r, _)| r == Row::Group(g)).map_or_else(|| self.end(), |&(_, y)| y)
    }

    /// Sound `s` of Group `g`'s top: `None` while its Group is closed (or it isn't listed).
    #[cfg_attr(not(test), allow(dead_code))] // for the regions on the Sound rows
    pub(super) fn sound_top(&self, g: usize, s: usize) -> Option<f32> {
        self.rows.iter().find(|&&(r, _)| r == Row::Sound(g, s)).map(|&(_, y)| y)
    }

    /// Every row, plus one `ROW` for the "+" row.
    pub(super) fn height(&self) -> f32 {
        self.end() + ROW
    }

    /// The row at `y` (from the first Group's top).
    #[cfg_attr(not(test), allow(dead_code))] // for the regions on the Sound rows
    pub(super) fn at(&self, y: f32) -> Option<Row> {
        self.rows.iter().find(|&&(r, top)| y >= top && y < top + r.height()).map(|&(r, _)| r)
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (Row, f32)> + '_ {
        self.rows.iter().copied()
    }

    /// The bottom of the last row.
    fn end(&self) -> f32 {
        self.rows.last().map_or(0.0, |&(r, y)| y + r.height())
    }
}

/// Group `g`'s disclosure triangle, between its badge and its name on header `row`
/// (pointing down when open): a click opens or closes the Group.
pub(super) fn disclosure(ui: &mut Ui, painter: &Painter, g: usize, open: bool, row: Rect, clip: Rect, acts: &mut Vec<Act>) {
    let c = Pos2::new(row.left() + 36.0, row.center().y);
    let hit = Rect::from_center_size(c, Vec2::new(10.0, row.height() - 1.0));
    note_rect(ui, &format!("group disclosure {g}"), hit);
    let resp = ui.interact(hit.intersect(clip), ui.id().with(("song-disclosure", g)), Sense::click());
    let color = white(if resp.hovered() { 245 } else { 142 });
    if open {
        let r = 3.5;
        let points = vec![Pos2::new(c.x - r, c.y - r * 0.7), Pos2::new(c.x + r, c.y - r * 0.7), Pos2::new(c.x, c.y + r)];
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    } else {
        triangle(painter, c, 3.5, color);
    }
    if resp.on_hover_text(if open { "Hide the group's sounds" } else { "Show the group's sounds" }).clicked() {
        acts.push(Act::ToggleGroupRows(g));
    }
}

/// The open Groups' Sound rows in the column (`left`, from `top`): the Sound's colour
/// and name.
pub(super) fn sound_headers(ui: &Ui, painter: &Painter, p: &Project, rows: &Rows, left: f32, top: f32, clip: Rect) {
    for (row, y) in rows.iter() {
        let Row::Sound(g, s) = row else { continue };
        let r = Rect::from_min_size(Pos2::new(left, top + y), Vec2::new(COLUMN, SOUND_ROW));
        note_rect(ui, &format!("sound row {g} {s}"), r);
        if !r.intersects(clip) {
            continue;
        }
        painter.rect_filled(r, 0.0, s05());
        painter.hline(r.x_range(), r.bottom() - 0.5, Stroke::new(1.0, black(90)));
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(r.left() + 24.0, r.top() + 4.0), Vec2::new(4.0, r.height() - 9.0)),
            0.0,
            sound_color(p, g, s),
        );
        let name = &p.groups[g].sounds[s].name;
        let name = if name.is_empty() { format!("Sound {}", s + 1) } else { name.clone() };
        label(painter, name_rect(r), 10.0, &name, 12.0, white(142));
    }
}

/// The Sound rows' lanes (across `x`, from `top`): a plain background.
pub(super) fn sound_lanes(painter: &Painter, rows: &Rows, x: egui::Rangef, top: f32) {
    for (row, y) in rows.iter() {
        if let Row::Sound(..) = row {
            let r = Rect::from_x_y_ranges(x, (top + y)..=(top + y + SOUND_ROW));
            painter.rect_filled(r, 0.0, white(4));
            painter.hline(x, r.bottom() - 0.5, Stroke::new(1.0, white(10)));
        }
    }
}

/// Along the bottom of each closed Group's lane, a 3 px strip in each Sound's colour
/// across each of its regions, so its audio is never out of sight. The strips are noted
/// per Group under `("deckard-song-strips", g)`.
pub(super) fn closed_strips(
    ui: &Ui,
    painter: &Painter,
    p: &Project,
    rows: &Rows,
    open: &dyn Fn(usize) -> bool,
    top: f32,
    x_of: &dyn Fn(f64) -> f32,
) {
    for (g, grp) in p.groups.iter().enumerate() {
        let mut strips = Vec::new();
        if !open(g) {
            let bottom = top + rows.group_top(g) + ROW;
            for (s, snd) in grp.sounds.iter().enumerate() {
                for r in &snd.regions {
                    let strip =
                        Rect::from_min_max(Pos2::new(x_of(r.position as f64), bottom - 3.0), Pos2::new(x_of(r.end(p) as f64), bottom));
                    painter.rect_filled(strip, 0.0, sound_color(p, g, s));
                    strips.push(strip);
                }
            }
        }
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("deckard-song-strips", g)), strips));
    }
}

#[cfg(test)]
#[path = "song_rows_tests.rs"]
mod tests;
