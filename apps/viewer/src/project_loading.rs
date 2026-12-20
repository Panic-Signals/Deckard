//! Opening a project after startup: a small terminal in the main window that says the
//! app is loading, and how far it is.
//!
//! Without it a large project (its samples, then each of its plug-ins) loaded inside one
//! frame: nothing was drawn until it was all up, and the system showed a wait cursor
//! over a window that looked hung. So an open runs as startup does ([`crate::boot`]),
//! a step a frame with each step's line drawn before it runs, and this draws that log
//! and its bar: the splash's terminal, without its logo and links.
//!
//! Taking up a document replaces a live engine at once (so pads never play the last
//! project's sounds), and building an engine loads every plug-in and sample of the
//! project: inside the first step, the bar at nothing until all of it was up. So while
//! the open's step runs that is held back ([`stepping`]), the plug-ins load in their
//! steps, and a step after them builds the engine.

use crate::App;
use crate::boot::{Boot, Outcome, Step};
use crate::splash::{DIM, FG, RESULT_COLUMN, bar_text, clip, glow_text, log_lines, vignette};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::Duration;

thread_local! {
    /// Whether the open's step is running ([`stepping`]).
    static STEPPING: Cell<bool> = const { Cell::new(false) };
}

/// Whether a project is being opened as steps right now: the live engine is replaced by
/// a later step ([`App::engine_step`]), not as the document is taken up.
pub fn stepping() -> bool {
    STEPPING.get()
}

/// How long the terminal stays up at least: long enough to read as a screen, not a
/// flicker, when a small project is open at once.
pub const MIN_SHOWN: Duration = Duration::from_millis(400);

/// The terminal's size.
const SIZE: Vec2 = Vec2::new(620.0, 212.0);
/// The log lines it shows (the newest).
const LINES: usize = 6;
/// The bar's width in blocks.
const BAR_WIDTH: usize = 36;

/// The steps that open `path` in place of the open project, shown by [`paint`].
pub fn opening(path: PathBuf) -> Boot {
    let mut boot = Boot::new(vec![Step::Replace(path), Step::Plugins, Step::Engine, Step::Done]);
    boot.compact = true;
    boot
}

impl App {
    /// Open `path` in place of the open project, a step a frame behind the terminal.
    pub(crate) fn begin_opening(&mut self, path: PathBuf) {
        self.boot = Some(opening(path));
    }

    /// The step that opens it: as [`App::open_replacing`], its plug-ins and its engine
    /// left to the steps after it.
    pub(crate) fn replace_step(&mut self, path: &Path) -> Outcome {
        STEPPING.set(true);
        self.open_replacing(path);
        STEPPING.set(false);
        self.preload_plugins = false;
        match &self.error {
            Some(e) => Outcome::Err(e.clone()),
            None => Outcome::Text(path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())),
        }
    }

    /// The step after the plug-ins: the opened project's engine in place of the live one
    /// (what taking it up does at once when it isn't opened as steps), so the pads play
    /// its sounds. Not when it couldn't be opened: the open project is still the old one.
    pub(crate) fn engine_step(&mut self) -> Outcome {
        if self.error.is_some() {
            return Outcome::Skipped;
        }
        match (self.doc.clone(), &self.output) {
            (Some(doc), Some(Ok(out))) if out.has_engine() => self.start_idle_engine(&doc),
            _ => self.ensure_idle_engine(),
        }
        Outcome::Ok
    }
}

/// Where the terminal goes in `area`: its middle.
pub fn place(area: Rect) -> Rect {
    Rect::from_center_size(area.center(), SIZE)
}

/// The terminal in the middle of the window: the tube, a header, the log and the bar.
pub fn paint(ui: &mut egui::Ui, boot: &Boot) {
    let rect = place(ui.max_rect());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_gray(0x11));
    let tube = rect.shrink(8.0);
    vignette(&painter, tube);
    painter.rect_stroke(tube, 18.0, Stroke::new(10.0, Color32::from_gray(0x11)), egui::StrokeKind::Outside);
    painter.rect_stroke(tube.expand(9.0), 26.0, Stroke::new(1.0, Color32::from_gray(0x33)), egui::StrokeKind::Inside);
    let painter = painter.with_clip_rect(tube.shrink(2.0));

    let inner = Rect::from_min_max(tube.min + Vec2::new(30.0, 20.0), tube.max - Vec2::new(30.0, 16.0));
    let mono = FontId::monospace(12.0);
    let line_h = 16.0;

    let mut y = inner.top();
    glow_text(&painter, Pos2::new(inner.left(), y), Align2::LEFT_TOP, "DECKARD // OPENING PROJECT", &mono, DIM);
    let secs = format!("{:.1} s", boot.started.elapsed().as_secs_f32());
    glow_text(&painter, Pos2::new(inner.right(), y), Align2::RIGHT_TOP, &secs, &mono, DIM);
    y += line_h + 5.0;
    painter.hline(inner.x_range(), y.round() + 0.5, Stroke::new(1.0, DIM));
    y += 12.0;

    log_lines(&painter, inner, y, boot, LINES, RESULT_COLUMN);

    let current = boot.log.last().map_or("OPENING", |l| l.label.as_str());
    let bar = format!("{:<24}  {}", clip(current, 24), bar_text(boot.progress(), BAR_WIDTH));
    glow_text(&painter, Pos2::new(inner.left(), inner.bottom() - line_h), Align2::LEFT_TOP, &bar, &mono, FG);
}
