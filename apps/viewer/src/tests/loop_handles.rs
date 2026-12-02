//! Active loop handles: the green cursor and the loop-over-S/E grab priority in
//! the Sound tab, the sampler strip and Sampling → Edit.

use super::*;

fn zone(h: &Harness<'static, App>) -> deckard_model::Zone {
    project_of(h).groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].clone()
}

/// A new project with a tone and its loop active, with the loop's start on the
/// sample's start so the two handles coincide. Keep the temporary WAV alive.
fn looped_app() -> (crate::App, tempfile::TempDir) {
    let (mut app, tmp) = crate::surface_sampling_tests::app();
    let t = deckard_doc::Target::Zone(0, 0, 0);
    let start = {
        let d = app.doc.as_ref().unwrap().borrow();
        d.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].play_range.0 as f64
    };
    layout::apply_acts(
        &mut app,
        vec![
            layout::Act::SetParam(t, "loop_active", 1.0),
            layout::Act::SetParam(t, "loop_range/low", start),
            layout::Act::SetParam(t, "loop_range/high", start + 22_050.0),
        ],
    );
    (app, tmp)
}

#[test]
fn the_sound_tab_loop_handle_shows_the_green_cursor_and_wins_over_s() {
    let (app, _tmp) = looped_app();
    let mut h = harness_of(app, true);
    (h.state_mut().group, h.state_mut().sound, h.state_mut().chain_tab) = (0, 0, layout::ChainTab::Sound);
    h.run_steps(4);
    assert!(zone(&h).loop_active, "the loop is on");
    let wf: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-waveform"))).expect("waveform drawn");
    let sample_len = h.state().waveform.as_ref().expect("waveform loaded").len.max(1) as f32;
    let loop_x = wf.left() + wf.width() * (zone(&h).loop_range.0 as f32 / sample_len);
    let at = egui::pos2(loop_x, wf.bottom() - 9.0);
    let loop_end_x = wf.left() + wf.width() * (zone(&h).loop_range.1 as f32 / sample_len);

    h.hover_at(egui::pos2(loop_end_x, wf.bottom() - 9.0));
    h.step();
    assert!(h.output().platform_output.cursor_image.is_some(), "a loop handle shows the green cursor");

    let before = zone(&h).loop_range.0;
    let play_before = zone(&h).play_range.0;
    drag(&mut h, at, at + egui::vec2(70.0, 0.0));
    assert!(zone(&h).loop_range.0 > before, "the loop start moved");
    assert_eq!(zone(&h).play_range.0, play_before, "the coincident S marker did not move");

    // The waveform's body is display-only, and S keeps the native cursor.
    let body = wf.center();
    drag(&mut h, body, body + egui::vec2(70.0, 0.0));
    assert_eq!(zone(&h).play_range.0, play_before, "the waveform body is not draggable");
    let play_at = egui::pos2(wf.left() + 1.0, wf.center().y);
    h.hover_at(play_at);
    h.step();
    assert!(h.output().platform_output.cursor_image.is_none(), "S keeps the native cursor");
}

#[test]
fn the_strip_loop_handle_shows_the_green_cursor_and_wins_over_s() {
    let (app, _tmp) = looped_app();
    let mut h = harness_of(app, false);
    layout::style(&h.ctx);
    h.state_mut().mixer = true;
    h.run_steps(5);
    let panels: Vec<(usize, egui::Rect)> = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-strip-panels"))).unwrap();
    let si = project_of(&h).groups[0].sounds[0]
        .slots
        .iter()
        .position(|x| x.module == "Sampler" && x.plugin.is_none())
        .expect("the sampler strip is shown");
    let r = panels.iter().find(|p| p.0 == si).unwrap().1;
    let body_top = r.top() + 26.0;
    let area = egui::Rect::from_min_max(egui::pos2(r.left() + 16.0, body_top + 36.0), egui::pos2(r.right() - 16.0, r.bottom() - 6.0));
    let wave_bottom = area.top() + (area.height() - 43.0);
    let sample_len = h.state().waveform.as_ref().expect("waveform loaded").len.max(1) as f32;
    let loop_x = area.left() + area.width() * (zone(&h).loop_range.0 as f32 / sample_len);
    let at = egui::pos2(loop_x, wave_bottom - 9.0);

    h.hover_at(at);
    h.step();
    assert!(h.output().platform_output.cursor_image.is_some(), "a loop handle shows the green cursor");

    let before = zone(&h).loop_range.0;
    let play_before = zone(&h).play_range.0;
    drag(&mut h, at, at + egui::vec2(70.0, 0.0));
    assert!(zone(&h).loop_range.0 > before, "the loop start moved in the strip");
    assert_eq!(zone(&h).play_range.0, play_before, "the coincident S marker did not move");
}

#[test]
fn sampling_edit_loops_win_over_the_s_flag() {
    let (app, _tmp) = looped_app();
    let mut h = harness_of(app, true);
    h.state_mut().sampling_open = true;
    h.state_mut().sampling.tab = 1;
    h.run_steps(4);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("wave drawn");
    // Put the loop start under the S flag, which is 10 px inside the wave.
    let frame = (10.0 / wave.width() as f64 * h.state().sampling.len().max(1) as f64).round();
    h.state_mut().arrange_act(layout::Act::SetParam(deckard_doc::Target::Zone(0, 0, 0), "loop_range/low", frame));
    h.run_steps(3);
    let at = egui::pos2(wave.left() + 10.0, wave.top() + 7.0);
    let before = zone(&h).loop_range.0;
    let play_before = zone(&h).play_range.0;
    drag(&mut h, at, egui::pos2(wave.left() + wave.width() * 0.3, at.y));
    assert!(zone(&h).loop_range.0 != before, "the loop start moved from the S flag");
    assert_eq!(zone(&h).play_range.0, play_before, "the sample start did not move");
}
