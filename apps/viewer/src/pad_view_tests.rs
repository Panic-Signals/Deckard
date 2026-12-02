//! The pattern editor's Audition and Pad view (`pad_view.rs`, `layout/pad_view.rs`).

use crate::pad_view::PadAct;

/// The app with a new project.
fn app() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    app
}

/// On Focus (On Trigger, Pinned) is one value: the Pad view sets what the controllers
/// read, and a controller's Focus knob sets what the Pad view shows.
#[test]
fn pinned_focus_is_one_value_for_the_window_and_the_controllers() {
    let mut app = app();
    assert!(!app.surface_view().focus_pinned, "On Trigger by default");
    app.pad_act(PadAct::FocusPinned(true));
    assert!(app.surface_view().focus_pinned, "the window's choice reaches the controller");
    app.surface_act(deckard_surface::Action::FocusPinned(false));
    assert!(!app.settings.focus_pinned, "the controller's knob reaches the window");
}
