//! The window's title names the project.

use eframe::egui;
use std::path::PathBuf;

use crate::App;

/// The titles a frame gives the window.
fn titles(app: &App, ctx: &egui::Context) -> Vec<String> {
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.title_window(ui.ctx()));
    out.textures_delta.clear();
    out.viewport_output[&egui::ViewportId::ROOT]
        .commands
        .iter()
        .filter_map(|c| if let egui::ViewportCommand::Title(t) = c { Some(t.clone()) } else { None })
        .collect()
}

#[test]
fn the_window_is_named_after_the_project() {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    let ctx = egui::Context::default();
    assert_eq!(titles(&app, &ctx), ["DECKARD"], "no project");
    app.new_project();
    app.path = Some(PathBuf::from("/Projects/ambient drones.mxprj"));
    assert_eq!(titles(&app, &ctx), ["ambient drones — DECKARD"]);
    assert!(titles(&app, &ctx).is_empty(), "said once, not every frame");
    app.path = Some(PathBuf::from("/Projects/Rest In Power.mxprj"));
    assert_eq!(titles(&app, &ctx), ["Rest In Power — DECKARD"], "saved as another, or another opened");
    app.path = None;
    assert_eq!(titles(&app, &ctx).len(), 1, "a new one, not saved yet");
}
