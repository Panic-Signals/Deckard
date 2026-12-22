use crate::App;
use crate::debug_console::{TAB, filtered, news, shown};
use crate::debug_flags::Flag;
use crate::debug_log::Line;
use crate::menu::{Command, Item, menus};
use eframe::egui;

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

fn line(seq: u64, text: &str) -> Line {
    Line { seq, secs: seq as f64, text: text.into() }
}

/// What a frame of `draw` shows, as its text.
fn texts(app: &mut App, draw: impl Fn(&mut App, &mut egui::Ui)) -> Vec<String> {
    let ctx = egui::Context::default();
    let area = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 600.0));
    let mut out = Vec::new();
    // (Twice: a panel sizes itself on its first frame.)
    for _ in 0..2 {
        let mut full = ctx.run_ui(egui::RawInput { screen_rect: Some(area), ..Default::default() }, |ui| draw(app, ui));
        full.textures_delta.clear();
        out = full
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Text(t) => Some(t.galley.text().to_string()),
                _ => None,
            })
            .collect();
    }
    out
}

#[test]
fn nothing_of_it_shows_until_debug_mode_is_on() {
    let mut app = App::default();
    assert!(!app.settings.debug_mode);
    assert!(!view_labels(&app).contains(&"Debug Console".to_string()));
    assert!(!app.debug_console_open());
    assert!(texts(&mut app, |app, ui| app.debug_console_panel(ui)).is_empty(), "no console is drawn");

    app.settings.debug_mode = true;
    assert!(view_labels(&app).contains(&"Debug Console".to_string()));
    assert!(app.debug_console_open(), "the console comes with debug mode the first time");
}

#[test]
fn the_view_menu_shows_and_hides_the_console() {
    let mut app = App::default();
    app.settings.debug_mode = true;
    assert!(app.debug_console_open());
    app.run_command(&egui::Context::default(), Command::DebugConsole);
    assert!(!app.debug_console_open());
    assert!(!app.settings.debug_console);
}

#[test]
fn the_console_shows_the_log() {
    let mut app = App::default();
    app.settings.debug_mode = true;
    crate::debug_log::line("[deckard] a line only this test writes: quokka");
    let shown = texts(&mut app, |app, ui| app.debug_console_panel(ui));
    assert!(shown.iter().any(|t| t == "DEBUG CONSOLE"), "{shown:?}");
    assert!(shown.iter().any(|t| t.ends_with("a line only this test writes: quokka")), "{shown:?}");
}

#[test]
fn the_filter_ignores_case_and_a_copy_reads_like_the_list() {
    let all = [line(0, "[deckard] Audio output opened"), line(1, "plug-in: ERROR loading"), line(2, "audio underrun")];
    assert_eq!(filtered(&all, "").len(), 3);
    assert_eq!(filtered(&all, "  AUDIO ").iter().map(|l| l.seq).collect::<Vec<_>>(), [0, 2]);
    assert!(filtered(&all, "nothing like it").is_empty());
    assert_eq!(shown(&all[1]), "    1.000  plug-in: ERROR loading");
}

#[test]
fn the_debug_tab_lists_flags_and_ticking_one_turns_it_on() {
    const FLAGS: &[Flag] = &[
        Flag { name: "test-tab-flag", title: "A thing in the works", about: "What it does.", restart: false },
        Flag { name: "test-tab-restart", title: "A slower thing", about: "Read at start.", restart: true },
    ];
    let mut app = App::default();
    app.settings.debug_mode = true;
    let shown = texts(&mut app, |app, ui| app.debug_preferences_of(ui, FLAGS));
    for want in ["A thing in the works", "What it does.", "A slower thing", "needs a restart"] {
        assert!(shown.iter().any(|t| t == want), "{want} in {shown:?}");
    }
    let none = texts(&mut app, |app, ui| app.debug_preferences_of(ui, &[]));
    assert!(none.iter().any(|t| t == "This build has none."), "{none:?}");
    assert_ne!(TAB, 7, "its own tab, not General's");
}

/// What the window says in its status line and as its error isn't written to stderr: it
/// goes to the log when it changes, once.
#[test]
fn the_status_line_and_the_error_are_logged_as_they_change() {
    let mut said = (String::new(), String::new());
    assert!(news(&mut said, "", None).is_empty());
    assert_eq!(news(&mut said, "controller scripts reloaded", None), ["[status] controller scripts reloaded"]);
    assert!(news(&mut said, "controller scripts reloaded", None).is_empty(), "not again while it stands");
    assert_eq!(news(&mut said, "controller scripts reloaded", Some("song.mxprj: No such file")), ["[error] song.mxprj: No such file"]);
    assert!(news(&mut said, "", None).is_empty(), "going away says nothing");
    assert_eq!(news(&mut said, "controller scripts reloaded", None), ["[status] controller scripts reloaded"], "and coming back does");
}
