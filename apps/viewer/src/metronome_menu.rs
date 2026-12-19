use crate::App;
use crate::layout::{Act, ContextMenu};
use eframe::egui;

#[derive(Clone, Debug)]
pub(crate) enum Config {
    Toggle,
    Volume(u8),
    Sound(String),
    Eighths(bool),
    Swing(i8),
    Advanced(bool),
}

pub(crate) fn apply(cfg: Config, app: &mut App) {
    match cfg {
        Config::Toggle => app.set_metronome(!app.metronome),
        Config::Volume(v) => app.set_metronome_volume(v),
        Config::Sound(s) => app.set_metronome_sound(s),
        Config::Eighths(on) => app.set_metronome_eighths(on),
        Config::Swing(v) => app.set_metronome_swing(v),
        Config::Advanced(on) => app.set_metronome_advanced(on),
    }
}

pub(crate) fn handle(ui: &egui::Ui, response: &egui::Response, app: &App, acts: &mut Vec<Act>) {
    crate::layout::note_rect(ui, "metronome", response.rect);
    if response.clicked() {
        acts.push(Act::Metronome(Config::Toggle));
    }
    show(response, app, acts);
}

fn show(response: &egui::Response, app: &App, acts: &mut Vec<Act>) {
    response.menu_on_right_click(|ui| {
        ui.label("Metronome");
        let mut advanced = app.settings.metronome_advanced;
        if ui.checkbox(&mut advanced, "Advanced metronome").changed() {
            acts.push(Act::Metronome(Config::Advanced(advanced)));
        }
        if app.settings.metronome_advanced {
            ui.separator();
            ui.label("Sound");
            for sound in ["click", "beep", "clave", "rimshot", "cowbell", "soft_tick", "hihat"] {
                let selected = app.settings.metronome_sound == sound;
                if ui.selectable_label(selected, sound).clicked() {
                    acts.push(Act::Metronome(Config::Sound(sound.to_string())));
                    ui.close();
                }
            }
            ui.separator();
            let mut eighths = app.settings.metronome_eighths;
            if ui.checkbox(&mut eighths, "8th notes").changed() {
                acts.push(Act::Metronome(Config::Eighths(eighths)));
            }
            let mut swing = app.settings.metronome_swing as i32;
            ui.add_enabled(app.settings.metronome_eighths, egui::Slider::new(&mut swing, -100..=100).text("Swing").suffix("%"));
            if swing as i8 != app.settings.metronome_swing {
                acts.push(Act::Metronome(Config::Swing(swing as i8)));
            }
        }
        ui.separator();
        let mut volume = app.settings.metronome_volume as i32;
        if ui.add(egui::Slider::new(&mut volume, 0..=100).text("Volume").suffix("%")).changed() {
            acts.push(Act::Metronome(Config::Volume(volume as u8)));
        }
    });
}
