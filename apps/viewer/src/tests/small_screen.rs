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
    h.state_mut().midi_change = true;
    h.state_mut().lanes_dialog = true;
    h.state_mut().midi_monitor = true;
    h.run_steps(3);

    h.state_mut().audio_monitor = false;
    h.state_mut().export.open = false;
    h.state_mut().bounce.confirm = None;
    h.state_mut().repeat_panel = false;
    h.state_mut().lock_panel = false;
    h.state_mut().midi_change = false;
    h.state_mut().lanes_dialog = false;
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

    // Exercise the nested plug-in picker with the workaround enabled.  The
    // catalog is synthetic so this remains independent of installed plug-ins.
    h.state_mut().catalog.entries = (0..24)
        .map(|i| deckard_plugins::scan::Entry {
            kind: deckard_plugins::scan::Kind::Vst3,
            vendor: "Small-screen vendor".into(),
            name: format!("Instrument {i:02}"),
            instrument: true,
            location: String::new(),
            cid: format!("{i:032X}"),
        })
        .collect();
    h.state_mut().mixer = false;
    h.state_mut().lfos = false;
    h.state_mut().settings.use_vst3 = true;
    h.run_steps(3);
    h.get_by_label("Add plug-in").click();
    h.run_steps(2);
    if let Some(vst) = h.query_by_label("VST3 ⏵") {
        vst.hover();
        h.run_steps(2);
        if let Some(vendor) = h.query_by_label("Small-screen vendor ⏵") {
            vendor.hover();
            h.run_steps(2);
        }
    }

    // About's license block is another short-screen scroll area.
    h.key_press(egui::Key::Escape);
    let mut about = crate::about::State::open();
    about.open_licences_for_test();
    h.state_mut().about = Some(about);
    h.run_steps(3);
}

/// The top-level menu and its long history/recent submenus take the small-screen
/// branch when they are opened from the header.
#[test]
fn small_screen_header_menu_scrolls() {
    let mut h = blank_harness(false);
    h.state_mut().settings.small_screen_workarounds = true;
    h.set_size(egui::vec2(900.0, 360.0));
    h.state_mut().recent = (0..40).map(|i| std::path::PathBuf::from(format!("/tmp/project-{i}.mxprj"))).collect();
    h.run_steps(2);
    click(&mut h, egui::pos2(40.0, 16.0));
    h.run_steps(2);
    if let Some(item) = h.query_by_label("Open Recent ⏵") {
        item.hover();
        h.run_steps(2);
    }
}

#[test]
fn small_screen_song_menus_scroll() {
    let mut h = blank_harness(true);
    h.state_mut().settings.small_screen_workarounds = true;
    h.state_mut().create_empty_clip(deckard_model::PPQ);
    h.run_steps(3);
    let sections: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sections"))).expect("Song sections drawn");
    right_click(&mut h, sections.left_center());
    h.run_steps(2);
    for label in ["Select ⏵", "Insert ⏵", "Insert as Clips ⏵"] {
        if let Some(item) = h.query_by_label(label) {
            item.hover();
            h.run_steps(2);
        }
    }
}

#[test]
fn small_screen_export_lists_extra_output() {
    use deckard_model::extra_out::{Channels, ExtraOut, Owner};
    let mut h = blank_harness(false);
    h.state_mut().settings.small_screen_workarounds = true;
    let doc = h.state().doc.clone().unwrap();
    let mut outputs = doc.borrow().project().extra_outs.clone();
    outputs.push(ExtraOut {
        owner: Owner::Group(0, 0),
        bus: 1,
        plugin: "test-plugin".into(),
        name: "Aux Output".into(),
        level: 1.0,
        pan: 0.0,
        muted: false,
        dest: deckard_model::AudioDest::Ext(1),
        channels: Channels::Stereo,
    });
    doc.borrow_mut().set_extra_outs(outputs).unwrap();
    h.state_mut().export.open = true;
    h.set_size(egui::vec2(900.0, 360.0));
    h.run_steps(3);
}
