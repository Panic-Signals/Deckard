//! The sync window's steps (src/plus/wizard.rs has the window and the way through it).

use super::desk::{Kind, Library, Shelf};
use super::draw::{self, Glyph, Row, ink};
use super::job::{Survey, bytes};
use super::store::{self, Store};
use super::wizard::{self, Step, how_long, ticked, wanted};
use super::{Answer, Look, Target, card, covers, find};
use eframe::egui::{
    self, Align, Color32, FontId, Layout, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};
use std::path::Path;
use std::sync::atomic::Ordering;

fn toggle<T: PartialEq + Clone>(list: &mut Vec<T>, x: &T) {
    if list.contains(x) {
        list.retain(|y| y != x);
    } else {
        list.push(x.clone());
    }
}

fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

fn named(p: &Path) -> String {
    p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

fn stem(p: &Path) -> String {
    p.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// A list's heading, with Select all and None at its right: what was clicked.
fn section(ui: &mut Ui, title: &str, says: &str, both: bool) -> Option<bool> {
    let mut all = None;
    ui.horizontal(|ui| {
        draw::heading(ui, title, 15.0);
        ui.label(RichText::new(says).size(12.5).color(ink(130)));
        if both {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if draw::small(ui, "None").clicked() {
                    all = Some(false);
                }
                if draw::small(ui, "Select all").clicked() {
                    all = Some(true);
                }
            });
        }
    });
    all
}

/// A coloured strip saying something that matters, with a button.
fn banner(ui: &mut Ui, g: Glyph, c: Color32, text: &str, button: Option<&str>) -> bool {
    let mut clicked = false;
    egui::Frame::new()
        .fill(c.gamma_multiply(0.1))
        .stroke(Stroke::new(1.0, c.gamma_multiply(0.4)))
        .corner_radius(8.0)
        .inner_margin(12.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                draw::glyph(ui.painter(), r.center(), 1.0, g, c);
                let keep = if button.is_some() { 170.0 } else { 0.0 };
                let wide = ui.available_width() - keep;
                let words = egui::WidgetText::from(text).into_galley(ui, Some(egui::TextWrapMode::Wrap), wide, egui::TextStyle::Body);
                let (at, label) = ui.allocate_exact_size(vec2(wide, words.size().y.max(24.0)), Sense::hover());
                label.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, text));
                let top = at.center().y - words.size().y / 2.0;
                ui.painter().galley(pos2(at.left(), top), words, Color32::WHITE);
                if let Some(b) = button {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| clicked = draw::small(ui, b).clicked());
                }
            });
        });
    clicked
}

fn kind_rows(ui: &mut Ui, survey: &Survey, s: &mut Store, kinds: &[(Kind, Glyph, &str)]) {
    for &(kind, glyph, says) in kinds {
        let Some(&(_, n, size)) = survey.kinds.iter().find(|k| k.0 == kind) else { continue };
        if n == 0 {
            continue;
        }
        let key = kind.key().to_string();
        let row = Row {
            on: Some(s.kinds.contains(&key)),
            glyph,
            title: kind.label(),
            notes: vec![(says.into(), ink(140))],
            value: format!("{}, {}", count(n, "file"), bytes(size)),
        };
        if row.show(ui).clicked() {
            toggle(&mut s.kinds, &key);
        }
    }
}

pub(super) fn projects(ui: &mut Ui, look: &Look, survey: &Survey, s: &mut Store) {
    let on = look.projects.iter().filter(|(p, _)| s.projects.contains(p)).count();
    if let Some(all) = section(ui, "Projects", &format!("{on} of {} selected", look.projects.len()), true) {
        s.projects = if all { look.projects.iter().map(|(p, _)| p.clone()).collect() } else { Vec::new() };
    }
    if look.projects.is_empty() {
        draw::note(ui, "No projects found in your Maschine user folders.");
    }
    for (path, at) in &look.projects {
        let title = stem(path);
        let mut notes = Vec::new();
        let (with, missing) = survey.samples.get(path).cloned().unwrap_or_default();
        if with > 0 {
            notes.push((format!("{} included", count(with, "sample")), ink(140)));
        }
        if !missing.is_empty() {
            notes.push((format!("{} not found on this computer", count(missing.len(), "sample")), draw::AMBER));
        }
        for lib in survey.needs.get(path).into_iter().flatten() {
            let title = lib.strip_suffix(" Library").unwrap_or(lib);
            if !s.libraries.contains(lib) {
                notes.push((format!("uses {title}, not selected"), draw::AMBER));
            }
        }
        if notes.is_empty() {
            notes.push(("No samples of its own".into(), ink(110)));
        }
        let row = Row { on: Some(s.projects.contains(path)), glyph: Glyph::Project, title: &title, notes, value: bytes(at.size) };
        let resp = row.show(ui);
        if resp.clicked() {
            toggle(&mut s.projects, path);
        }
        let mut tip = path.display().to_string();
        if !missing.is_empty() {
            tip += "\n\nNot found:\n";
            tip += &missing.join("\n");
        }
        resp.on_hover_text(tip);
    }
    ui.add_space(12.0);
    section(ui, "Your sounds", "from your Maschine and User Content folders", false);
    kind_rows(
        ui,
        survey,
        s,
        &[
            (Kind::Groups, Glyph::Group, "Kits you saved, with the samples they use"),
            (Kind::Sounds, Glyph::Sound, "Single sounds you saved, with the samples they use"),
            (Kind::Presets, Glyph::Preset, "Presets you saved for effects and instruments"),
            (Kind::Other, Glyph::File, "Everything else in those folders"),
        ],
    );
}

pub(super) fn samples(ui: &mut Ui, _look: &Look, survey: &Survey, s: &mut Store) {
    section(ui, "From Maschine", "in your Maschine user folders", false);
    kind_rows(
        ui,
        survey,
        s,
        &[
            (Kind::Samples, Glyph::Wave, "Samples you imported or saved"),
            (Kind::Recordings, Glyph::Mic, "What you recorded with the Sampler"),
            (Kind::Exports, Glyph::Export, "Audio you exported from your songs"),
        ],
    );
    ui.add_space(12.0);
    section(ui, "Your own folders", "anywhere on this computer; they're under USER in the Maschine+'s browser", false);
    for folder in s.sample_folders.clone() {
        let size = survey.sample_folders.iter().find(|f| f.0 == folder);
        let value = size.map_or("Looking…".into(), |(_, n, size)| format!("{}, {}", count(*n, "sample"), bytes(*size)));
        ui.horizontal(|ui| {
            let wide = ui.available_width() - 92.0;
            ui.allocate_ui(vec2(wide, draw::ROW), |ui| {
                let title = named(&folder);
                Row { on: None, glyph: Glyph::Folder, title: &title, notes: vec![(folder.display().to_string(), ink(130))], value }
                    .show(ui);
            });
            if draw::plain(ui, "Remove", true).on_hover_text("Stop sending it; nothing is deleted").clicked() {
                s.sample_folders.retain(|f| *f != folder);
            }
        });
    }
    if draw::plain(ui, "Add a folder…", true).clicked()
        && let Some(dir) = rfd::FileDialog::new().set_title("A folder of samples for the Maschine+").pick_folder()
        && !s.sample_folders.contains(&dir)
    {
        s.sample_folders.push(dir);
    }
}

pub(super) fn plugins(ui: &mut Ui, look: &Look, _survey: &Survey, s: &mut Store) {
    let on = look.plugins.iter().filter(|p| s.plugins.contains(p)).count();
    let says = if look.plugins.is_empty() { String::new() } else { format!("{on} of {} selected", look.plugins.len()) };
    if let Some(all) = section(ui, "VST3 plug-ins for Linux", &says, !look.plugins.is_empty()) {
        s.plugins = if all { look.plugins.clone() } else { Vec::new() };
    }
    if look.plugins.is_empty() {
        draw::note(
            ui,
            "None found yet. Download a plug-in's Linux version, unpack it into a folder, and choose that folder here. It shows up by itself.",
        );
    }
    for b in &look.plugins {
        let title = stem(b);
        let row = Row {
            on: Some(s.plugins.contains(b)),
            glyph: Glyph::Plug,
            title: &title,
            notes: vec![(b.display().to_string(), ink(130))],
            value: "VST3".into(),
        };
        if row.show(ui).clicked() {
            toggle(&mut s.plugins, b);
        }
    }
    ui.add_space(12.0);
    section(ui, "Where you keep them", "looked in besides your usual plug-in folders", false);
    ui.horizontal(|ui| {
        let wide = ui.available_width() - 92.0;
        ui.allocate_ui(vec2(wide, draw::ROW), |ui| {
            let (title, notes) = match &s.plugins_folder {
                Some(f) => (named(f), vec![(f.display().to_string(), ink(130))]),
                None => ("No folder chosen".into(), Vec::new()),
            };
            Row { on: None, glyph: Glyph::Folder, title: &title, notes, value: String::new() }.show(ui);
        });
        if draw::plain(ui, "Choose…", true).clicked()
            && let Some(dir) = rfd::FileDialog::new().set_title("Where you keep Linux plug-ins").pick_folder()
        {
            s.plugins_folder = Some(dir);
        }
    });
    ui.add_space(10.0);
    draw::note(ui, "VST2 plug-ins can't be played on the Maschine+ yet. Windows and Mac plug-ins never can.");
}

impl crate::App {
    /// A step that's a list of things to tick: `f` draws it, and what it changes is kept.
    pub(super) fn plus_choices(&mut self, ui: &mut Ui, f: impl FnOnce(&mut Ui, &Look, &Survey, &mut Store)) {
        let Some(look) = self.plus.look.take() else { return };
        if let Ok(survey) = &look.survey {
            let before = self.plus.store().clone();
            let mut s = before.clone();
            let id = ("plus-step", self.plus.wizard.step.label());
            ScrollArea::vertical().id_salt(id).auto_shrink(false).show(ui, |ui| {
                // (Clear of the scroll bar.)
                ui.set_max_width(ui.available_width() - 12.0);
                f(ui, &look, survey, &mut s);
            });
            let again = s.plugins_folder != before.plugins_folder || s.sample_folders != before.sample_folders;
            if s != before {
                *self.plus.store() = s;
                self.plus.save();
            }
            self.plus.look = Some(look);
            if again {
                self.plus_look();
            }
        } else {
            self.plus.look = Some(look);
        }
    }

    pub(super) fn plus_libraries(&mut self, ui: &mut Ui) {
        let mut covers = std::mem::take(&mut self.plus.wizard.covers);
        if let Some(look) = &self.plus.look {
            covers.poll(ui.ctx(), &look.libraries);
        }
        self.plus_choices(ui, |ui, look, survey, s| libraries(ui, look, survey, s, &covers));
        self.plus.wizard.covers = covers;
    }

    pub(super) fn plus_connect(&mut self, ui: &mut Ui) {
        let area = ui.available_rect_before_wrap();
        let picture = Rect::from_min_size(area.min, vec2((area.width() * 0.4).min(360.0), area.height()));
        let wide = picture.width() - 28.0;
        draw::unit(ui.painter(), Rect::from_min_size(picture.min + vec2(14.0, 8.0), vec2(wide, wide * 0.96)), 1.0);
        let list = Rect::from_min_max(pos2(picture.right() + 28.0, area.top()), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(list), |ui| {
            ScrollArea::vertical().id_salt("plus-connect").auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 12.0);
                self.plus_units(ui);
            });
        });
    }

    /// The units: found on the network, typed in, paired, and cards in card readers.
    fn plus_units(&mut self, ui: &mut Ui) {
        let mut found = self.plus.finder.as_ref().map(find::Finder::found).unwrap_or_default();
        found.extend(self.plus.typed.iter().filter(|t| !found.iter().any(|f| f.address == t.address)).cloned().collect::<Vec<_>>());
        self.plus_recognise(&found);
        let units = self.plus.store().units.clone();
        let busy = self.plus.busy();
        for f in &found {
            match units.iter().find(|u| u.address == f.address) {
                Some(u) => {
                    self.plus_target_row(ui, &f.name, &format!("On your network at {}", f.address), Target::Wifi(u.clone()));
                    self.plus_forget(ui, u);
                }
                None => {
                    if self.unit_row(ui, &f.name, &format!("On your network at {}", f.address), Some(("Pair", !busy))) {
                        let address = f.address.clone();
                        self.plus.pairing = Some((address.clone(), f.name.clone(), String::new()));
                        self.plus.ask(move || card::ask_code(&address).map_or_else(Answer::NoCode, |()| Answer::CodeShown));
                    }
                    if self.plus.pairing.is_none() {
                        draw::note(ui, "To pair, turn on FILES on the Maschine+ first: press SETTINGS, then WI-FI, then FILES.");
                    }
                }
            }
            if self.plus.pairing.as_ref().is_some_and(|p| p.0 == f.address) {
                self.plus_code(ui);
            }
        }
        // Paired before, not found now (another network, or switched off): still offered.
        for u in units.iter().filter(|u| !found.iter().any(|f| f.address == u.address)) {
            self.plus_target_row(ui, &u.name, &format!("Paired before, at {}", u.address), Target::Wifi(u.clone()));
            self.plus_forget(ui, u);
        }
        if found.is_empty() && units.is_empty() {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(draw::ACCENT));
                draw::note(ui, "Looking for a Maschine+ on your network…");
            });
        }
        for r in self.plus.readers.clone() {
            self.plus_target_row(ui, "SD card in this computer", &r.display().to_string(), Target::Reader(r.clone()));
        }
        if !self.plus.message.is_empty() {
            let looking = busy;
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if looking {
                    ui.add(egui::Spinner::new().color(draw::ACCENT));
                }
                draw::note(ui, self.plus.message.clone());
            });
        }
        self.plus_unit(ui);
        ui.add_space(10.0);
        egui::CollapsingHeader::new(RichText::new("Other ways to connect").size(13.5)).id_salt("plus-other-ways").show(ui, |ui| {
            draw::note(ui, "By address, when it isn't listed. The Maschine+ shows its address in SETTINGS, under WI-FI.");
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(&mut self.plus.address).hint_text("deckard-plus.local").desired_width(200.0);
                ui.add(edit.margin(egui::Margin::symmetric(10, 8)));
                if draw::plain(ui, "Connect", !busy && !self.plus.address.trim().is_empty()).clicked() {
                    let address = self.plus.address.trim().to_string();
                    self.plus.ask(move || match card::hello(&address, None) {
                        Ok(v) => Answer::Hello(find::Found { name: v["name"].as_str().unwrap_or("DECKARD").to_string(), address }),
                        Err(e) => Answer::Failed(format!("{address}: {e}")),
                    });
                }
            });
            ui.add_space(6.0);
            draw::note(ui, "Or put its SD card in this computer's card reader: faster for a first sync.");
            ui.horizontal(|ui| {
                if draw::plain(ui, "Look for the card", true).clicked() {
                    self.plus.readers = find::cards(&find::volumes());
                    if self.plus.readers.is_empty() {
                        self.plus.message = "No Maschine+ SD card found in this computer.".into();
                    }
                }
                if draw::plain(ui, "Pick the card myself…", true).clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_title("The Maschine+'s SD card").pick_folder()
                {
                    if !self.plus.readers.contains(&dir) {
                        self.plus.readers.push(dir.clone());
                    }
                    self.plus.target = Some(Target::Reader(dir));
                    self.plus.look = None;
                    self.plus_look();
                }
            });
        });
    }

    /// Forget it: the pairing, and the Maschine+ if it's the one connected; on the network,
    /// it's then offered to pair with again.
    fn plus_forget(&mut self, ui: &mut Ui, u: &store::Unit) {
        if !draw::link(ui, "Forget it").clicked() {
            return;
        }
        self.plus.store().units.retain(|x| x.address != u.address);
        self.plus.save();
        if self.plus.target.as_ref() == Some(&Target::Wifi(u.clone())) {
            self.plus.target = None;
            self.plus.look = None;
        }
        self.plus.message.clear();
    }

    /// The row of something that can be synced with, and the button that connects to it.
    fn plus_target_row(&mut self, ui: &mut Ui, name: &str, says: &str, t: Target) {
        let here = self.plus.target.as_ref() == Some(&t);
        let button = match (here, &self.plus.look, self.plus.busy()) {
            (true, None, true) => ("Connecting…", false),
            (true, Some(l), _) if l.survey.is_ok() => ("Connected", false),
            (_, _, busy) => (if here { "Try again" } else { "Connect" }, !busy),
        };
        if self.unit_row(ui, name, says, Some(button)) {
            self.plus.target = Some(t);
            self.plus.look = None;
            self.plus_look();
        }
    }

    /// True when its button was pressed.
    fn unit_row(&self, ui: &mut Ui, name: &str, says: &str, button: Option<(&str, bool)>) -> bool {
        let row = Row { on: None, glyph: Glyph::Unit, title: name, notes: vec![(says.into(), ink(140))], value: String::new() };
        let r = row.show(ui).rect;
        let Some((text, can)) = button else { return false };
        let at = Rect::from_min_max(pos2(r.right() - 132.0, r.top()), r.max - vec2(8.0, 0.0));
        let mut clicked = false;
        ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)), |ui| {
            if text == "Connected" {
                ui.label(RichText::new(text).size(13.0).color(draw::GREEN));
            } else {
                clicked = draw::plain(ui, text, can).clicked();
            }
        });
        clicked
    }

    /// The code the Maschine+ shows, to type in.
    fn plus_code(&mut self, ui: &mut Ui) {
        let Some((address, name, code)) = &mut self.plus.pairing else { return };
        let mut send = false;
        egui::Frame::new().fill(draw::PANEL).corner_radius(8.0).inner_margin(16.0).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            draw::note(ui, "Type the six-digit code on the Maschine+'s display. It's good for two minutes.");
            ui.horizontal(|ui| {
                let edit = egui::TextEdit::singleline(code).font(FontId::monospace(26.0)).hint_text("000000").desired_width(130.0);
                let r = ui.add(edit.margin(egui::Margin::symmetric(12, 6)));
                send = draw::primary(ui, "Pair", !code.trim().is_empty()).clicked()
                    || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            });
        });
        if send {
            let (address, name, code) = (address.clone(), name.clone(), code.trim().to_string());
            let me = sysinfo::System::host_name().unwrap_or_else(|| "Desktop".into());
            self.plus.ask(move || match card::pair(&address, &code, &me) {
                Ok(token) => Answer::Paired(store::Unit { name, address, token }),
                Err(e) => Answer::Failed(e),
            });
        }
    }

    pub(super) fn plus_review(&mut self, ui: &mut Ui) {
        let speed = self.plus_speed();
        let Some(look) = self.plus.look.take() else {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(draw::ACCENT));
                draw::note(ui, "Looking at this computer and the Maschine+…");
            });
            return;
        };
        let Ok(survey) = look.survey.clone() else {
            self.plus.look = Some(look);
            return;
        };
        let before = self.plus.store().clone();
        let mut s = before.clone();
        let (mut again, mut go_to) = (false, None);
        let area = ui.available_rect_before_wrap();
        let split = area.left() + area.width() * 0.56;
        ui.scope_builder(UiBuilder::new().max_rect(Rect::from_min_max(area.min, pos2(split - 12.0, area.bottom()))), |ui| {
            ScrollArea::vertical().id_salt("plus-review").auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(ui.available_width() - 12.0);
                for (step, glyph, title, says, value) in lines(&look, &survey, &s) {
                    let row = Row { on: None, glyph, title, notes: vec![(says, ink(140))], value };
                    let r = row.show(ui).rect;
                    let at = Rect::from_min_max(pos2(r.right() - 60.0, r.top()), r.max - vec2(16.0, 0.0));
                    ui.scope_builder(UiBuilder::new().max_rect(at).layout(Layout::right_to_left(Align::Center)), |ui| {
                        if draw::link(ui, "Change").clicked() {
                            self.plus.wizard.go = Some(step);
                        }
                    });
                }
                if draw::small(ui, "Select everything").on_hover_text("Tick every project, sample, library and plug-in").clicked() {
                    s.tick_all(&look);
                }
                let wants = wanted(&look, &survey, &s);
                if !wants.is_empty() {
                    let names: Vec<&str> = wants.iter().map(|(n, _)| n.strip_suffix(" Library").unwrap_or(n)).collect();
                    let text = format!("Your projects use {}, which isn't selected: those sounds would be silent.", names.join(", "));
                    if banner(ui, Glyph::Warn, draw::AMBER, &text, Some("Add")) {
                        s.libraries.extend(wants.into_iter().map(|w| w.0));
                    }
                }
                if !survey.coming_back.is_empty() {
                    let names: Vec<&str> =
                        survey.coming_back.iter().map(|c| c.rsplit('/').next().unwrap_or(c).trim_end_matches(".mxprj")).collect();
                    let text = format!("Coming back from the Maschine+: {}", names.join(", "));
                    banner(ui, Glyph::Back, draw::GREEN, &text, None);
                }
                if let Some(open) = &survey.open {
                    let name = open.rsplit('/').next().unwrap_or(open).trim_end_matches(".mxprj");
                    draw::note(ui, format!("\"{name}\" is open on the Maschine+: the sync won't replace it there."));
                }
            });
        });
        let right = Rect::from_min_max(pos2(split + 12.0, area.top()), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(right), |ui| {
            egui::Frame::new().fill(draw::PANEL).corner_radius(12.0).inner_margin(20.0).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("THIS SYNC COPIES").size(11.5).color(ink(130)));
                self.plus_totals(ui, speed);
                ui.add_space(10.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(RichText::new("WHERE IT GOES").size(11.5).color(ink(130)));
                go_to = self.plus_where(ui, &mut s, survey.places.stick.is_some());
                if self.plus.unit.now.is_some() && draw::link(ui, "Its settings and passwords").clicked() {
                    self.plus.wizard.go = Some(Step::Connect);
                }
                let (stick, card) = ticked(&look, &survey, &s);
                let wide = ui.available_width();
                if let Some(space) = survey.places.stick {
                    wizard::room(ui, wide, Glyph::Stick, "USB stick", space, stick);
                }
                wizard::room(ui, wide, Glyph::Card, "SD card", survey.space, card);
                let tip = "Ask the Maschine+ again what it has and how much room: after changing its SD card, say";
                again = draw::plain(ui, "Check again", !self.plus.busy()).on_hover_text(tip).clicked();
            });
        });
        self.plus.look = Some(look);
        if s != before {
            *self.plus.store() = s;
            self.plus.save();
            self.plus_check();
        }
        if let Some(t) = go_to {
            self.plus.target = Some(t);
            self.plus.look = None;
            self.plus_look();
        } else if again {
            self.plus_look();
        }
    }

    /// Where the sync goes, in one choice: for each Maschine+ paired, over Wi-Fi, its SD card
    /// or its USB stick (where new libraries, samples and plug-ins go: projects and the
    /// person's own files go to the card either way); or an SD card in this computer's card
    /// reader. `stick`: the Maschine+ connected has one. The one chosen, if it's another.
    fn plus_where(&mut self, ui: &mut Ui, s: &mut store::Store, stick: bool) -> Option<Target> {
        let busy = self.plus.busy();
        let mut to = None;
        // (Another place waits while something's asked; the card or the stick of the one here
        // only changes a setting.)
        let radio = |ui: &mut Ui, can: bool, on: bool, text: &str| ui.add_enabled(can, egui::RadioButton::new(on, text)).clicked() && !on;
        for u in s.units.clone() {
            let t = Target::Wifi(u.clone());
            let here = self.plus.target.as_ref() == Some(&t);
            draw::note(ui, format!("{}, over Wi-Fi", u.name));
            if radio(ui, here || !busy, here && !s.libraries_to_stick, "Maschine+ SD card (recommended)") {
                s.libraries_to_stick = false;
                to = Some(t.clone()).filter(|_| !here);
            }
            // (Not knowing whether another has a stick, it's offered.)
            if (stick || !here) && radio(ui, here || !busy, here && s.libraries_to_stick, "Maschine+ USB stick (erased by each new image)")
            {
                s.libraries_to_stick = true;
                to = Some(t).filter(|_| !here);
            }
            if here && stick && s.libraries_to_stick {
                draw::note(ui, "New libraries, samples and plug-ins go to the stick; projects and your own files to the SD card.");
            }
        }
        draw::note(ui, "In this computer");
        for r in self.plus.readers.clone() {
            let t = Target::Reader(r.clone());
            let here = self.plus.target.as_ref() == Some(&t);
            if radio(ui, here || !busy, here, &format!("SD card in this computer: {}", r.display())) {
                to = Some(t);
            }
        }
        // (None found yet: offered anyway, and looked for, or picked, when it's chosen.)
        if self.plus.readers.is_empty() && radio(ui, !busy, false, "SD card in this computer") {
            self.plus.readers = find::cards(&find::volumes());
            to = self.plus.readers.first().cloned().map(Target::Reader).or_else(|| pick_card().map(Target::Reader));
        }
        if !self.plus.readers.is_empty() && draw::link(ui, "Another card…").clicked() {
            to = pick_card().map(Target::Reader);
        }
        if let Some(Target::Reader(dir)) = &to
            && !self.plus.readers.contains(dir)
        {
            self.plus.readers.push(dir.clone());
        }
        to.filter(|_| !busy)
    }

    /// What a sync would copy now: worked out, or being worked out.
    fn plus_totals(&self, ui: &mut Ui, speed: u64) {
        let Some(check) = &self.plus.wizard.check else { return };
        match &check.totals {
            None => {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(22.0).color(draw::ACCENT));
                    draw::heading(ui, "Working it out…", 22.0);
                });
                let now = check.progress.now.lock().unwrap().clone();
                ui.add(egui::Label::new(RichText::new(now).size(13.0).color(ink(150))).truncate());
            }
            Some(Err(e)) => {
                ui.add(egui::Label::new(RichText::new(e).color(draw::RED)).wrap());
            }
            Some(Ok(t)) if t.refused.is_some() => {
                draw::heading(ui, "It doesn't fit", 22.0);
                let why = t.refused.as_deref().unwrap_or("");
                let why = format!("{}{}.", why[..1].to_uppercase(), &why[1..]);
                ui.add(egui::Label::new(RichText::new(why).color(draw::RED)).wrap());
            }
            Some(Ok(t)) if t.send + t.back == 0 => {
                draw::heading(ui, "Nothing new", 22.0);
                draw::note(ui, "The Maschine+ has everything you chose.");
            }
            Some(Ok(t)) => {
                draw::heading(ui, &bytes(t.bytes), 26.0);
                let back = if t.back > 0 { format!(", and {} coming back", count(t.back, "project")) } else { String::new() };
                draw::note(ui, format!("{}{back}", count(t.send, "file")));
                draw::note(ui, format!("Takes {}", how_long(t.bytes, speed)));
            }
        }
    }

    pub(super) fn plus_syncing(&mut self, ui: &mut Ui) {
        let Some(run) = self.plus.running.clone() else { return };
        let (done, total) = (run.files_done.load(Ordering::Relaxed), run.files_total.load(Ordering::Relaxed));
        let (sent, all) = (run.tally.bytes.load(Ordering::Relaxed), run.bytes_total.load(Ordering::Relaxed));
        let text = wizard::progress_text(done, total, sent, all);
        let part = wizard::part(&run);
        let area = ui.available_rect_before_wrap();
        // The pads light as it goes; while it's still comparing, they take turns.
        let lit = if text.is_some() { part } else { (ui.input(|i| i.time) * 0.35).fract() as f32 };
        let picture = Rect::from_min_size(area.min, vec2(area.width(), (area.height() - 130.0).max(60.0)));
        draw::unit(ui.painter(), picture.shrink2(vec2(0.0, 12.0)), lit);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(if text.is_some() { 200 } else { 33 }));
        let below = Rect::from_min_max(pos2(area.left(), picture.bottom()), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(below), |ui| {
            let cancelling = run.tally.cancel.load(Ordering::Relaxed);
            ui.horizontal(|ui| {
                let percent = if text.is_some() { format!("{:.0}%", (part * 100.0).floor()) } else { "Getting ready".into() };
                draw::heading(ui, if cancelling { "Stopping…" } else { &percent }, 26.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(left) = self.plus_time_left() {
                        draw::note(ui, left);
                    }
                });
            });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
            ui.painter().rect_filled(r, 6.0, ink(26));
            if part > 0.0 {
                ui.painter().rect_filled(Rect::from_min_size(r.min, vec2((r.width() * part).max(12.0), 12.0)), 6.0, draw::ACCENT);
            }
            ui.horizontal(|ui| {
                draw::note(ui, text.unwrap_or_default());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let now = run.now.lock().unwrap().clone();
                    ui.add(egui::Label::new(RichText::new(now).size(13.0).color(ink(165))).truncate());
                });
            });
        });
    }

    pub(super) fn plus_done(&mut self, ui: &mut Ui) {
        let Some(f) = self.plus.wizard.finished.clone() else { return };
        ui.vertical_centered(|ui| {
            let (g, c, title, says) = if f.cancelled {
                let says = format!("{} copied. The next sync goes on from there.", count(f.copied, "file"));
                (Glyph::Warn, draw::AMBER, "Sync stopped", says)
            } else if f.errors.is_empty() && f.copied == 0 {
                (Glyph::Check, draw::GREEN, "Everything was there already", "Nothing needed copying.".into())
            } else if f.errors.is_empty() {
                let says =
                    format!("{} copied, {}. You'll find it all in the Maschine+'s browser.", count(f.copied, "file"), bytes(f.bytes));
                (Glyph::Check, draw::GREEN, "Your Maschine+ is up to date", says)
            } else if f.copied == 0 {
                (Glyph::Warn, draw::RED, "The sync didn't work", String::new())
            } else {
                let says = format!("{} copied. Syncing again tries the rest.", count(f.copied, "file"));
                (Glyph::Warn, draw::AMBER, "Some things weren't copied", says)
            };
            if c == draw::GREEN {
                // The Maschine+ with everything lit, and the tick on its corner.
                let tall = (ui.available_height() - 110.0).clamp(80.0, 340.0);
                ui.add_space(18.0);
                let (r, _) = ui.allocate_exact_size(vec2(tall, tall), Sense::hover());
                draw::unit(ui.painter(), r, 1.0);
                ui.painter().circle_filled(r.right_bottom() - vec2(8.0, 14.0), 30.0, draw::GROUND);
                ui.painter().circle_filled(r.right_bottom() - vec2(8.0, 14.0), 25.0, c);
                draw::glyph(ui.painter(), r.right_bottom() - vec2(8.0, 14.0), 1.5, g, Color32::BLACK);
            } else {
                ui.add_space(if f.errors.is_empty() { 110.0 } else { 24.0 });
                let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                draw::disc(ui.painter(), r.center(), 44.0, g, c);
            }
            ui.add_space(14.0);
            draw::heading(ui, title, 25.0);
            draw::note(ui, says);
        });
        if !f.errors.is_empty() {
            ui.add_space(14.0);
            egui::Frame::new().fill(draw::PANEL).corner_radius(8.0).inner_margin(14.0).show(ui, |ui| {
                ScrollArea::vertical().id_salt("plus-errors").auto_shrink([false, true]).show(ui, |ui| {
                    for e in &f.errors {
                        ui.add(egui::Label::new(RichText::new(e).size(13.0).color(ink(215))).wrap());
                    }
                });
            });
        }
    }
}

/// The Review's lines: (the step that changes it, icon, name, what's chosen, how large).
fn lines(look: &Look, survey: &Survey, s: &Store) -> Vec<(Step, Glyph, &'static str, String, String)> {
    let projects = look.projects.iter().filter(|(p, _)| s.projects.contains(p)).count();
    let kinds = |of: &[Kind]| -> String {
        let of: Vec<&str> = survey
            .kinds
            .iter()
            .filter(|(k, n, _)| *n > 0 && of.contains(k) && s.kinds.iter().any(|x| x == k.key()))
            .map(|k| k.0.label())
            .collect();
        if of.is_empty() { "None".into() } else { of.join(", ") }
    };
    let there = survey.places.there();
    let libs: Vec<&Library> = look.libraries.iter().filter(|l| l.shelf != Shelf::None && s.libraries.contains(&l.name)).collect();
    let have = libs.iter().filter(|l| l.is_there(&there)).count();
    let mut lib_says = count(libs.len(), "library").replace("librarys", "libraries");
    if have > 0 {
        lib_says += &format!(", {have} of them there already");
    }
    let folders =
        if s.sample_folders.is_empty() { String::new() } else { format!(", {} of yours", count(s.sample_folders.len(), "folder")) };
    let plugins = look.plugins.iter().filter(|p| s.plugins.contains(p)).count();
    vec![
        (Step::Projects, Glyph::Project, "Projects", format!("{} of {}", projects, look.projects.len()), String::new()),
        (Step::Projects, Glyph::Group, "Sounds", kinds(&[Kind::Groups, Kind::Sounds, Kind::Presets, Kind::Other]), String::new()),
        (
            Step::Samples,
            Glyph::Wave,
            "Samples",
            format!("{}{folders}", kinds(&[Kind::Samples, Kind::Recordings, Kind::Exports])),
            String::new(),
        ),
        (Step::Libraries, Glyph::Library, "Libraries", lib_says, String::new()),
        (Step::Plugins, Glyph::Plug, "Linux plug-ins", count(plugins, "plug-in"), String::new()),
    ]
}

/// A shelf's name, and what it says of itself.
fn shelf_says(shelf: Shelf) -> (&'static str, &'static str) {
    match shelf {
        Shelf::Maschine => ("Maschine expansions", "kits, sounds and loops"),
        Shelf::Kontakt => ("Kontakt instruments", "played by the Maschine+'s Kontakt; an older or newer one may not load"),
        Shelf::Reaktor => ("Reaktor instruments", "played by the Maschine+'s Reaktor"),
        Shelf::Massive => ("Massive presets", "played by the Maschine+'s Massive"),
        Shelf::Samples => ("Loops and samples", ""),
        Shelf::None => ("", ""),
    }
}

fn libraries(ui: &mut Ui, look: &Look, survey: &Survey, s: &mut Store, covers: &covers::Covers) {
    let there = survey.places.there();
    let wants = wanted(look, survey, s);
    if !wants.is_empty() {
        let names: Vec<String> =
            wants.iter().map(|(n, size)| format!("{} ({})", n.strip_suffix(" Library").unwrap_or(n), bytes(*size))).collect();
        if banner(ui, Glyph::Project, draw::ACCENT, &format!("Your projects use {}.", names.join(", ")), Some("Select")) {
            s.libraries.extend(wants.into_iter().map(|w| w.0));
        }
        ui.add_space(6.0);
    }
    for shelf in Shelf::PLAYED {
        let libs: Vec<&Library> = look.libraries.iter().filter(|l| l.shelf == shelf).collect();
        if libs.is_empty() {
            continue;
        }
        let (title, says) = shelf_says(shelf);
        let all = ui.push_id(title, |ui| section(ui, title, says, true)).inner;
        if let Some(all) = all {
            s.libraries.retain(|n| !libs.iter().any(|l| l.name == *n));
            if all {
                s.libraries.extend(libs.iter().filter(|l| !l.built_in()).map(|l| l.name.clone()));
            }
        }
        let gap = 12.0;
        let across = ((ui.available_width() + gap) / (190.0 + gap)).floor().max(1.0) as usize;
        let width = (ui.available_width() - gap * (across - 1) as f32) / across as f32;
        for row in libs.chunks(across) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for l in row {
                    if tile(ui, width, l, s.libraries.contains(&l.name), l.is_there(&there), covers) {
                        toggle(&mut s.libraries, &l.name);
                    }
                }
            });
            ui.add_space(gap - 6.0);
        }
        ui.add_space(10.0);
    }
    let row = Row {
        on: Some(s.pictures),
        glyph: Glyph::Picture,
        title: "Pictures",
        notes: vec![("The artwork the Maschine+'s browser shows for libraries and presets".into(), ink(140))],
        value: bytes(survey.pictures),
    };
    if survey.pictures > 0 && row.show(ui).clicked() {
        s.pictures = !s.pictures;
    }
    let out: Vec<&str> = look.libraries.iter().filter(|l| l.shelf == Shelf::None).map(Library::title).collect();
    if !out.is_empty() {
        ui.add_space(6.0);
        let text = format!("Left out, as they're for plug-ins the Maschine+ can't run: {}.", out.join(", "));
        ui.add(egui::Label::new(RichText::new(text).size(12.5).color(ink(120))).wrap());
    }
}

/// A library's tile: its cover, its name, and its size. True when it was clicked.
fn tile(ui: &mut Ui, width: f32, l: &Library, on: bool, there: bool, covers: &covers::Covers) -> bool {
    let art = width * covers::SIZE[1] as f32 / covers::SIZE[0] as f32;
    let fixed = l.built_in();
    let (r, resp) = ui.allocate_exact_size(vec2(width, art + 46.0), if fixed { Sense::hover() } else { Sense::click() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, !fixed, on, l.title()));
    if !ui.is_rect_visible(r) {
        return resp.clicked();
    }
    let p = ui.painter();
    let lit = resp.hovered() && !fixed;
    p.rect_filled(r, 10.0, if lit { draw::PANEL_LIT } else { draw::PANEL });
    let cover = Rect::from_min_size(r.min, vec2(width, art));
    let top = egui::CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 };
    match covers.get(&l.name) {
        Some(t) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let tint = if on || there || lit { Color32::WHITE } else { Color32::from_gray(150) };
            p.add(egui::epaint::RectShape::new(cover, top, tint, Stroke::NONE, StrokeKind::Inside).with_texture(t.id(), uv));
        }
        None => {
            let n = l.name.bytes().fold(0usize, |a, b| a.wrapping_mul(31).wrapping_add(b.into()));
            let c = crate::layout::PALETTE[n % 16];
            p.rect_filled(cover, top, Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(0.22));
            let font = draw::bold(ui.ctx(), 14.0);
            p.text(cover.center(), egui::Align2::CENTER_CENTER, l.title().to_uppercase(), font, ink(210));
        }
    }
    if !fixed {
        draw::tick(p, cover.right_top() + vec2(-18.0, 18.0), on);
    }
    if on {
        p.rect_stroke(r, 10.0, Stroke::new(1.5, draw::ACCENT), StrokeKind::Inside);
    }
    let x = r.left() + 12.0;
    draw::cut(p, pos2(x, cover.bottom() + 15.0), l.title(), draw::bold(ui.ctx(), 13.0), ink(240), width - 24.0);
    let (says, c) = if fixed {
        ("Built into the Maschine+".into(), draw::GREEN)
    } else if there {
        (format!("On the Maschine+, {}", bytes(l.size)), draw::GREEN)
    } else {
        (bytes(l.size), ink(140))
    };
    draw::cut(p, pos2(x, cover.bottom() + 32.0), &says, FontId::proportional(12.0), c, width - 24.0);
    resp.clicked()
}

// (For the steps' tests.)
#[cfg(test)]
pub(crate) fn review_lines(look: &Look, survey: &Survey, s: &Store) -> Vec<String> {
    lines(look, survey, s).into_iter().map(|l| format!("{}: {}", l.2, l.3)).collect()
}

/// The Maschine+'s SD card in this computer, picked (a new card has no folders yet to be
/// found by).
fn pick_card() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    rfd::FileDialog::new().set_title("The Maschine+'s SD card").pick_folder()
}
