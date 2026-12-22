//! Debug mode: the console along the bottom of the window that shows the log
//! ([`crate::debug_log`]), and Preferences ▸ Debug with the feature flags
//! ([`crate::debug_flags`]).
//!
//! Debug mode is off unless Preferences ▸ General turns it on; off, none of this shows.

use crate::App;
use crate::debug_flags::{self, Flag};
use crate::debug_log::{self, Line};
use eframe::egui::{self, Color32, FontId, RichText};
use std::sync::{Arc, Mutex};

/// The Preferences tab's number.
pub const TAB: usize = 8;

/// What the console shows, kept between frames (in the UI's memory, not the app).
#[derive(Clone, Default)]
pub struct View {
    /// Only lines with this text show.
    pub filter: String,
    /// Held still: the lines as they were when it was paused.
    pub paused: bool,
    lines: Arc<Vec<Line>>,
    /// The log's line count when `lines` was taken.
    taken_at: Option<u64>,
}

impl View {
    /// The lines to show: the log's, taken again when it has new ones (not while paused).
    fn refresh(&mut self) {
        let next = debug_log::next();
        if self.taken_at.is_none() || (!self.paused && self.taken_at != Some(next)) {
            self.lines = Arc::new(debug_log::lines());
            self.taken_at = Some(next);
        }
    }

    fn forget(&mut self) {
        self.lines = Arc::default();
        self.taken_at = None;
    }
}

/// The lines of `all` that have `filter` in them, whatever its case.
pub fn filtered<'a>(all: &'a [Line], filter: &str) -> Vec<&'a Line> {
    let want = filter.trim().to_lowercase();
    all.iter().filter(|l| want.is_empty() || l.text.to_lowercase().contains(&want)).collect()
}

/// A line as the console and a copy of it write it.
pub fn shown(line: &Line) -> String {
    format!("{:9.3}  {}", line.secs, line.text)
}

/// The colour of a line: what reads as an error or a warning stands out.
fn colour(text: &str, plain: Color32) -> Color32 {
    let t = text.to_lowercase();
    if t.contains("panic") || t.contains("error") || t.contains("failed") || t.contains("fault") {
        Color32::from_rgb(0xff, 0x80, 0x60)
    } else if t.contains("warn") {
        Color32::from_rgb(0xe8, 0xc0, 0x60)
    } else {
        plain
    }
}

/// The status line and the error last written to the log, so each is written once.
static SAID: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

/// What to add to the log for the status line and the error as they are now: each when
/// it changed and says something.
pub fn news(said: &mut (String, String), status: &str, error: Option<&str>) -> Vec<String> {
    let mut out = Vec::new();
    if said.0 != status {
        said.0 = status.to_string();
        if !status.is_empty() {
            out.push(format!("[status] {status}"));
        }
    }
    let error = error.unwrap_or_default();
    if said.1 != error {
        said.1 = error.to_string();
        if !error.is_empty() {
            out.push(format!("[error] {error}"));
        }
    }
    out
}

fn view_id() -> egui::Id {
    egui::Id::new("debug-console-view")
}

impl App {
    /// Whether the console is showing.
    pub(crate) fn debug_console_open(&self) -> bool {
        self.settings.debug_mode && self.settings.debug_console
    }

    /// View ▸ Debug Console.
    pub(crate) fn toggle_debug_console(&mut self) {
        self.settings.debug_console = !self.settings.debug_console;
        self.settings.save();
    }

    /// Start-up: take up the settings' flags, and say which are on.
    pub(crate) fn apply_debug_settings(&self) {
        debug_flags::apply(&self.settings.flags);
        debug_log::line(&format!(
            "[deckard] debug mode {}; feature flags on: {}",
            if self.settings.debug_mode { "on" } else { "off" },
            debug_flags::summary(&self.settings.flags)
        ));
    }

    /// Each frame: what the window's status line and error say goes to the log as it
    /// changes (they aren't written to stderr), and the console is drawn.
    pub(crate) fn debug_frame(&mut self, ui: &mut egui::Ui) {
        let news = news(&mut SAID.lock().unwrap_or_else(|e| e.into_inner()), &self.status, self.error.as_deref());
        for line in news {
            debug_log::line(&line);
        }
        self.debug_console_panel(ui);
    }

    /// The console, along the bottom of the window.
    pub(crate) fn debug_console_panel(&mut self, ui: &mut egui::Ui) {
        if !self.debug_console_open() {
            return;
        }
        let mut close = false;
        egui::Panel::bottom("debug-console").resizable(true).default_size(190.0).min_size(90.0).show(ui, |ui| {
            let mut view: View = ui.data(|d| d.get_temp(view_id())).unwrap_or_default();
            view.refresh();
            let lines = view.lines.clone();
            let rows = filtered(&lines, &view.filter);
            ui.horizontal(|ui| {
                ui.label(RichText::new("DEBUG CONSOLE").small().strong());
                ui.add(egui::TextEdit::singleline(&mut view.filter).hint_text("Filter").desired_width(180.0));
                if ui.selectable_label(view.paused, "Pause").on_hover_text("Hold the list still; the log goes on.").clicked() {
                    view.paused = !view.paused;
                }
                if ui.button("Clear").on_hover_text("Empty the list. The log file keeps everything.").clicked() {
                    debug_log::clear();
                    view.forget();
                }
                if ui.button("Copy").on_hover_text("Copy the lines shown.").clicked() {
                    ui.ctx().copy_text(rows.iter().map(|l| shown(l)).collect::<Vec<_>>().join("\n"));
                }
                if ui.button("Show Log File").on_hover_text("deckard.log, in DECKARD's settings folder.").clicked()
                    && let Some(path) = debug_log::path()
                    && let Err(e) = crate::browser::reveal_file(&path)
                {
                    self.status = format!("can't show {}: {e}", path.display());
                }
                ui.label(RichText::new(format!("{} of {} lines", rows.len(), lines.len())).weak().small());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = ui.button("Hide").on_hover_text("Hide the console (View ▸ Debug Console).").clicked();
                });
            });
            ui.separator();
            let font = FontId::monospace(11.0);
            let row_h = ui.fonts_mut(|f| f.row_height(&font));
            let plain = ui.visuals().text_color();
            egui::ScrollArea::both().auto_shrink([false, false]).stick_to_bottom(!view.paused).show_rows(
                ui,
                row_h,
                rows.len(),
                |ui, range| {
                    for l in &rows[range] {
                        ui.add(egui::Label::new(RichText::new(shown(l)).font(font.clone()).color(colour(&l.text, plain))).extend());
                    }
                },
            );
            ui.data_mut(|d| d.insert_temp(view_id(), view));
        });
        if close {
            self.toggle_debug_console();
        }
        // (New lines come from other threads: look again shortly.)
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }

    /// Preferences ▸ General: the switch for debug mode.
    pub(crate) fn debug_mode_preference(&mut self, ui: &mut egui::Ui) {
        ui.add_space(12.0);
        ui.separator();
        ui.checkbox(&mut self.settings.debug_mode, "Debug mode").on_hover_text(
            "Tools for finding out what DECKARD is doing: a Debug tab here, with features still in the works, and a console that shows the log (View ▸ Debug Console).",
        );
        ui.add(egui::Label::new(RichText::new("Adds a Debug tab to Preferences and a Debug Console to the View menu.").weak()).wrap());
    }

    /// Preferences ▸ Debug.
    pub(crate) fn debug_preferences(&mut self, ui: &mut egui::Ui) {
        self.debug_preferences_of(ui, debug_flags::FLAGS);
    }

    /// [`App::debug_preferences`] for these flags.
    pub(crate) fn debug_preferences_of(&mut self, ui: &mut egui::Ui, flags: &[Flag]) {
        ui.checkbox(&mut self.settings.debug_console, "Show the debug console")
            .on_hover_text("The log, along the bottom of the window. Also View ▸ Debug Console.");
        ui.horizontal(|ui| {
            if ui.button("Show Log File").clicked()
                && let Some(path) = debug_log::path()
                && let Err(e) = crate::browser::reveal_file(&path)
            {
                self.status = format!("can't show {}: {e}", path.display());
            }
            ui.add(egui::Label::new(RichText::new("deckard.log holds what the console shows, and is kept between runs.").weak()).wrap());
        });
        ui.add_space(12.0);
        ui.separator();
        ui.label(RichText::new("Features in the works").strong());
        ui.add(
            egui::Label::new(
                RichText::new("Each box turns on a feature that isn't finished, so you can try it and tell us how it goes. They can change or go away.").weak(),
            )
            .wrap(),
        );
        if flags.is_empty() {
            ui.add_space(6.0);
            ui.label(RichText::new("This build has none.").weak());
            return;
        }
        if flags.iter().any(|f| f.restart) {
            ui.add(egui::Label::new(RichText::new("Where it says so, a change takes effect the next time DECKARD starts.").weak()).wrap());
        }
        ui.add_space(6.0);
        let mut changed = false;
        for flag in flags {
            let mut on = self.settings.flags.get(flag.name).copied().unwrap_or(false);
            ui.horizontal(|ui| {
                if ui.checkbox(&mut on, flag.title).changed() {
                    self.settings.flags.insert(flag.name.to_string(), on);
                    changed = true;
                }
                if flag.restart {
                    let pending = debug_flags::restart_pending(flag) || (changed && on != debug_flags::on_at_start(flag.name));
                    let note = if pending { "restart DECKARD to apply" } else { "needs a restart" };
                    ui.label(RichText::new(note).small().color(if pending {
                        Color32::from_rgb(0xe8, 0xc0, 0x60)
                    } else {
                        ui.visuals().weak_text_color()
                    }));
                }
            });
            ui.indent(("flag-about", flag.name), |ui| {
                ui.add(egui::Label::new(RichText::new(flag.about).weak()).wrap());
            });
        }
        if changed {
            debug_flags::apply(&self.settings.flags);
            debug_log::line(&format!("[deckard] feature flags on: {}", debug_flags::summary(&self.settings.flags)));
        }
    }
}
