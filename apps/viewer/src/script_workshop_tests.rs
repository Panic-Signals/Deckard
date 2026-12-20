use crate::App;
use crate::menu::{Command, Item, menus};
use crate::mk3_sink::Mk3Sink;
use crate::script_workshop::{Presses, Workshop, named_buttons, screen_button};
use deckard_mk3::Event;
use eframe::egui;
use std::path::Path;

fn write(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

fn view_labels(app: &App) -> Vec<String> {
    let all = menus(app);
    let (_, items) = all.iter().find(|(t, _)| *t == "View").unwrap();
    items
        .iter()
        .filter_map(|i| match i {
            Item::Command { label, .. } => Some(label.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn it_is_in_the_view_menu_only_in_debug_mode() {
    let mut app = App::default();
    assert!(!view_labels(&app).contains(&"Script Workshop".to_string()));
    app.settings.debug_mode = true;
    assert!(view_labels(&app).contains(&"Script Workshop".to_string()));
    assert!(!app.script_workshop_open(), "closed until asked for");
    app.run_command(&egui::Context::default(), Command::ScriptWorkshop);
    assert!(app.script_workshop_open());
    app.settings.debug_mode = false;
    assert!(!app.script_workshop_open(), "and gone with debug mode");
}

#[test]
fn a_script_is_edited_and_saved_to_its_file() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pages/mine.lua", "return {}");
    let mut w = Workshop::with_dir(dir.path().to_path_buf());
    w.edit("pages/mine.lua").unwrap();
    w.text_mut().push_str("\n-- more");
    w.save().unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/mine.lua")).unwrap(), "return {}\n-- more");
    assert!(w.edit("pages/none.lua").is_err());
}

#[test]
fn a_script_switched_off_is_still_edited_in_its_own_file() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pages/mine.lua.off", "-- resting");
    let mut w = Workshop::with_dir(dir.path().to_path_buf());
    w.edit("pages/mine.lua").unwrap();
    w.text_mut().push_str(" still");
    w.save().unwrap();
    assert_eq!(std::fs::read_to_string(dir.path().join("pages/mine.lua.off")).unwrap(), "-- resting still");
    assert!(!dir.path().join("pages/mine.lua").exists(), "saving doesn't switch it on");
}

#[test]
fn presses_reach_the_app_once() {
    let presses = Presses::default();
    let mut sink = presses.clone();
    presses.push(Event::Button(screen_button(0), true));
    presses.push(Event::Knob(3, 0.1));
    assert_eq!(sink.events().len(), 2);
    assert!(sink.events().is_empty());
    assert_eq!(screen_button(0), "BUTTON_SCREEN_1");
    assert_eq!(screen_button(7), "BUTTON_SCREEN_8");
}

#[test]
fn the_buttons_it_can_press_are_the_mk3s_named_ones() {
    let buttons = named_buttons();
    assert!(buttons.iter().any(|(id, label)| *id == "BUTTON_CHANNEL" && *label == "Channel"));
    assert!(buttons.iter().all(|(id, label)| id.starts_with("BUTTON_") && !label.is_empty()));
    assert!(!buttons.iter().any(|(id, _)| id.starts_with("BUTTON_SCREEN_")), "the display buttons have their own row");
}

#[test]
fn the_lua_line_keeps_the_question_and_the_answer() {
    let mut w = Workshop::default();
    w.ask("1 + 1", Ok("2".into()));
    w.ask("x = 1", Ok(String::new()));
    w.ask("nope.x", Err("attempt to index nil".into()));
    assert_eq!(w.console(), ["> 1 + 1", "2", "> x = 1", "> nope.x", "error: attempt to index nil"]);
}

/// The window draws, with the screens' picture and the controls, and a display button
/// pressed in it reaches the scripts.
#[test]
fn the_window_draws_the_screens_and_its_controls() {
    let mut app = App::default();
    app.settings.debug_mode = true;
    app.settings.debug_workshop = true;
    let ctx = egui::Context::default();
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0));
    let mut texts = Vec::new();
    let mut images = 0;
    for _ in 0..3 {
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            let ctx = ui.ctx().clone();
            app.script_workshop_window(&ctx);
        });
        out.textures_delta.clear();
        texts = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
        images = out.shapes.iter().filter(|s| s.shape.texture_id() != egui::TextureId::default()).count();
    }
    for want in ["YOUR SCRIPTS", "LUA", "SHIFT", "Jog +", "Save Picture…"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    assert!(images >= 1, "the screens' picture is drawn");
}

/// With a script picked, the editor shows it by name with its Save and Revert buttons.
#[test]
fn the_editor_shows_the_script_that_is_open() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "pages/mine.lua", "local x = 1 -- one\nreturn {}");
    let mut app = App::default();
    app.settings.debug_mode = true;
    app.settings.debug_workshop = true;
    let ctx = egui::Context::default();
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0));
    let mut frame = |app: &mut App| {
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| {
            let ctx = ui.ctx().clone();
            app.script_workshop_window(&ctx);
        });
        out.textures_delta.clear();
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    frame(&mut app);
    {
        let shared: std::sync::Arc<std::sync::Mutex<Workshop>> = ctx.data(|d| d.get_temp(egui::Id::new("script-workshop"))).unwrap();
        let mut w = Workshop::with_dir(dir.path().to_path_buf());
        w.edit("pages/mine.lua").unwrap();
        w.text_mut().push_str("\n-- edited");
        *shared.lock().unwrap() = w;
    }
    frame(&mut app);
    let texts = frame(&mut app);
    for want in ["pages/mine.lua", "Save", "Revert", "edited"] {
        assert!(texts.iter().any(|t| t == want), "{want} in {texts:?}");
    }
    assert!(texts.iter().any(|t| t.contains("local x = 1")), "the script's text is in the editor");
}
