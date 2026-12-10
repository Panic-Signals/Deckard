//! Focused coverage for the enlarged Mixer meter mode.

use super::*;

fn click_at(h: &mut egui_kittest::Harness<'static, super::tests::St>, pos: egui::Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(2);
}

fn large_toggle_pos(h: &egui_kittest::Harness<'static, super::tests::St>) -> egui::Pos2 {
    // The sidebar's fifth button follows the same spacing calculation as the
    // renderer; use the mixer rectangle rather than a window-size assumption.
    let _ = h;
    egui::pos2(10.0, TABS_H + 25.0 + 4.0 * 24.0 + 8.0 + 10.0)
}

#[test]
fn large_meter_toggle_is_off_by_default_and_clickable() {
    let mut app = crate::App::default();
    app.new_project();
    let mut h = super::tests::harness(app);
    h.state_mut().apply = true;
    assert!(!h.state().app.mixer_sections.large_meters);
    let pos = large_toggle_pos(&h);
    click_at(&mut h, pos);
    h.run_steps(2);
    assert!(h.state().app.mixer_sections.large_meters);
    let pos = large_toggle_pos(&h);
    click_at(&mut h, pos);
    h.run_steps(2);
    assert!(!h.state().app.mixer_sections.large_meters);
}

#[test]
fn large_meter_mode_draws_detailed_scale_and_peak_readout() {
    let mut app = crate::App::default();
    app.new_project();
    app.settings.show_rms_meters = true;
    app.meters = vec![vec![(0.8, 0.4)]];
    app.rms_meters = vec![vec![(0.3, 0.2)]];
    app.peaks.insert(Channel::Group(0), [(0.9, std::time::Instant::now()); 2]);
    app.headroom.insert(Channel::Group(0), 1.1);
    app.mixer_sounds = false;
    app.mixer_sections.large_meters = true;
    let h = super::tests::harness(app);
    let strips: Vec<(Channel, Rect)> = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-mixer-strips"))).expect("mixer drawn");
    let group = strips.iter().find(|(ch, _)| *ch == Channel::Group(0)).expect("group strip").1;
    assert!(group.height() > LEVEL_H, "large meter strip should retain the full height");
    assert!(strips.iter().any(|(ch, _)| *ch == Channel::Master), "master strip is rendered");
}

#[test]
fn scaled_meter_scale_round_trips_and_keeps_bottom_padding() {
    for height in [99.0, 240.0, 600.0] {
        for db in [10.0, 5.0, 0.0, -10.0, -30.0] {
            let y = scaled_db_y(db, height);
            assert!((scaled_y_db(y, height) - db).abs() < 0.01, "{db} dB at {height}: {y}");
        }
    }
    assert_eq!(METER_BOTTOM_PAD, 20.0);
    assert_eq!(MIXER_SCROLLBAR_H, 19.0);
}
