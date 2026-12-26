//! The controller renames the focused pattern, scene, group or sound (its Pattern and
//! Scene pages and Pad mode, with SHIFT): the app renames it as the window would.

use super::*;
use deckard_surface::ColorOf;

fn names(app: &App) -> (String, String, String, String) {
    let doc = app.doc.as_ref().unwrap().borrow();
    let p = doc.project();
    let g = &p.groups[0];
    (g.patterns[1].name.clone(), p.scenes[0].name.clone(), g.name.clone(), g.sounds[2].name.clone())
}

#[test]
fn the_focused_one_is_renamed_and_trimmed() {
    let mut h = blank_harness(false);
    let app = h.state_mut();
    {
        let mut doc = app.doc.as_ref().unwrap().borrow_mut();
        doc.add_pattern(0, 0, "Pattern 1").unwrap();
        doc.add_pattern(0, 0, "Pattern 2").unwrap();
    }
    (app.group, app.sound, app.pattern, app.scene) = (0, 2, 1, 0);
    app.rename_focused(ColorOf::Pattern, " Fill ".into());
    app.rename_focused(ColorOf::Scene, "Drop".into());
    app.rename_focused(ColorOf::Group, "Drums".into());
    app.rename_focused(ColorOf::Sound, "Clap".into());
    assert_eq!(names(app), ("Fill".into(), "Drop".into(), "Drums".into(), "Clap".into()));
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo(), "undoable, as the window's rename");
    assert_ne!(names(app).3, "Clap", "the last rename undone");
}

#[test]
fn an_empty_name_renames_nothing() {
    let mut h = blank_harness(false);
    let app = h.state_mut();
    let before = app.doc.as_ref().unwrap().borrow().project().scenes[0].name.clone();
    app.scene = 0;
    app.rename_focused(ColorOf::Scene, "   ".into());
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().scenes[0].name, before);
}
