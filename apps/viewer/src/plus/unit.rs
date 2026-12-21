//! The Maschine+'s own settings in the sync window's Connect step, once it's connected over
//! Wi-Fi: its files in a browser and SSH (src/unit_settings.rs has its side).

use super::draw::{self, Glyph, ink};
use super::{Answer, Target, card};
use crate::unit_settings::{Ask, Now};
use eframe::egui::{self, Align, Layout, RichText, Sense, Ui, vec2};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Panel {
    /// How its settings are; none: not told.
    pub now: Option<Now>,
    /// Being asked or changed.
    waiting: bool,
    /// The new passwords, as typed.
    pub files: String,
    pub ssh: String,
    /// How the last change went.
    said: Option<Result<(), String>>,
}

impl Panel {
    /// What it answered.
    pub(super) fn answered(&mut self, changed: bool, r: Result<Now, String>) {
        self.waiting = false;
        match r {
            Ok(now) => {
                self.now = Some(now);
                self.said = changed.then_some(Ok(()));
                if changed {
                    (self.files, self.ssh) = Default::default();
                }
            }
            Err(e) => self.said = Some(Err(e)),
        }
    }
}

fn read(mut res: ureq::http::Response<ureq::Body>) -> Result<String, String> {
    let status = res.status().as_u16();
    let text = res.body_mut().read_to_string().map_err(card::failed)?;
    match status {
        200..=299 => Ok(text),
        // (What it refuses, it says why.)
        400 => Err(text),
        404 => Err("Update DECKARD on the Maschine+ to change its settings from here".into()),
        n => Err(card::failed(ureq::Error::StatusCode(n))),
    }
}

/// The settings of the Maschine+ at `address`.
pub(crate) fn look(address: &str, token: &str) -> Result<Now, String> {
    let res = card::agent()
        .get(format!("http://{address}/_deckard/settings"))
        .header("Authorization", format!("Bearer {token}"))
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(card::failed)?;
    let v = serde_json::from_str(&read(res)?).map_err(|e| e.to_string())?;
    Now::from_json(&v).ok_or_else(|| "The Maschine+ answered something else".into())
}

/// Change them, and wait until that's done (some seconds at most): how they are then.
pub(crate) fn change(address: &str, token: &str, ask: &Ask) -> Result<Now, String> {
    let res = card::agent()
        .put(format!("http://{address}/_deckard/settings"))
        .header("Authorization", format!("Bearer {token}"))
        .config()
        .http_status_as_error(false)
        .build()
        .send(ask.to_json().to_string())
        .map_err(card::failed)?;
    read(res)?;
    let mut now = look(address, token)?;
    for _ in 0..60 {
        if !now.busy {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        now = look(address, token)?;
    }
    // (It said yes and couldn't do it.)
    if now.busy || ask.ssh.is_some_and(|on| on != now.ssh) || ask.files.is_some_and(|on| on != now.files) {
        return Err("The Maschine+ couldn't change that. Its own SETTINGS, WI-FI, may say why".into());
    }
    Ok(now)
}

/// What a person did in one of the two parts.
#[derive(Default)]
struct Did {
    switch: bool,
    password: bool,
}

/// One of them: its name, whether it's on, the switch, and a new password.
fn part(ui: &mut Ui, g: Glyph, name: &str, says: &str, on: bool, kept: bool, can: bool, typed: &mut String) -> Did {
    let mut did = Did::default();
    egui::Frame::new().fill(draw::PANEL).corner_radius(8.0).inner_margin(14.0).show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        let ready = crate::secret::good(typed);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            draw::glyph(ui.painter(), r.center(), 0.9, g, if on { draw::GREEN } else { ink(140) });
            draw::heading(ui, name, 14.5);
            ui.label(RichText::new(if on { "On" } else { "Off" }).size(13.0).color(if on { draw::GREEN } else { ink(140) }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let word = if on { "Turn off" } else { "Turn on" };
                // (Turned on the first time, it needs a password: the one typed below.)
                let r = draw::plain(ui, word, can && (on || kept || ready));
                let enabled = r.enabled();
                r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, format!("{word} {name}")));
                did.switch = r.clicked();
            });
        });
        draw::note(ui, says);
        ui.horizontal(|ui| {
            let hint = if kept { "New password" } else { "Choose a password" };
            let edit = egui::TextEdit::singleline(typed).password(true).hint_text(hint).desired_width(210.0);
            let r = ui.add(edit.margin(egui::Margin::symmetric(10, 8)));
            let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let b = draw::plain(ui, if kept { "Change" } else { "Set" }, can && ready);
            b.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, can && ready, format!("Change the password of {name}")));
            did.password = b.clicked() || (entered && can && ready);
        });
        if !typed.is_empty() && !ready {
            ui.label(RichText::new(crate::secret::RULE).size(12.5).color(draw::AMBER));
        }
    });
    did
}

impl crate::App {
    /// Ask the Maschine+ connected to how its settings are.
    pub(super) fn plus_unit_look(&mut self) {
        self.plus.unit = Panel::default();
        let Some(Target::Wifi(u)) = self.plus.target.clone() else { return };
        self.plus.unit.waiting = true;
        self.plus.ask(move || Answer::Unit(u.address.clone(), false, look(&u.address, &u.token)));
    }

    fn plus_unit_change(&mut self, ask: Ask) {
        let Some(Target::Wifi(u)) = self.plus.target.clone() else { return };
        self.plus.unit.waiting = true;
        self.plus.unit.said = None;
        self.plus.ask(move || Answer::Unit(u.address.clone(), true, change(&u.address, &u.token, &ask)));
    }

    /// The Connect step's settings of the Maschine+ connected to.
    pub(super) fn plus_unit(&mut self, ui: &mut Ui) {
        let Some(Target::Wifi(u)) = self.plus.target.clone() else { return };
        if !self.plus.look.as_ref().is_some_and(|l| l.survey.is_ok()) {
            return;
        }
        let p = &mut self.plus.unit;
        if p.now.is_none() && p.said.is_none() {
            return;
        }
        let mut ask = None;
        ui.add_space(14.0);
        draw::heading(ui, "Settings on the Maschine+", 15.0);
        if let Some(now) = p.now.clone() {
            let can = !p.waiting;
            let says = format!("Open http://{} in a browser to see and add files.", u.address);
            let did = part(ui, Glyph::Folder, "Files in a browser", &says, now.files, now.files_password, can, &mut p.files);
            let typed = crate::secret::good(&p.files).then(|| p.files.clone());
            if did.password {
                ask = Some(Ask { files_password: typed, ..Default::default() });
            } else if did.switch {
                let files_password = typed.filter(|_| !now.files && !now.files_password);
                ask = Some(Ask { files: Some(!now.files), files_password, ..Default::default() });
            }
            if now.ssh_available {
                let says = "Log in to the Maschine+ as root, from a terminal.";
                let did = part(ui, Glyph::Unit, "SSH", says, now.ssh, now.ssh_password, can, &mut p.ssh);
                let typed = crate::secret::good(&p.ssh).then(|| p.ssh.clone());
                if did.password {
                    ask = Some(Ask { ssh_password: typed, ..Default::default() });
                } else if did.switch {
                    let ssh_password = typed.filter(|_| !now.ssh && !now.ssh_password);
                    ask = Some(Ask { ssh: Some(!now.ssh), ssh_password, ..Default::default() });
                }
            }
            draw::note(ui, "The Maschine+ shows both passwords in SETTINGS, under WI-FI.");
        }
        if p.waiting {
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(draw::ACCENT));
                draw::note(ui, "Asking the Maschine+…");
            });
        }
        match &p.said {
            Some(Ok(())) => drop(ui.label(RichText::new("Changed").size(13.0).color(draw::GREEN))),
            Some(Err(e)) => drop(ui.add(egui::Label::new(RichText::new(e).size(13.0).color(draw::AMBER)).wrap())),
            None => {}
        }
        if let Some(ask) = ask {
            self.plus_unit_change(ask);
        }
    }
}
