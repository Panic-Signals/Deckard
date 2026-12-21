//! The script workshop (debug mode): write a controller script and see what it does at
//! once. The user's scripts on the left, an editor in the middle, and on the right the
//! MK3's two screens as the scripts draw them, with the display buttons and knobs to
//! work a page with no hardware, the script's error, and a line to ask Lua something.
//!
//! The scripts are DECKARD's own layer's ([`deckard_surface`], docs/controller-api.md):
//! saving a file loads it, as it does when edited anywhere else. Presses made here go in
//! where the on-screen MK3's do, as one more [`Mk3Sink`].

use crate::App;
use crate::mk3_sink::Mk3Sink;
use crate::script_files::{self, Script};
use deckard_mk3::Event;
use eframe::egui::{self, Color32, FontId, RichText};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The screens' size as the scripts draw them.
const SCREENS: [usize; 2] = [deckard_surface::SCREEN_WIDTH, deckard_surface::SCREEN_HEIGHT];
/// How wide the screens are shown: half size, both side by side.
const SHOWN_WIDTH: f32 = 480.0;
/// How often the screens are drawn again.
const REDRAW: Duration = Duration::from_millis(100);
/// How often the folder is read again.
const RELIST: Duration = Duration::from_secs(1);
/// The console lines kept.
const CONSOLE_KEPT: usize = 200;
/// A knob's turn for a pixel of drag (the on-screen MK3's order: 300 px to the turn).
const KNOB_PER_PIXEL: f64 = 1.0 / 300.0;

/// Presses made in the workshop, waiting for the app to take them.
#[derive(Clone, Default)]
pub struct Presses(Arc<Mutex<Vec<Event>>>);

impl Presses {
    pub fn push(&self, e: Event) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).push(e);
    }
}

impl Mk3Sink for Presses {
    fn show(&mut self, _out: &crate::Mk3Out) {}
    fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// What the workshop keeps between frames (in the UI's memory, not the app).
#[derive(Default)]
pub struct Workshop {
    /// The user's controller scripts folder, once made.
    dir: Option<PathBuf>,
    scripts: Vec<Script>,
    listed: Option<Instant>,
    /// The script in the editor, its text, and the text as last read or saved.
    open: Option<String>,
    text: String,
    saved: String,
    /// The screens as last drawn.
    pixels: Vec<[u8; 4]>,
    texture: Option<egui::TextureHandle>,
    drawn: Option<Instant>,
    presses: Presses,
    joined: bool,
    /// Buttons held down by the pointer, to let go when it lifts.
    held: Vec<&'static str>,
    shift: bool,
    console_in: String,
    console: Vec<String>,
    /// Which of [`script_files::FOLDERS`] Import brings a file into.
    import_to: usize,
}

impl Workshop {
    fn dirty(&self) -> bool {
        self.open.is_some() && self.text != self.saved
    }

    fn script(&self, rel: &str) -> Option<&Script> {
        self.scripts.iter().find(|s| s.rel == rel)
    }

    /// Read the folder again.
    fn relist(&mut self) {
        if let Some(dir) = &self.dir {
            self.scripts = script_files::list(dir);
        }
        self.listed = Some(Instant::now());
    }

    /// Put script `rel` in the editor.
    pub(crate) fn edit(&mut self, rel: &str) -> Result<(), String> {
        let dir = self.dir.clone().ok_or("no scripts folder")?;
        let enabled = self.script(rel).is_none_or(|s| s.enabled);
        let path = script_files::file(&dir, rel, enabled);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        (self.open, self.saved, self.text) = (Some(rel.to_string()), text.clone(), text);
        Ok(())
    }

    /// Write the editor's text to its file.
    pub(crate) fn save(&mut self) -> Result<(), String> {
        let (Some(dir), Some(rel)) = (self.dir.clone(), self.open.clone()) else { return Ok(()) };
        let enabled = self.script(&rel).is_none_or(|s| s.enabled);
        let path = script_files::file(&dir, &rel, enabled);
        std::fs::write(&path, &self.text).map_err(|e| format!("{}: {e}", path.display()))?;
        self.saved = self.text.clone();
        Ok(())
    }

    fn say(&mut self, line: String) {
        self.console.push(line);
        if self.console.len() > CONSOLE_KEPT {
            self.console.remove(0);
        }
    }

    /// Ask Lua `code`: the question and its answer (or Lua's complaint) go to the console.
    pub(crate) fn ask(&mut self, code: &str, answer: Result<String, String>) {
        self.say(format!("> {code}"));
        match answer {
            Ok(v) if v.is_empty() => {}
            Ok(v) => self.say(v),
            Err(e) => self.say(format!("error: {e}")),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_dir(dir: PathBuf) -> Workshop {
        let mut w = Workshop { dir: Some(dir), ..Default::default() };
        w.relist();
        w
    }

    #[cfg(test)]
    pub(crate) fn text_mut(&mut self) -> &mut String {
        &mut self.text
    }

    #[cfg(test)]
    pub(crate) fn console(&self) -> &[String] {
        &self.console
    }
}

fn state(ctx: &egui::Context) -> Arc<Mutex<Workshop>> {
    ctx.data_mut(|d| d.get_temp_mut_or_insert_with(egui::Id::new("script-workshop"), || Arc::new(Mutex::new(Workshop::default()))).clone())
}

/// The buttons the workshop can press, by what is printed on them: every MK3 button with
/// a name (the display buttons have their own row).
pub fn named_buttons() -> Vec<(&'static str, &'static str)> {
    crate::mk3_layout::controls()
        .iter()
        .filter(|c| c.kind == crate::mk3_layout::Kind::Button && !c.label.is_empty() && c.id != "BUTTON_SHIFT")
        .map(|c| (c.id, c.label))
        .collect()
}

/// The display button over screen column `n` (0..8).
pub fn screen_button(n: usize) -> &'static str {
    [
        "BUTTON_SCREEN_1",
        "BUTTON_SCREEN_2",
        "BUTTON_SCREEN_3",
        "BUTTON_SCREEN_4",
        "BUTTON_SCREEN_5",
        "BUTTON_SCREEN_6",
        "BUTTON_SCREEN_7",
        "BUTTON_SCREEN_8",
    ][n.min(7)]
}

impl App {
    /// Whether the workshop's window is showing.
    pub(crate) fn script_workshop_open(&self) -> bool {
        self.settings.debug_mode && self.settings.debug_workshop
    }

    /// View ▸ Script Workshop.
    pub(crate) fn toggle_script_workshop(&mut self) {
        self.settings.debug_workshop = !self.settings.debug_workshop;
        self.settings.save();
    }

    /// The workshop's window, when it is open.
    pub(crate) fn script_workshop_window(&mut self, ctx: &egui::Context) {
        if !self.script_workshop_open() {
            return;
        }
        let shared = state(ctx);
        let mut ws = shared.lock().unwrap_or_else(|e| e.into_inner());
        self.workshop_prepare(ctx, &mut ws);
        let mut open = true;
        let wide = crate::layout::dialog_max_width(ctx);
        let tall = crate::layout::dialog_max_height(ctx);
        egui::Window::new("Script Workshop")
            .open(&mut open)
            .resizable(true)
            .default_size([1240.0f32.min(wide), 620.0f32.min(tall)])
            .max_width(wide)
            .max_height(tall)
            .show(ctx, |ui| self.workshop_ui(ui, &mut ws));
        if !open {
            self.toggle_script_workshop();
        }
        // (The screens move without input: a page animating, a knob turned on the device.)
        ctx.request_repaint_after(REDRAW);
    }

    /// Before drawing: the folder, the presses' way in, the list and the screens.
    fn workshop_prepare(&mut self, ctx: &egui::Context, ws: &mut Workshop) {
        if ws.dir.is_none() {
            match crate::controller_folder() {
                Ok(dir) => ws.dir = Some(dir),
                Err(e) => self.status = format!("can't make the controller scripts folder: {e}"),
            }
        }
        if !ws.joined {
            self.mk3_sinks.add(ws.presses.clone());
            ws.joined = true;
        }
        if ws.listed.is_none_or(|t| t.elapsed() >= RELIST) {
            ws.relist();
        }
        if ws.drawn.is_none_or(|t| t.elapsed() >= REDRAW) {
            ws.drawn = Some(Instant::now());
            let px = self.surface.picture(&self.surface_view());
            if px.len() == SCREENS[0] * SCREENS[1] && (px != ws.pixels || ws.texture.is_none()) {
                let image = egui::ColorImage::from_rgba_unmultiplied(SCREENS, &px.concat());
                match &mut ws.texture {
                    Some(t) => t.set(image, egui::TextureOptions::LINEAR),
                    None => ws.texture = Some(ctx.load_texture("workshop-screens", image, egui::TextureOptions::LINEAR)),
                }
                ws.pixels = px;
            }
        }
    }

    fn workshop_ui(&mut self, ui: &mut egui::Ui, ws: &mut Workshop) {
        if matches!(self.controller, Some(Ok(_))) {
            ui.colored_label(
                Color32::from_rgb(0xe8, 0xc0, 0x60),
                "Maschine's own scripts are running the controller, so these aren't in use. Preferences ▸ Hardware ▸ Controller ▸ DECKARD switches to them.",
            );
        }
        let side = SHOWN_WIDTH + 16.0;
        let list = 210.0;
        let editor = (ui.available_width() - side - list - 40.0).max(260.0);
        let height = ui.available_height().max(320.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(list);
                ui.set_min_height(height);
                self.workshop_scripts(ui, ws);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(editor);
                self.workshop_editor(ui, ws, height);
            });
            ui.separator();
            ui.vertical(|ui| {
                ui.set_width(side);
                self.workshop_screens(ui, ws);
                ui.add_space(6.0);
                self.workshop_console(ui, ws);
            });
        });
    }

    /// The left column: the user's scripts, and the ways to get one.
    fn workshop_scripts(&mut self, ui: &mut egui::Ui, ws: &mut Workshop) {
        ui.label(RichText::new("YOUR SCRIPTS").small().strong());
        let Some(dir) = ws.dir.clone() else {
            ui.label(RichText::new("No scripts folder.").weak());
            return;
        };
        let mut pick = None;
        let mut switch = None;
        egui::ScrollArea::vertical().id_salt("workshop-scripts").max_height(ui.available_height() - 150.0).auto_shrink([false, true]).show(
            ui,
            |ui| {
                if ws.scripts.is_empty() {
                    ui.add(egui::Label::new(RichText::new("None yet. Start one from DECKARD's own below.").weak()).wrap());
                }
                for s in &ws.scripts {
                    ui.horizontal(|ui| {
                        let mut on = s.enabled;
                        if ui
                            .checkbox(&mut on, "")
                            .on_hover_text("Off: DECKARD's own script runs in its place. The file is kept.")
                            .changed()
                        {
                            switch = Some((s.rel.clone(), on));
                        }
                        let text = if s.enabled { RichText::new(&s.rel) } else { RichText::new(&s.rel).weak().strikethrough() };
                        if ui.selectable_label(ws.open.as_deref() == Some(s.rel.as_str()), text).clicked() {
                            pick = Some(s.rel.clone());
                        }
                    });
                }
            },
        );
        ui.separator();
        let defaults = script_files::defaults(&dir);
        ui.menu_button("New from DECKARD's…", |ui| {
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                if defaults.is_empty() {
                    ui.label(RichText::new("You have a copy of every one.").weak());
                }
                for rel in &defaults {
                    if ui.button(rel).clicked() {
                        match script_files::copy_default(&dir, rel) {
                            Ok(()) => pick = Some(rel.clone()),
                            Err(e) => self.status = format!("can't start {rel}: {e}"),
                        }
                        ws.relist();
                        ui.close();
                    }
                }
            });
        })
        .response
        .on_hover_text("Copy one of DECKARD's own scripts to your folder, to change it.");
        ui.horizontal(|ui| {
            if ui.button("Import…").on_hover_text("Bring a .lua file into the folder chosen beside.").clicked()
                && let Some(from) = rfd::FileDialog::new().add_filter("Lua script", &["lua"]).pick_file()
            {
                match script_files::import(&dir, script_files::FOLDERS[ws.import_to].0, &from) {
                    Ok(rel) => pick = Some(rel),
                    Err(e) => self.status = format!("can't import {}: {e}", from.display()),
                }
                ws.relist();
            }
            let name = |i: usize| if script_files::FOLDERS[i].0.is_empty() { "top" } else { script_files::FOLDERS[i].0 };
            crate::layout::combo("workshop-import-to").selected_text(name(ws.import_to)).width(90.0).show_ui(ui, |ui| {
                for (i, (_, what)) in script_files::FOLDERS.iter().enumerate() {
                    ui.selectable_value(&mut ws.import_to, i, name(i)).on_hover_text(*what);
                }
            });
        });
        if ui.button("Show Folder").clicked()
            && let Err(e) = crate::browser::reveal_file(&dir)
        {
            self.status = format!("can't show {}: {e}", dir.display());
        }
        if let Some((rel, on)) = switch {
            if ws.open.as_deref() == Some(rel.as_str()) && ws.dirty() {
                self.status = "Save or revert the script before switching it.".into();
            } else if let Err(e) = script_files::set_enabled(&dir, &rel, on) {
                self.status = format!("can't switch {rel}: {e}");
            } else {
                self.surface.reload();
            }
            ws.relist();
        }
        if let Some(rel) = pick {
            if ws.dirty() {
                self.status = "Save or revert the script in the editor first.".into();
            } else if let Err(e) = ws.edit(&rel) {
                self.status = e;
            } else {
                self.surface.reload();
            }
        }
    }

    /// The editor, with the script's error on its line.
    fn workshop_editor(&mut self, ui: &mut egui::Ui, ws: &mut Workshop, height: f32) {
        let Some(rel) = ws.open.clone() else {
            ui.add_space(40.0);
            ui.add(egui::Label::new(RichText::new("Pick a script on the left, or start one from DECKARD's own. Saving loads it: the screens on the right redraw from your script.").weak()).wrap());
            return;
        };
        let error = self.surface.error();
        let mut save = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new(&rel).strong());
            if ws.dirty() {
                ui.label(RichText::new("edited").small().color(Color32::from_rgb(0xe8, 0xc0, 0x60)));
            }
            save = ui
                .add_enabled(ws.dirty(), egui::Button::new("Save"))
                .on_hover_text("Save and load it (also Cmd/Ctrl+S in the editor).")
                .clicked();
            if ui.add_enabled(ws.dirty(), egui::Button::new("Revert")).on_hover_text("Back to the file as last saved.").clicked() {
                ws.text = ws.saved.clone();
            }
            if ws.script(&rel).is_some_and(|s| s.replaces) {
                ui.label(RichText::new("replaces DECKARD's").weak().small());
            }
        });
        let font = FontId::monospace(12.0);
        let plain = ui.visuals().text_color();
        let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, _wrap: f32| {
            let mut job = crate::lua_highlight::job(text.as_str(), font.clone(), plain);
            job.wrap.max_width = f32::INFINITY;
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let line = error.as_deref().zip(ws.dir.as_deref()).and_then(|(e, dir)| script_files::error_line_in(e, dir, &rel));
        let below = if error.is_some() { 64.0 } else { 8.0 };
        egui::ScrollArea::both()
            .id_salt("workshop-editor")
            .max_height((height - 36.0 - below).max(120.0))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let out = egui::TextEdit::multiline(&mut ws.text)
                    .code_editor()
                    .desired_width(f32::INFINITY)
                    .desired_rows(20)
                    .layouter(&mut layouter)
                    .show(ui);
                if let Some(line) = line.filter(|l| *l > 0) {
                    let row = ui.fonts_mut(|f| f.row_height(&font));
                    let top = out.galley_pos.y + (line - 1) as f32 * row;
                    let rect =
                        egui::Rect::from_min_size(egui::pos2(out.text_clip_rect.left(), top), egui::vec2(out.text_clip_rect.width(), row));
                    ui.painter().rect_filled(rect, 0.0, Color32::from_rgba_unmultiplied(0xff, 0x40, 0x40, 0x38));
                }
                if out.response.response.has_focus() && ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::S)) {
                    save = true;
                }
            });
        if let Some(e) = &error {
            let place = match line {
                Some(l) => format!("line {l}: "),
                None => String::new(),
            };
            ui.add(egui::Label::new(RichText::new(format!("{place}{e}")).color(Color32::from_rgb(0xff, 0x80, 0x60)).small()).wrap());
        }
        if save {
            match ws.save() {
                Ok(()) => {
                    self.surface.reload();
                    self.status = format!("saved {rel}");
                }
                Err(e) => self.status = format!("can't save {e}"),
            }
        }
    }

    /// The right column's top: the screens, and the controls around them.
    fn workshop_screens(&mut self, ui: &mut egui::Ui, ws: &mut Workshop) {
        let presses = ws.presses.clone();
        let pointer_down = ui.input(|i| i.pointer.primary_down());
        // A button is down while the pointer is: pressed here, let go wherever it lifts.
        let hold = |ui: &mut egui::Ui, ws: &mut Workshop, id: &'static str, text: &str, width: f32| {
            let held = ws.held.contains(&id);
            let r = ui.add_sized([width, 18.0], egui::Button::new(RichText::new(text).small()).selected(held));
            if r.is_pointer_button_down_on() && !held {
                ws.held.push(id);
                presses.push(Event::Button(id, true));
            }
        };
        let column = SHOWN_WIDTH / 8.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for n in 0..8 {
                hold(ui, ws, screen_button(n), &format!("{}", n + 1), column);
            }
        });
        let size = egui::vec2(SHOWN_WIDTH, SHOWN_WIDTH * SCREENS[1] as f32 / SCREENS[0] as f32);
        match &ws.texture {
            Some(t) => {
                ui.add(egui::Image::new((t.id(), size)));
            }
            None => {
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
            }
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for n in 0..8 {
                let r = ui
                    .add_sized([column, 18.0], egui::Button::new(RichText::new(format!("K{}", n + 1)).small()).sense(egui::Sense::drag()));
                let d = r.drag_delta();
                let turn = (d.x - d.y) as f64 * KNOB_PER_PIXEL;
                if turn != 0.0 {
                    presses.push(Event::Knob(n, turn));
                }
                r.on_hover_text("Drag to turn this knob.");
            }
        });
        ui.horizontal(|ui| {
            if ui.selectable_label(ws.shift, "SHIFT").on_hover_text("Hold SHIFT down.").clicked() {
                ws.shift = !ws.shift;
                presses.push(Event::Button("BUTTON_SHIFT", ws.shift));
            }
            if ui.button("Jog −").clicked() {
                presses.push(Event::Wheel(-1));
            }
            if ui.button("Jog +").clicked() {
                presses.push(Event::Wheel(1));
            }
            hold(ui, ws, "BUTTON_WHEEL", "Jog press", 64.0);
            ui.menu_button("Press…", |ui| {
                egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                    for (id, label) in named_buttons() {
                        if ui.button(label).clicked() {
                            presses.push(Event::Button(id, true));
                            presses.push(Event::Button(id, false));
                            ui.close();
                        }
                    }
                });
            })
            .response
            .on_hover_text("Press and let go of one of the MK3's buttons.");
            if ui.button("Save Picture…").on_hover_text("The two screens, as a PNG.").clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("PNG", &["png"]).set_file_name("mk3-screens.png").save_file()
            {
                let image = egui::ColorImage::from_rgba_unmultiplied(SCREENS, &ws.pixels.concat());
                self.status = match crate::save_png(&path, &image) {
                    Ok(()) => format!("saved {}", path.display()),
                    Err(e) => format!("can't save {}: {e}", path.display()),
                };
            }
        });
        if !pointer_down && !ws.held.is_empty() {
            for id in std::mem::take(&mut ws.held) {
                presses.push(Event::Button(id, false));
            }
        }
        ui.label(RichText::new(format!("page: {}", self.surface.page())).weak().small());
    }

    /// The right column's bottom: ask the running scripts something.
    fn workshop_console(&mut self, ui: &mut egui::Ui, ws: &mut Workshop) {
        ui.label(RichText::new("LUA").small().strong());
        let font = FontId::monospace(11.0);
        egui::ScrollArea::vertical().id_salt("workshop-console").max_height(120.0).auto_shrink([false, false]).stick_to_bottom(true).show(
            ui,
            |ui| {
                for l in &ws.console {
                    let colour = if l.starts_with("error:") { Color32::from_rgb(0xff, 0x80, 0x60) } else { ui.visuals().text_color() };
                    ui.add(egui::Label::new(RichText::new(l).font(font.clone()).color(colour)).wrap());
                }
            },
        );
        let r = ui.add(
            egui::TextEdit::singleline(&mut ws.console_in)
                .font(font)
                .desired_width(f32::INFINITY)
                .hint_text("deckard.state().page    (Enter runs it in the scripts)"),
        );
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !ws.console_in.trim().is_empty() {
            let code = std::mem::take(&mut ws.console_in);
            let answer = self.surface.console(code.trim());
            crate::debug_log::line(&format!("[lua] > {}", code.trim()));
            ws.ask(code.trim(), answer);
            r.request_focus();
        }
    }
}
