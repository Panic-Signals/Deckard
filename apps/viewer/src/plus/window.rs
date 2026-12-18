//! The Maschine+ window: the units found (and the card in a card reader), Pair, then
//! what to send with sizes, what comes back, the card's free space, and Sync.

use super::{Answer, Target, card, find, job, store};
use eframe::egui;
use std::sync::atomic::Ordering;

/// About how many bytes what's ticked comes to on the USB stick and on the SD card, less
/// the libraries the Maschine+ has.
pub(crate) fn ticked(look: &super::Look, survey: &job::Survey, s: &super::store::Store) -> (u64, u64) {
    let there = survey.places.there();
    let (mut stick, mut card) = (0, 0);
    let mut add = |path: &str, size: u64| {
        *(if survey.places.to_stick(path, s.libraries_to_card) { &mut stick } else { &mut card }) += size;
    };
    for l in look.libraries.iter().filter(|l| s.libraries.contains(&l.name) && !l.is_there(&there)) {
        add(&l.card(), l.size);
    }
    if s.pictures {
        add(super::desk::PICTURES_ON_CARD, survey.pictures);
    }
    let kinds = survey.kinds.iter().filter(|(k, ..)| s.kinds.iter().any(|x| x == k.key())).map(|k| k.2);
    let projects = look.projects.iter().filter(|(p, _)| s.projects.contains(p)).map(|(_, at)| at.size);
    let samples: u64 = survey.sample_folders.iter().map(|f| f.2).sum();
    if survey.places.stick.is_some() && !s.libraries_to_card {
        stick += samples;
    } else {
        card += samples;
    }
    card += kinds.chain(projects).sum::<u64>();
    (stick, card)
}

/// "Ticked: about 4.0 GB for the SD card, with 56.0 GB free", in red when it's more.
fn room(ui: &mut egui::Ui, place: &str, ticked: u64, free: u64) {
    let (ticked_, free_) = (job::bytes(ticked), job::bytes(free));
    if ticked > free {
        let text = format!("{place}: about {ticked_} ticked, more than is free ({free_}). Untick some libraries.");
        ui.label(egui::RichText::new(text).color(egui::Color32::LIGHT_RED));
    } else {
        ui.label(format!("{place}: about {ticked_} ticked, {free_} free"));
    }
}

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
            .vscroll(false)
            .show(ctx, |ui| {
                // The list scrolls; Sync and its progress stay in sight below it.
                let bar = if self.plus.target.is_some() { 150.0 } else { 40.0 };
                egui::ScrollArea::vertical().max_height((crate::layout::dialog_max_height(ctx) - bar).max(120.0)).show(ui, |ui| {
                    self.plus_units(ui);
                    if self.plus.target.is_some() {
                        ui.separator();
                        self.plus_choices(ui);
                    }
                });
                ui.separator();
                let sync = self.plus_sync_bar(ui);
                if !self.plus.message.is_empty() {
                    ui.label(&self.plus.message);
                }
                if let Some((ok, text)) = &self.plus.result {
                    let text = egui::RichText::new(text);
                    ui.label(if *ok { text } else { text.color(egui::Color32::LIGHT_RED) });
                }
                if sync {
                    self.plus_sync();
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
        ui.strong("Or: its SD card, in this computer's card reader");
        let readers = self.plus.readers.clone();
        if readers.is_empty() {
            ui.label(egui::RichText::new("No Maschine+ SD card found in this computer.").weak());
        }
        for r in &readers {
            ui.horizontal(|ui| {
                ui.label(r.display().to_string());
                self.plus_use_button(ui, Target::Reader(r.clone()));
            });
        }
        ui.horizontal(|ui| {
            if ui.button("Check for the card again").clicked() {
                self.plus.readers = find::cards(&find::volumes());
            }
            if ui.button("Pick the card myself…").on_hover_text("When the card isn't found: choose the card's top folder").clicked()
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

    /// Below the list: Sync now, Refresh and the card's free space; while syncing, what
    /// it's doing, its progress and Cancel. True when Sync now was pressed.
    fn plus_sync_bar(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(p) = self.plus.running.clone() {
            ui.label(p.now.lock().unwrap().clone());
            let (done, total) = (p.files_done.load(Ordering::Relaxed), p.files_total.load(Ordering::Relaxed));
            let (bytes, all) = (p.tally.bytes.load(Ordering::Relaxed), p.bytes_total.load(Ordering::Relaxed));
            ui.horizontal(|ui| {
                match progress_text(done, total, bytes, all) {
                    Some(text) => {
                        ui.add(egui::ProgressBar::new(bytes as f32 / all.max(1) as f32).text(text).desired_width(360.0));
                    }
                    None => {
                        ui.spinner();
                    }
                }
                if ui.button("Cancel").clicked() {
                    p.tally.cancel.store(true, Ordering::Relaxed);
                }
            });
            return false;
        }
        let Some(survey) = self.plus.look.as_ref().and_then(|l| l.survey.as_ref().ok()).cloned() else {
            if self.plus.target.is_none() {
                ui.label(egui::RichText::new("Select a Maschine+ or its SD card above.").weak());
            }
            return false;
        };
        let (mut sync, mut all) = (false, false);
        ui.horizontal(|ui| {
            sync = ui.add_enabled(!self.plus.busy(), egui::Button::new(egui::RichText::new("Sync now").strong())).clicked();
            if ui.add_enabled(!self.plus.busy(), egui::Button::new("Sync all")).on_hover_text("Tick everything, then sync").clicked() {
                all = true;
            }
            if ui
                .add_enabled(!self.plus.busy(), egui::Button::new("Refresh"))
                .on_hover_text("Look again at what's on this computer and on the Maschine+")
                .clicked()
            {
                self.plus_look();
            }
        });
        let ticked = self.plus.look.take().map_or((0, 0), |look| {
            let size = ticked(&look, &survey, self.plus.store());
            self.plus.look = Some(look);
            size
        });
        if let Some((free, _)) = survey.places.stick {
            room(ui, "USB stick", ticked.0, free);
        }
        room(ui, "SD card", ticked.1, survey.space.0);
        ui.label(egui::RichText::new("Sends what's ticked; projects changed on the Maschine+ come back.").weak());
        if all {
            self.plus_sync_all();
        }
        sync
    }

    fn plus_use_button(&mut self, ui: &mut egui::Ui, t: Target) {
        let current = self.plus.target.as_ref() == Some(&t);
        if ui.add_enabled(!current && self.plus.running.is_none(), egui::Button::new(if current { "Selected" } else { "Select" })).clicked()
        {
            self.plus.target = Some(t);
            self.plus.look = None;
            self.plus_look();
        }
    }

    /// What to send, chosen, with sizes; what comes back; and Sync.
    fn plus_choices(&mut self, ui: &mut egui::Ui) {
        if self.plus.running.is_some() {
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
        ui.label(egui::RichText::new("Tick what goes to the Maschine+, then Sync now below.").weak());
        if let Some(open) = &survey.open {
            let name = open.rsplit('/').next().unwrap_or(open);
            ui.label(egui::RichText::new(format!("Open on the Maschine+: {name} (a sync never replaces it)")).weak());
        }

        egui::CollapsingHeader::new(format!(
            "Projects ({} of {} ticked)",
            look.projects.iter().filter(|(p, _)| s.projects.contains(p)).count(),
            look.projects.len()
        ))
        .default_open(false)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.small_button("All").clicked() {
                    s.projects = look.projects.iter().map(|(p, _)| p.clone()).collect();
                }
                if ui.small_button("None").clicked() {
                    s.projects.clear();
                }
            });
            for (path, at) in &look.projects {
                ui.horizontal(|ui| {
                    let mut on = s.projects.contains(path);
                    let name = path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                    if ui.checkbox(&mut on, format!("{name} ({})", job::bytes(at.size))).on_hover_text(path.display().to_string()).changed()
                    {
                        toggle(&mut s.projects, path, on);
                    }
                    if let Some((with, missing)) = survey.samples.get(path) {
                        if *with > 0 {
                            ui.label(egui::RichText::new(format!("with its {with} sample{}", if *with == 1 { "" } else { "s" })).weak());
                        }
                        if !missing.is_empty() {
                            let n = missing.len();
                            let text = format!("{n} sample{} not found on this computer", if n == 1 { "" } else { "s" });
                            ui.label(egui::RichText::new(text).color(ui.visuals().warn_fg_color)).on_hover_text(missing.join("\n"));
                        }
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
        ui.label(egui::RichText::new("From your user folders (Maschine 3, Maschine 2, User Content):").weak());
        for &(kind, count, size) in &survey.kinds {
            let mut on = s.kinds.iter().any(|k| k == kind.key());
            if ui.checkbox(&mut on, format!("{} ({count}, {})", kind.label(), job::bytes(size))).changed() {
                toggle(&mut s.kinds, &kind.key().to_string(), on);
            }
        }
        ui.label(egui::RichText::new("Your own sample folders, anywhere on this computer:").weak());
        for folder in s.sample_folders.clone() {
            ui.horizontal(|ui| {
                let size = survey.sample_folders.iter().find(|f| f.0 == folder);
                let size = size.map_or("looking…".into(), |(_, n, size)| format!("{n} samples, {}", job::bytes(*size)));
                ui.label(format!("{} ({size})", folder.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())))
                    .on_hover_text(folder.display().to_string());
                if ui.small_button("Remove").on_hover_text("Stop sending it; nothing is deleted").clicked() {
                    s.sample_folders.retain(|f| *f != folder);
                }
            });
        }
        if ui.small_button("Add a sample folder…").clicked()
            && let Some(dir) = rfd::FileDialog::new().set_title("A folder of samples for the Maschine+").pick_folder()
            && !s.sample_folders.contains(&dir)
        {
            s.sample_folders.push(dir);
        }
        if survey.places.stick.is_some() {
            ui.horizontal(|ui| {
                ui.label("New libraries, samples, pictures and plug-ins go to:");
                ui.radio_value(&mut s.libraries_to_card, false, "USB stick");
                ui.radio_value(&mut s.libraries_to_card, true, "SD card (loads faster)");
            });
        }
        let there = survey.places.there();
        egui::CollapsingHeader::new(format!(
            "Libraries ({} of {} ticked)",
            look.libraries.iter().filter(|l| s.libraries.contains(&l.name)).count(),
            look.libraries.len()
        ))
        .default_open(false)
        .show(ui, |ui| {
            for l in &look.libraries {
                let mut on = s.libraries.contains(&l.name);
                let there = if l.is_there(&there) { ", on the Maschine+" } else { "" };
                if ui.checkbox(&mut on, format!("{} ({}{there})", l.name, job::bytes(l.size))).changed() {
                    toggle(&mut s.libraries, &l.name, on);
                }
            }
        });
        egui::CollapsingHeader::new(format!(
            "Linux plug-ins ({} of {} ticked)",
            look.plugins.iter().filter(|p| s.plugins.contains(p)).count(),
            look.plugins.len()
        ))
        .default_open(false)
        .show(ui, |ui| {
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
        ui.checkbox(&mut s.pictures, format!("Pictures of libraries and presets ({})", job::bytes(survey.pictures)))
            .on_hover_text("NI Resources: the artwork the browser shows. Sound previews go with their libraries and presets.");
        if !survey.coming_back.is_empty() {
            ui.strong("Coming back");
            for c in &survey.coming_back {
                ui.label(c.rsplit('/').next().unwrap_or(c));
            }
        }

        let refound = s.plugins_folder != before.plugins_folder || s.sample_folders != before.sample_folders;
        if s != before {
            *self.plus.store() = s;
            self.plus.save();
        }
        self.plus.look = Some(look);
        if refound {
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

/// A sync's progress line ("3 of 120 files, 1.2 GB of 4.0 GB"), once it knows what it
/// copies; none while it's still reading projects and comparing.
pub(crate) fn progress_text(done: usize, total: usize, bytes: u64, all: u64) -> Option<String> {
    (total > 0).then(|| format!("{done} of {total} files, {} of {}", job::bytes(bytes), job::bytes(all)))
}
