//! The piano roll's rows, and Fold to Scale: only the pitches of the scale shown, plus
//! any the focused sound has notes on, so no note is hidden. The switch is the app's
//! setting (`Settings::scale_fold`).

use super::*;

/// The piano roll's rows: the pitch on each, the highest at the top.
pub(crate) struct Rows(Vec<i64>);

impl Rows {
    /// Every pitch; or folded to `scale` (root, bank, scale in it), the scale's pitches
    /// and those in `used`.
    pub(crate) fn new(fold: bool, (root, bank, kind): (i64, i64, i64), used: impl IntoIterator<Item = i64>) -> Rows {
        if !fold {
            return Rows((0..128).rev().collect());
        }
        let mut shown = [false; 128];
        for p in 0..128 {
            shown[p as usize] = deckard_lua_host::api::scales::in_scale(bank, kind, root, p);
        }
        for p in used.into_iter().filter(|p| (0..128).contains(p)) {
            shown[p as usize] = true;
        }
        Rows((0..128).rev().filter(|&p| shown[p as usize]).collect())
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    /// The pitch on a row (0 the top one).
    pub(crate) fn pitch(&self, row: i64) -> Option<i64> {
        self.0.get(usize::try_from(row).ok()?).copied()
    }

    /// The row a pitch is on, if it's shown.
    pub(crate) fn row(&self, pitch: i64) -> Option<usize> {
        self.0.binary_search_by(|p| pitch.cmp(p)).ok()
    }

    /// The row of a pitch, or of the nearest shown pitch below it (to centre a view on).
    pub(crate) fn near(&self, pitch: i64) -> usize {
        self.0.partition_point(|&p| p > pitch).min(self.0.len().saturating_sub(1))
    }

    /// A pitch moved down by so many rows (up, negative), if it's shown and stays on
    /// the rows: folded, a step along the scale.
    pub(crate) fn moved(&self, pitch: i64, rows: i64) -> Option<i64> {
        self.pitch(self.row(pitch)? as i64 + rows)
    }

    /// The grabbed note's pitch when the whole selection moves together.
    pub(crate) fn selection_pitch(&self, notes: &[Note], pitch: i64, rows: i64) -> i64 {
        if notes.iter().all(|n| self.moved(n.pitch, rows).is_some()) { self.moved(pitch, rows).unwrap_or(pitch) } else { pitch }
    }

    /// Whether a row is the lowest shown of its octave: the octave's line is under it
    /// and its key is named.
    pub(crate) fn octave_base(&self, row: usize) -> bool {
        self.0.get(row + 1).is_none_or(|below| below.div_euclid(12) != self.0[row].div_euclid(12))
    }
}

/// Where the piano roll keeps the rows it shows (vertical zoom) for the focused sound:
/// folded and unfolded each have their own.
pub(crate) fn zoom_id(app: &App) -> egui::Id {
    if app.settings.scale_fold {
        egui::Id::new(("piano-fold-zoom", app.group, app.sound))
    } else {
        egui::Id::new(("piano-zoom", app.group, app.sound))
    }
}

/// The mode strip's Fold to Scale button.
pub(crate) fn button(app: &App) -> StripButton<'static> {
    (app.settings.scale_fold, "Fold to scale: show only the scale's notes, and any others the sound plays", icon)
}

/// Rows drawn together: a bracket closing on three lines.
fn icon(p: &Painter, r: Rect, c: Color32) {
    let m = r.center();
    for dy in [-4.0, 0.0, 4.0] {
        p.hline((m.x - 2.0)..=(m.x + 7.0), m.y + dy, Stroke::new(1.5, c));
    }
    for d in [-1.0, 1.0] {
        let tip = m + Vec2::new(-5.0, d * 2.0);
        p.line_segment([m + Vec2::new(-7.5, d * 6.0), tip], Stroke::new(1.5, c));
        p.line_segment([m + Vec2::new(-2.5, d * 6.0), tip], Stroke::new(1.5, c));
    }
}

impl App {
    /// Fold to Scale on or off.
    pub(crate) fn set_scale_fold(&mut self, on: bool) {
        self.settings.scale_fold = on;
        // (Tests don't write to the user's own settings.)
        if !cfg!(test) {
            self.settings.save();
        }
    }
}
