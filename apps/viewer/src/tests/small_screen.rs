use super::*;

/// Render the opt-in small-screen paths together so coverage exercises the same
/// short-window combinations users actually encounter.  These are deliberately
/// state-driven: none of the checks needs a Maschine installation or plug-in scan.
#[test]
fn small_screen_renders_short_dialogs_and_panels() {
    let mut h = blank_harness(true);
    h.set_size(egui::vec2(900.0, 420.0));
    h.state_mut().settings.small_screen_workarounds = true;

    // The preferences and hardware routing panes use the hidden outer scroll area.
    for tab in [0, 2, 4, 5, 6, 7] {
        h.state_mut().prefs = Some(tab);
        h.state_mut().routing_outputs = true;
        h.run_steps(2);
    }
    h.state_mut().prefs = None;

    // Each of these windows has a short-screen viewport or a newly hidden scrollbar.
    h.state_mut().audio_monitor = true;
    h.state_mut().export.open = true;
    h.state_mut().bounce.confirm = Some((0, 0));
    h.state_mut().repeat_panel = true;
    h.state_mut().lock_panel = true;
    h.state_mut().midi_monitor = true;
    h.run_steps(3);

    h.state_mut().audio_monitor = false;
    h.state_mut().export.open = false;
    h.state_mut().bounce.confirm = None;
    h.state_mut().repeat_panel = false;
    h.state_mut().lock_panel = false;
    h.state_mut().midi_monitor = false;

    // Render every main panel with the workaround enabled.
    h.state_mut().song_view = true;
    h.run_steps(2);
    h.state_mut().song_view = false;
    h.state_mut().mixer = true;
    h.run_steps(2);
    h.state_mut().mixer = false;
    h.state_mut().lfos = true;
    h.run_steps(2);
}

/// The top-level menu and its long history/recent submenus take the small-screen
/// branch when they are opened from the header.
#[test]
fn small_screen_header_menu_scrolls() {
    let mut h = blank_harness(false);
    h.state_mut().settings.small_screen_workarounds = true;
    h.set_size(egui::vec2(900.0, 360.0));
    h.run_steps(2);
    for label in ["File", "Edit", "View", "Controller", "Help"] {
        if let Some(item) = h.query_by_label(label) {
            item.click();
            h.run_steps(2);
        }
    }
}
