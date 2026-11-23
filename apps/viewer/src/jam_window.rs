//! The Jam's strip as its own window: a second eframe viewport, chromeless, mouse-inert,
//! always on top, drawn from the same published page `jam_strip` renders.
//!
//! Why a window and not a docked row (`docs/superpowers/specs/2026-11-21-jam-overlay-design.md`):
//! the reference's strip floats over whatever view is showing, and
//! because it is a window it needs no rule to avoid the mouse — where a docked strip had to
//! actively ignore clicks. Both properties come free here.
//!
//! What this module owns: the window's chrome (its bar: the page's name and the `n/N` counter at
//! the left, and nothing at the right — the reference has NI's mark there and this is not
//! Maschine), its geometry, and where it goes. What it must
//! not own: the page, the cursor, or the edit flag — those are the script's, published
//! through `deckard_surface::OsoPage`, and `jam_strip` draws them.
//!
//! Between frames it remembers three things, all in egui's own store: the place it asked for last
//! frame, the place it was told the window is, and the last monitor size it saw. They are not state of
//! the app's; they are what it takes to tell a window's *report* from its *echo*. egui turns any change
//! in the viewport's builder into a move command (`ViewportBuilder::patch`), so a report read naively —
//! "the window is not where I asked, save where it is" — re-requests the place it was told to be at a
//! frame ago, and the strip shivers for as long as it is open. The user's placement is the settings'.
//!
//! Lifetimes: the script owns the page's, and the window follows it exactly — no page, no
//! viewport. There is no mode, and no "shown" flag to drift from the script's own.

use crate::jam_strip::{self, Row};
use deckard_surface::OsoPage;
use eframe::egui::{self, Color32, Pos2, Rect, Vec2};

/// The window's own bar: the page's name and the counter at the left, and no mark at the right.
/// reference has no window chrome above it, and no buttons.
pub const BAR_H: f32 = 28.0;
/// How much of the window stays on screen whatever was saved: this many points of its
/// width, and (on the y axis) its bar.
const KEEP: f32 = 40.0;
/// The bar's text inset.
const PAD: f32 = 8.0;

/// Where egui keeps what this window asked for, and what it was last told: the request from the frame
/// before, the report it got then, and the last monitor size it saw.
fn asked() -> egui::Id {
    egui::Id::new("deckard-jam-strip-asked")
}
fn reported() -> egui::Id {
    egui::Id::new("deckard-jam-strip-reported")
}
fn monitor_seen() -> egui::Id {
    egui::Id::new("deckard-jam-strip-monitor")
}

/// The app's own rect last frame: the strip follows the app, and only the app.
fn app_seen() -> egui::Id {
    egui::Id::new("deckard-jam-strip-app")
}

/// The window's id: one strip. `from_hash_of`, as the splash window's.
pub fn id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("deckard-jam-strip")
}

/// The window's inner size for a strip `width` points wide: the bar, then the body's rows.
pub fn window_size(width: f32) -> Vec2 {
    Vec2::new(width, jam_strip::BODY_H + BAR_H)
}

/// Where the window goes: `saved` is an offset from the main window's top-left (so the strip
/// comes back beside the app on whatever display the app opens on), clamped so it cannot be
/// lost outside that display. With nothing saved it centres over the main window, as the
/// reference centres over its parent from live bounds.
pub fn position(saved: Option<Vec2>, main: Rect, size: Vec2, monitor: Vec2) -> Pos2 {
    let offset = match saved {
        Some(off) => Vec2::new(clamp_axis(off.x, size.x, monitor.x), clamp_axis(off.y, size.y, monitor.y)),
        None => Vec2::new((main.width() - size.x) / 2.0, (main.height() - size.y) / 2.0),
    };
    main.min + offset
}

/// One axis of the band a saved offset has to sit in: however far the strip was dragged on a
/// bigger desktop, `keep` points of it stay on this one.
fn clamp_axis(offset: f32, len: f32, monitor: f32) -> f32 {
    let keep = KEEP.min(len).min(monitor);
    offset.clamp(-(monitor - keep), monitor - keep)
}

/// Where the window ended up, as the offset from the main window's top-left: what to save.
pub fn offset_of(placed: Rect, main: Rect) -> Vec2 {
    placed.min - main.min
}

/// Open, update or close the strip's window and return the offset worth saving.
///
/// `page` is the strip to draw — `None` closes the window, which is how the strip's own
/// lifetime (the script's idle timer, its static page, a page change) reaches the window
/// without this module knowing any of those rules.
pub fn show(ctx: &egui::Context, page: Option<(&OsoPage, &[Row])>, saved: Option<Vec2>) -> Option<Vec2> {
    let Some((page, rows)) = page else { return None };
    // A strip is a bar: its width comes from the app's window, as the reference's does, not
    // from how many slots the page happens to hold.
    let (main, monitor) = ctx.input_for(egui::ViewportId::ROOT, |i| (i.viewport().outer_rect, i.viewport().monitor_size));
    // (Headless or first frame: no main window yet, so the strip has nothing to sit beside.)
    let main = main.unwrap_or(Rect::from_min_size(Pos2::ZERO, Vec2::new(1500.0, 930.0)));
    // The monitor is not reported every frame. Falling back to the main window's own size whenever it
    // is missing moves the requested place by hundreds of points and back again, and since egui turns
    // any change in the builder into a move command (`ViewportBuilder::patch`), that alone is a window
    // that shivers. The last monitor seen is the better guess, and the first one only ever costs a
    // frame at creation.
    let monitor = match monitor {
        Some(monitor) => {
            ctx.data_mut(|d| d.insert_temp(monitor_seen(), monitor));
            monitor
        }
        None => ctx.data(|d| d.get_temp::<Vec2>(monitor_seen())).unwrap_or_else(|| main.size()),
    };
    // In whole steps, so dragging the app's edge does not ask for a new window size sixty times a
    // second — every request egui issues is a resize, and a resize that lands a frame after the
    // contents were laid out is the flicker rather than the vibration.
    let width = (jam_strip::width_for(main.width()) / 4.0).round() * 4.0;
    let size = window_size(width);
    let at = position(saved, main, size, monitor);
    // The strip rides the app, so it is asked for a place when it is created and whenever the app itself
    // moved — and at no other time. Asking every frame means asking for the remembered place while the
    // user is dragging the strip away from it, and the window system obeys: the strip jumps out from
    // under the pointer, once a frame, for as long as the drag lasts.
    let reported_rect = ctx.input_for(id(), |i| i.viewport().outer_rect);
    let app_before = ctx.data(|d| d.get_temp::<Rect>(app_seen()));
    let ask = (reported_rect.is_none() || app_before != Some(main)).then_some(at);
    let mut builder = egui::ViewportBuilder::default()
        .with_title(jam_strip::title(page))
        .with_inner_size(size)
        .with_decorations(false)
        .with_resizable(false)
        // (Shown, never focused: the strip must not take the keyboard from the app.)
        .with_active(false)
        .with_taskbar(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop);
    if let Some(ask) = ask {
        builder = builder.with_position(ask);
    }
    let (name, counter) = (jam_strip::name(page), jam_strip::counter(page));
    let trace = std::env::var_os("DECKARD_JAM_TRACE").is_some();
    ctx.show_viewport_immediate(id(), builder, |ui, class| {
        if trace {
            // (A native viewport is a window of its own; `EmbeddedWindow` would mean the
            // strip is being drawn as a panel inside DECKARD, which is the thing it replaced.)
            let kind = if class == egui::ViewportClass::EmbeddedWindow { "EMBEDDED (a panel in the app)" } else { "native window" };
            eprintln!("jam strip: {kind} at {at:?} size {size:?}");
        }
        paint(ui, &name, counter.as_deref(), rows, width, true);
    });
    // What the window made of that place, and whether it is worth keeping. The report is a frame or
    // more behind our own request, so it must not be read as a move: taking the echo of what we asked
    // for as the user's placement feeds the request back into itself, and the window spends every
    // frame chasing the place it was told to be at a frame ago.
    let placed = reported_rect.map(|r| r.min);
    let asked_before = ctx.data(|d| d.get_temp::<Pos2>(asked()));
    let reported_before = ctx.data(|d| d.get_temp::<Pos2>(reported()));
    let keep = adopt(asked_before, placed, reported_before).map(|placed| offset_of(Rect::from_min_size(placed, size), main));
    ctx.data_mut(|d| {
        d.insert_temp(asked(), ask);
        d.insert_temp(app_seen(), main);
        if let Some(placed) = placed {
            d.insert_temp(reported(), placed);
        }
    });
    keep
}

/// Whether a window's own report is a placement worth keeping.
///
/// Three things have to hold, and leaving any of them out is a window that shakes:
/// - it differs from what we asked for last frame (otherwise it is our own request coming back);
/// - it is not the position it reported last frame (a window on its way somewhere reports waypoints,
///   and a waypoint is not a choice anybody made);
/// - both of those only when there is something to compare against at all (the first frames).
pub(crate) fn adopt(asked: Option<Pos2>, reported: Option<Pos2>, reported_before: Option<Pos2>) -> Option<Pos2> {
    let (Some(reported), Some(before)) = (reported, reported_before) else { return None };
    // A window still on its way reports waypoints, and a waypoint is nobody's choice.
    if (reported - before).length() >= 0.5 {
        return None;
    }
    match asked {
        // What we asked for, or the platform's rounding of it.
        Some(asked) if (reported - asked).length() <= DRAG => None,
        // Nothing was asked for (a window the window system placed on its own), or a place that is
        // not the one we asked for: the user's.
        _ => Some(reported),
    }
}

/// Where one of the panels' own windows should be asked to sit this frame, and the place worth saving.
///
/// `saved` is where the user left it, and is what the builder asks for. What the window reports is a
/// frame late and a point or so off, so it is read through [`adopt`]: an echo is not a move, and
/// feeding an echo back into the request is a window that shivers in place — egui issues one move
/// command for every frame the builder differs from the last (`ViewportBuilder::patch`).
pub(crate) fn place_window(ctx: &egui::Context, id: egui::ViewportId, saved: Option<[f32; 2]>) -> (Option<[f32; 2]>, Option<[f32; 2]>) {
    let (asked_key, reported_key) = (egui::Id::new((id, "asked")), egui::Id::new((id, "reported")));
    let reported = ctx.input_for(id, |i| i.viewport().outer_rect).map(|r| r.min);
    let asked = ctx.data(|d| d.get_temp::<Pos2>(asked_key));
    let before = ctx.data(|d| d.get_temp::<Pos2>(reported_key));
    let kept = adopt(asked, reported, before).map(|at| [at.x, at.y]);
    // A place is asked for only while the window has not reported one: that is the creation frame, the
    // one time the builder decides where the window goes. Asking again afterwards is asking for the
    // place we remembered *while the user is dragging the window away from it* — the window system
    // obeys and the window jumps out from under the pointer, once a frame.
    let ask = reported.is_none().then_some(saved).flatten();
    ctx.data_mut(|d| {
        d.insert_temp(asked_key, ask.map(|[x, y]| Pos2::new(x, y)));
        if let Some(reported) = reported {
            d.insert_temp(reported_key, reported);
        }
    });
    (ask, kept)
}

/// A panel's own window, resized by a drag in the surface's edge band.
///
/// `surface` is the picture's rect in window points and `ratio` its shape. Returns the size asked for
/// this frame, if any — the caller owns what that means (this module only knows window arithmetic).
///
/// The step is remembered for the length of the drag, so a nudge that wanders is measured from where
/// the drag began rather than accumulating rounding. The size asked for is always the panel's shape.
pub(crate) fn grip_resize(ui: &egui::Ui, surface: egui::Rect, scale: f32, ratio: f32, over_control: bool) -> Option<[f32; 2]> {
    // Keyed by viewport: both panels can hold their own window at once, and a grip drag in one must not
    // be read by the other as one of its own (egui's temp data is shared across viewports).
    let key = egui::Id::new((ui.ctx().viewport_id(), "panel window grip"));
    let pointer = ui.input(|i| i.pointer.latest_pos());
    let down = ui.input(|i| i.pointer.primary_down());
    // The patch overlaps the outermost sliver of the control beside it on the Jam, so a press that
    // lands on a control stays that control's press: the moulding is where nothing else claims.
    let inside = !over_control && pointer.is_some_and(|p| grip_patch(surface, scale).contains(p));
    if inside {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNwSe);
    }
    // The window's own size, not the picture's: a window that is somehow not the panel's shape still
    // resizes from the size it has.
    let size = ui.input(|i| i.viewport().inner_rect.map(|r| r.size())).unwrap_or(surface.size());
    let start = ui.data(|d| d.get_temp::<(egui::Pos2, [f32; 2])>(key));
    match (down, start) {
        // A press that begins in the corner is a resize, not a click on the housing.
        (true, None) if inside => {
            ui.data_mut(|d| d.insert_temp(key, (pointer.unwrap_or_default(), [size.x, size.y])));
            None
        }
        (true, Some((from, began))) => {
            let delta = pointer.unwrap_or(from) - from;
            let widest = ui.input(|i| i.viewport().monitor_size.map(|m| m.x)).unwrap_or(f32::INFINITY);
            let asked = dragged_size(began, delta, ratio, widest);
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(asked[0], asked[1])));
            ui.ctx().request_repaint();
            Some(asked)
        }
        (false, Some(_)) => {
            ui.data_mut(|d| d.remove_temp::<(egui::Pos2, [f32; 2])>(key));
            None
        }
        _ => None,
    }
}

/// The corner grip: three nested L's stepping out of the bottom-right corner.
///
/// The bottom-right only. A band all the way round works, in the sense that it does something
/// everywhere, and that is exactly the problem: the hand cannot tell which part of a moulding drags
/// the window, the corner is the only place the gesture is obvious, and a band around the edge is a
/// permanent invitation to press the outermost ring of housing instead of the control beside it.
///
/// Three ribs nested in an invisible right triangle, leg to leg, tucked into the corner — the
/// size grip a textarea carries. An L is the housing's own language — every edge in the
/// moulding is an L — so the mark belongs to the panel instead of sitting on it.
/// The size is bounded, not simply scaled: below 18 points the steps stop being legible, above 30 they
/// become furniture. And the whole glyph is held off the window's corner, because current macOS rounds
/// a window corner hard enough to eat the last dozen points — a mark drawn there is a mark nobody sees.
pub(crate) const GRIP: f32 = 15.0;
pub(crate) const GRIP_MIN: f32 = 11.0;
pub(crate) const GRIP_MAX: f32 = 20.0;
/// How far in from the surface's right edge the triangle's corner sits: five points clears the
/// window's rounded tip, which eats only the extreme two or three points, and tucks the mark
/// into the corner the way the reference sits. The button beside it ends 16.4 points from that
/// edge, but the mark lives in the moulding band below the buttons, so it never meets the button.
pub(crate) const GRIP_INSET_RIGHT: f32 = 5.0;
/// How far up from the bottom edge. The bottom moulding is the panel's widest band — 30 points of bare
/// housing across the whole width — so five points up is still deep in the band, with the triangle's
/// corner clear of the window's rounded tip.
pub(crate) const GRIP_INSET_BOTTOM: f32 = 5.0;
/// How far outside the glyph a press still counts as a grip: the corner it sits in, by hand.
pub(crate) const GRIP_MARGIN: f32 = 8.0;

/// The narrowest a panel's window may be dragged: below this the picture is a legend, not a control.
pub(crate) const MIN_WIDTH: f32 = 240.0;

/// The glyph's box: `GRIP` points across at scale 1, bounded so it stays legible on a small window and
/// stops being furniture on a large one, and held `GRIP_INSET` in from the window's rounded corner.
pub(crate) fn grip_size(scale: f32) -> f32 {
    (GRIP * scale).clamp(GRIP_MIN, GRIP_MAX)
}

/// The glyph's box: `grip_size` across, right-aligned in the bottom moulding. Purely presentational —
/// the thing a press is tested against is [`grip_patch`], which is the whole corner.
pub(crate) fn grip_glyph(surface: egui::Rect, scale: f32) -> egui::Rect {
    let size = grip_size(scale);
    egui::Rect::from_min_max(
        surface.max - egui::vec2(GRIP_INSET_RIGHT + size, GRIP_INSET_BOTTOM + size),
        surface.max - egui::vec2(GRIP_INSET_RIGHT, GRIP_INSET_BOTTOM),
    )
}

/// Where a press is a grip: the glyph, plus a margin of the corner it sits in.
pub(crate) fn grip_patch(surface: egui::Rect, scale: f32) -> egui::Rect {
    // Both places a hand aims: the mark itself, and the corner behind it. A patch covering only the
    // corner would miss a drag that starts on the mark (which sits inboard, clear of the window's
    // curve), and one covering only the mark would miss the corner everyone reaches for first.
    let size = grip_size(scale) + 2.0 * GRIP_MARGIN;
    let corner = egui::Rect::from_min_max(surface.max - egui::vec2(size, size), surface.max);
    grip_glyph(surface, scale).expand(GRIP_MARGIN).union(corner).intersect(surface)
}

/// The size a panel's window becomes after a grip drag of `delta`, at the panel's ratio.
///
/// The window manager is never asked to keep the shape — it cannot be trusted to on any platform,
/// and on Wayland a client cannot constrain its own window at all — so the app sizes its own window
/// from the drag, and only ever names sizes that *are* the panel's shape. There is nothing to snap,
/// nothing to correct and nothing to race: a gap cannot arise because an on-shape size cannot leave
/// one.
pub(crate) fn dragged_size(start: [f32; 2], delta: egui::Vec2, ratio: f32, widest: f32) -> [f32; 2] {
    if !(ratio.is_finite() && ratio > 0.0) {
        return start;
    }
    // Right and down grow, left and up shrink: the two axes agree on the sign, so a diagonal drag is
    // felt on the axis that moved most rather than cancelling itself out.
    let travel = match delta.x.abs() >= delta.y.abs() {
        true => delta.x,
        false => delta.y,
    };
    let width = (start[0] + travel).clamp(MIN_WIDTH, widest.max(MIN_WIDTH));
    [width.round(), (width / ratio).round()]
}

/// The size a panel's window opens at when it is put in a window of its own: the surface at its own
/// size, shrunk to sit comfortably on the monitor it opens on.
///
/// The Jam's 690 x 613 is a laptop's friend already; the MK3's 1518 x 1382 is taller than any laptop
/// panel, and opening at its natural size would put its bottom row off the screen. Two thirds of the
/// monitor's height and seven eighths of its width is the room a window wants, and the smaller of the
/// two binds — so the picture opens whole, on any screen, and can be dragged larger from there.
pub(crate) fn default_window_size(surface: egui::Vec2, monitor: Option<egui::Vec2>) -> [f32; 2] {
    let fit = match monitor {
        Some(monitor) if monitor.x > 0.0 && monitor.y > 0.0 => (monitor.x * 0.875 / surface.x).min(monitor.y * 0.66 / surface.y).min(1.0),
        // No monitor report yet: the surface's own size, which is what every panel opens at first.
        _ => 1.0,
    };
    // Unrounded: at natural size the window is exactly the surface, and a whole-point rounding would
    // leave a fraction of a point of bezel on two sides of every panel.
    [surface.x * fit, surface.y * fit]
}

/// Where panel geometry is logged/// Where panel geometry is logged: the panel's answer to "why did that click miss?".
///
/// A window's own numbers are not visible from inside a test — the platform decides the inner rect,
/// the passes, and when a repaint happens — so the panel writes what it saw to a file: the space it
/// was offered, the surface it drew, the scale between them, and, for every press, where the pointer
/// was and which control the transform found under it. Then a miss can be read off rather than
/// guessed at, and the picture's numbers compared with the hit test's.
///
/// Always on, because the frame that matters is the one nobody thought to instrument. It costs a few
/// lines per resize and per click.
pub(crate) fn trace_path() -> std::path::PathBuf {
    std::env::temp_dir().join("deckard-panels.log")
}

/// Log a panel's geometry, when it differs from last frame's. `offered` is the space it was given,
/// `rect` the surface it drew, `scale` the one transform both the painter and the hit test use.
pub(crate) fn trace_geometry(panel: &str, ctx: &egui::Context, offered: egui::Rect, rect: egui::Rect, scale: f32) {
    let key = egui::Id::new((panel, "traced geometry"));
    let shown = (offered, rect, scale);
    if ctx.data(|d| d.get_temp::<(egui::Rect, egui::Rect, f32)>(key)) == Some(shown) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(key, shown));
    trace_line(&format!("{panel}: offered {offered:?} drew {rect:?} scale {scale:.4} ppp {:.2}", ctx.pixels_per_point()));
}

/// Log what a press found, so a click that landed on the wrong control names both the position and
/// the control the transform chose.
pub(crate) fn trace_press(panel: &str, at: egui::Pos2, table: egui::Pos2, found: &str) {
    trace_line(&format!("{panel}: press {at:?} -> table {table:?} = {found}"));
}

fn trace_line(line: &str) {
    use std::io::Write;
    let path = trace_path();
    // A log that grows without bound is a bug of its own: keep the last few hundred lines.
    if std::fs::metadata(&path).map(|m| m.len() > 256 * 1024).unwrap_or(false) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
}

/// How far a report has to sit from the request before it counts as a drag rather than as the
/// platform's own rounding. A window system that rounds to whole pixels lands a point or so away from
/// what it was asked for; at a one-point threshold every one of those roundings was adopted, stored and
/// then *re-requested*, which walks the window a point at a time, every frame, forever.
const DRAG: f32 = 6.0;

/// The window's contents: its bar, then the published page's slots.
///
/// `draggable` is the real window's: the bar is what moves it, as a title bar does — the
/// reference's overlay is moved around the screen, and its body still belongs to the encoder
/// (no click target, no hover, nothing to hit).
pub(crate) fn paint(ui: &mut egui::Ui, name: &str, counter: Option<&str>, rows: &[Row], width: f32, draggable: bool) {
    let sense = if draggable { egui::Sense::click_and_drag() } else { egui::Sense::hover() };
    let (bar, grab) = ui.allocate_exact_size(Vec2::new(width, BAR_H), sense);
    if draggable && grab.drag_started() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
    let painter = ui.painter();
    painter.rect_filled(bar, 0.0, Color32::from_rgb(0x44, 0x44, 0x44));
    painter.hline(bar.x_range(), bar.bottom() - 0.5, egui::Stroke::new(1.0, Color32::from_rgb(0x5a, 0x5a, 0x5a)));
    let at = bar.left_center() + Vec2::new(PAD, 0.0);
    let font = egui::FontId::proportional(13.0);
    painter.text(at, egui::Align2::LEFT_CENTER, name, font.clone(), Color32::from_rgb(0xd8, 0xd8, 0xd8));
    if let Some(counter) = counter {
        // (The `n/N` counter lives in the bar, not in the strip's body, and sits just after the
        // page's name — the reference's title reads `Scale  1/2`, not a right-aligned count.)
        let name_w = painter.layout_no_wrap(name.to_owned(), font, Color32::WHITE).size().x;
        painter.text(
            at + Vec2::new(name_w + PAD + 4.0, 0.0),
            egui::Align2::LEFT_CENTER,
            counter,
            egui::FontId::proportional(12.0),
            Color32::from_gray(150),
        );
    }
    jam_strip::slots(ui, rows, width);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn main() -> Rect {
        Rect::from_min_size(Pos2::new(200.0, 100.0), Vec2::new(1200.0, 800.0))
    }

    #[test]
    fn the_window_is_the_strip_and_one_bar_taller() {
        // The width is the bar's, not a sum of cells: a page of one slot and a page of eight are
        // the same window, as the reference's Tempo and Grid pages are.
        assert_eq!(window_size(1170.0), Vec2::new(1170.0, jam_strip::BODY_H + BAR_H));
        assert_eq!(window_size(560.0).y, window_size(1170.0).y, "the height is the rows', not the width's");
        assert_eq!(jam_strip::width_for(1500.0), 1170.0, "most of the app's width");
        assert_eq!(jam_strip::width_for(600.0), 880.0, "and never narrower than eight readable columns");
    }

    #[test]
    fn nothing_saved_centres_it_over_the_main_window() {
        let size = window_size(1170.0);
        let at = position(None, main(), size, Vec2::new(1440.0, 900.0));
        assert!((at.x - (main().left() + (main().width() - size.x) / 2.0)).abs() < 0.01);
        assert!((at.y - (main().top() + (main().height() - size.y) / 2.0)).abs() < 0.01);
    }

    #[test]
    fn a_saved_offset_comes_back_with_the_app() {
        let size = window_size(1170.0);
        let saved = Some(Vec2::new(-40.0, -12.0));
        let at = position(saved, main(), size, Vec2::new(1440.0, 900.0));
        assert_eq!(at, main().min + Vec2::new(-40.0, -12.0));
    }

    #[test]
    fn an_offset_from_a_bigger_desktop_still_lands_within_a_display_of_the_app() {
        // Saved beside a 4K display's right edge, opened on a laptop. egui reports a
        // viewport's size, never a monitor's origin, so the band is measured from the app:
        // however far it was dragged, the strip stays within one display of it and `KEEP`
        // points of it are reachable.
        let size = window_size(1170.0);
        let monitor = Vec2::new(1440.0, 900.0);
        let at = position(Some(Vec2::new(3800.0, 12.0)), main(), size, monitor);
        assert!(at.x + KEEP <= main().left() + monitor.x + 0.01, "at most a display right of the app");
        assert!(at.x >= main().left() - monitor.x, "and at most a display left of it");
        // Downwards too: its bar stays within a display whatever was saved.
        let below = position(Some(Vec2::new(0.0, 2400.0)), main(), size, monitor);
        assert!(below.y + BAR_H <= main().top() + monitor.y + 0.01, "its bar stays on this display");
        assert!(below.y >= main().top() - monitor.y);
    }

    #[test]
    fn the_offset_saved_is_the_one_the_window_is_at() {
        let placed = Rect::from_min_size(main().min + Vec2::new(30.0, 44.0), Vec2::new(420.0, 74.0));
        assert_eq!(offset_of(placed, main()), Vec2::new(30.0, 44.0));
        // A window nobody moved reports the offset that was asked for: nothing to save.
        let asked = position(Some(Vec2::new(30.0, 44.0)), main(), placed.size(), Vec2::new(1440.0, 900.0));
        assert_eq!(offset_of(Rect::from_min_size(asked, placed.size()), main()), Vec2::new(30.0, 44.0));
    }
}
