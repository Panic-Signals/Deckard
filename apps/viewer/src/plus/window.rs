//! The Maschine+ window: the units found (and the card in a card reader), Pair, then
//! what to send with sizes, what comes back, the card's free space, and Sync.

use super::{Answer, Target, card, find, job, store};
use eframe::egui;
use std::sync::atomic::Ordering;

impl crate::App {
    pub(crate) fn plus_window(&mut self, ctx: &egui::Context) {
        if !self.plus.open {
            // (Not looking for units while it's closed.)
            self.plus.finder = None;
            return;
        }
        if self.plus.finder.is_none() {
            self.plus.finder = Some(find::Finder::start());
            self.plus.readers = find::cards(&find::volumes());
            self.plus_mirror();
        }
        self.plus_poll();
        if self.plus.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut open = true;
        egui::Window::new("Maschine+")
            .open(&mut open)
            .default_width(520.0)
            .default_height(640.0)
            .max_height(crate::layout::dialog_max_height(ctx))
            .vscroll(true)
            .show(ctx, |ui| {
                self.plus_units(ui);
                if self.plus.target.is_some() {
                    ui.separator();
                    self.plus_choices(ui);
                }
                if !self.plus.message.is_empty() {
                    ui.separator();
                    ui.label(&self.plus.message);
                }
            });
        self.plus.open &= open;
    }

    /// The units: found on the network, typed in, paired, and cards in card readers.
    fn plus_units(&mut self, ui: &mut egui::Ui) {
        let mut found = self.plus.finder.as_ref().map(find::Finder::found).unwrap_or_default();
        found.extend(self.plus.typed.iter().filter(|t| !found.iter().any(|f| f.address == t.address)).cloned().collect::<Vec<_>>());
        let units = self.plus.store().units.clone();
        let busy = self.plus.busy();
        ui.strong("On the network");
        if found.is_empty() && units.is_empty() {
            ui.label(egui::RichText::new("Looking… (the Maschine+ must be on the same network, with DECKARD running)").weak());
        }
        let mut seen = Vec::new();
        for f in &found {
            seen.push(f.address.clone());
            let paired = units.iter().find(|u| u.address == f.address).cloned();
            ui.horizontal(|ui| {
                ui.label(format!("{} ({})", f.name, f.address));
                match paired {
                    Some(u) => self.plus_use_button(ui, Target::Wifi(u)),
                    None => {
                        if ui.add_enabled(!busy, egui::Button::new("Pair…")).clicked() {
                            let address = f.address.clone();
                            self.plus.pairing = Some((address.clone(), f.name.clone(), String::new()));
                            self.plus.ask(move || card::ask_code(&address).map_or_else(Answer::Failed, |()| Answer::CodeShown));
                        }
                    }
                }
            });
        }
        // Paired before, not found now (another network, or switched off): still offered.
        for u in units.iter().filter(|u| !seen.contains(&u.address)) {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(format!("{} ({}), not found now", u.name, u.address)).weak());
                self.plus_use_button(ui, Target::Wifi(u.clone()));
                if ui.small_button("Forget").clicked() {
                    self.plus.store().units.retain(|x| x.address != u.address);
                    self.plus.save();
                }
            });
        }
        if let Some((address, name, code)) = &mut self.plus.pairing {
            let mut send = false;
            ui.horizontal(|ui| {
                ui.label(format!("The code {name} shows:"));
                let r = ui.add(egui::TextEdit::singleline(code).desired_width(80.0));
                send = ui.button("Pair").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            });
            if send {
                let (address, name, code) = (address.clone(), name.clone(), code.clone());
                let me = sysinfo::System::host_name().unwrap_or_else(|| "Desktop".into());
                self.plus.ask(move || match card::pair(&address, &code, &me) {
                    Ok(token) => Answer::Paired(store::Unit { name, address, token }),
                    Err(e) => Answer::Failed(e),
                });
            }
        }
        ui.horizontal(|ui| {
            ui.label("Address:");
            ui.add(egui::TextEdit::singleline(&mut self.plus.address).hint_text("deckard-plus.local").desired_width(160.0));
            if ui.add_enabled(!busy && !self.plus.address.trim().is_empty(), egui::Button::new("Connect")).clicked() {
                let address = self.plus.address.trim().to_string();
                self.plus.ask(move || match card::hello(&address, None) {
                    Ok(v) => Answer::Hello(find::Found { name: v["name"].as_str().unwrap_or("DECKARD").to_string(), address }),
                    Err(e) => Answer::Failed(format!("{address}: {e}")),
                });
            }
        });
        ui.add_space(4.0);
        ui.strong("SD card in a card reader");
        let readers = self.plus.readers.clone();
        for r in &readers {
            ui.horizontal(|ui| {
                ui.label(r.display().to_string());
                self.plus_use_button(ui, Target::Reader(r.clone()));
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Look again").clicked() {
                self.plus.readers = find::cards(&find::volumes());
            }
            if ui.button("Choose a volume…").clicked()
                && let Some(dir) = rfd::FileDialog::new().set_title("The Maschine+'s SD card").pick_folder()
            {
                if !self.plus.readers.contains(&dir) {
                    self.plus.readers.push(dir.clone());
                }
                self.plus.target = Some(Target::Reader(dir));
                self.plus_look();
            }
        });
    }

    fn plus_use_button(&mut self, ui: &mut egui::Ui, t: Target) {
        let current = self.plus.target.as_ref() == Some(&t);
        if ui.add_enabled(!current && self.plus.running.is_none(), egui::Button::new(if current { "In use" } else { "Use" })).clicked() {
            self.plus.target = Some(t);
            self.plus.look = None;
            self.plus_look();
        }
    }

    /// What to send, chosen, with sizes; what comes back; and Sync.
    fn plus_choices(&mut self, ui: &mut egui::Ui) {
        if let Some(p) = self.plus.running.clone() {
            let (done, total) = (p.files_done.load(Ordering::Relaxed), p.files_total.load(Ordering::Relaxed).max(1));
            let (bytes, all) = (p.tally.bytes.load(Ordering::Relaxed), p.bytes_total.load(Ordering::Relaxed).max(1));
            ui.label(p.now.lock().unwrap().clone());
            ui.add(egui::ProgressBar::new(bytes as f32 / all as f32).text(format!(
                "{done} of {total} files, {} of {}",
                job::bytes(bytes),
                job::bytes(all)
            )));
            if ui.button("Cancel").clicked() {
                p.tally.cancel.store(true, Ordering::Relaxed);
            }
            return;
        }
        let Some(look) = self.plus.look.take() else {
            ui.label(egui::RichText::new("Looking at this computer and the card…").weak());
            return;
        };
        let survey = match &look.survey {
            Ok(s) => s.clone(),
            Err(_) => {
                self.plus.look = Some(look);
                if ui.button("Try again").clicked() {
                    self.plus_look();
                }
                return;
            }
        };
        let mut s = self.plus.store().clone();
        let before = s.clone();
        let mut sync = false;
        ui.horizontal(|ui| {
            sync = ui.add_enabled(!self.plus.busy(), egui::Button::new("Sync")).clicked();
            if ui.add_enabled(!self.plus.busy(), egui::Button::new("Look again")).clicked() {
                self.plus_look();
            }
            ui.label(format!("Free on the card: {} of {}", job::bytes(survey.space.0), job::bytes(survey.space.1)));
        });
        if let Some(open) = &survey.open {
            let name = open.rsplit('/').next().unwrap_or(open);
            ui.label(egui::RichText::new(format!("Open on the Maschine+: {name} (a sync never replaces it)")).weak());
        }

        egui::CollapsingHeader::new(format!("Libraries ({})", look.libraries.len())).default_open(true).show(ui, |ui| {
            for l in &look.libraries {
                let mut on = s.libraries.contains(&l.name);
                let there = if survey.on_card.contains(&l.name) { ", on the card" } else { "" };
                if ui.checkbox(&mut on, format!("{} ({}{there})", l.name, job::bytes(l.size))).changed() {
                    toggle(&mut s.libraries, &l.name, on);
                }
            }
        });
        ui.checkbox(&mut s.user_content, format!("My Maschine content: sounds, groups, samples ({})", job::bytes(survey.user_size)));
        egui::CollapsingHeader::new(format!("Projects ({})", look.projects.len())).default_open(true).show(ui, |ui| {
            for (path, at) in &look.projects {
                ui.horizontal(|ui| {
                    let mut on = s.projects.contains(path);
                    let name = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    if ui.checkbox(&mut on, format!("{name} ({})", job::bytes(at.size))).on_hover_text(path.display().to_string()).changed()
                    {
                        toggle(&mut s.projects, path, on);
                    }
                    // A library it uses that's neither on the card nor chosen.
                    let missing: Vec<&String> = survey.needs.get(path).into_iter().flatten().filter(|l| !s.libraries.contains(l)).collect();
                    for lib in missing {
                        let size = look.libraries.iter().find(|l2| &l2.name == lib).map_or(0, |l2| l2.size);
                        ui.label(
                            egui::RichText::new(format!("uses {lib} ({}), not chosen", job::bytes(size))).color(ui.visuals().warn_fg_color),
                        );
                        if ui.small_button("ADD").clicked() {
                            toggle(&mut s.libraries, lib, true);
                        }
                    }
                });
            }
        });
        egui::CollapsingHeader::new(format!("Linux plug-ins ({})", look.plugins.len())).default_open(true).show(ui, |ui| {
            for b in &look.plugins {
                let mut on = s.plugins.contains(b);
                let name = b.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                if ui.checkbox(&mut on, name).on_hover_text(b.display().to_string()).changed() {
                    toggle(&mut s.plugins, b, on);
                }
            }
            ui.horizontal(|ui| {
                let folder = s.plugins_folder.as_ref().map_or("none".to_string(), |p| p.display().to_string());
                ui.label(format!("Linux plug-ins folder: {folder}"));
                if ui.small_button("Choose…").clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_title("Where you keep Linux plug-ins").pick_folder()
                {
                    s.plugins_folder = Some(dir);
                }
            });
            ui.label(
                egui::RichText::new(
                    "Plug-ins built for Linux (a .vst3 holding Contents/x86_64-linux) from that folder and your usual plug-in folders.",
                )
                .weak(),
            );
        });
        if !survey.coming_back.is_empty() {
            ui.strong("Coming back");
            for c in &survey.coming_back {
                ui.label(c.rsplit('/').next().unwrap_or(c));
            }
        }

        let refound = s.plugins_folder != before.plugins_folder;
        if s != before {
            *self.plus.store() = s;
            self.plus.save();
        }
        self.plus.look = Some(look);
        if sync {
            self.plus_sync();
        } else if refound {
            self.plus_look();
        }
    }
}

fn toggle<T: PartialEq + Clone>(list: &mut Vec<T>, x: &T, on: bool) {
    list.retain(|y| y != x);
    if on {
        list.push(x.clone());
    }
}
