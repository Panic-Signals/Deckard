use super::*;

/// The divider above the chain area: dragged, the patterns and scenes take less or more
/// of the window and everything under them the rest; double-clicked, back as it was.
#[test]
fn the_song_divider_resizes_what_is_above_and_below_it() {
    let Some(mut h) = harness(false, false) else { return };
    h.run_steps(3);
    let top = |h: &Harness<'static, App>| h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("deckard-grid"))).expect("grid drawn");
    // (Where the divider is now, across the middle of the window.)
    let at = |h: &Harness<'static, App>| {
        h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new("deckard-song-divider"))).expect("divider drawn").center()
    };
    let grid0 = top(&h);
    assert_eq!(h.state().settings.song_panel_h, None, "the window's size decides");
    // Up: less above, and the editor grows by as much.
    let from = at(&h);
    drag(&mut h, from, from - egui::vec2(0.0, 100.0));
    assert_eq!(h.state().settings.song_panel_h, Some(243.0));
    assert!((at(&h).y - (from.y - 100.0)).abs() < 0.5, "it followed the pointer");
    assert!((top(&h).top() - (grid0.top() - 100.0)).abs() < 0.5, "{:?}", top(&h));
    assert!((top(&h).height() - (grid0.height() + 100.0)).abs() < 0.5, "{:?}", top(&h));
    assert_eq!(top(&h).bottom(), grid0.bottom(), "its foot stays");
    // As far up as it goes.
    let from = at(&h);
    drag(&mut h, from, Pos2::new(from.x, 0.0));
    assert_eq!(h.state().settings.song_panel_h, Some(147.0));
    if let Ok(dir) = std::env::var("DECKARD_SHOTS") {
        h.render().unwrap().save(Path::new(&dir).join("divider-up.png")).unwrap();
    }
    // As far down: the editor keeps its room.
    let from = at(&h);
    drag(&mut h, from, Pos2::new(from.x, 2000.0));
    let down = h.state().settings.song_panel_h.unwrap();
    assert!(down > 343.0, "{down}");
    assert!(top(&h).height() > 30.0, "{:?}", top(&h));
    if let Ok(dir) = std::env::var("DECKARD_SHOTS") {
        h.render().unwrap().save(Path::new(&dir).join("divider-down.png")).unwrap();
    }
    // Clicked without moving: stays. Double-clicked: as it was.
    let from = at(&h);
    click(&mut h, from);
    assert_eq!(h.state().settings.song_panel_h, Some(down));
    click(&mut h, from);
    assert_eq!(h.state().settings.song_panel_h, None);
    h.run_steps(2);
    assert_eq!(top(&h), grid0);
}

/// The Edit tab always shows the play range, the selection and the loop, in samples; a
/// sample comes up selected; a value can be typed to the sample.
#[test]
fn the_edit_tab_shows_and_types_its_ranges_in_samples() {
    let Some(mut h) = harness(false, true) else { return };
    (h.state_mut().group, h.state_mut().sound) = (0, 0);
    h.run_steps(3);
    let panel_top = 33.0 + 3.0 + 343.0 + 2.0 + 140.0 + 2.0;
    click(&mut h, Pos2::new(3.0 + 16.0, panel_top + 7.0 + 4.0 * 28.0 + 12.0));
    h.run_steps(3);
    let zone = |h: &Harness<'static, App>| project_of(h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].clone();
    let (lo, hi) = zone(&h).play_range;
    assert_eq!(h.state().sampling.selection, Some((lo as usize, hi as usize + 1)), "the play range");
    let at = |h: &Harness<'static, App>, group: &str, label: &str| -> egui::Rect {
        let id = egui::Id::new(("deckard-sample-field", group.to_string(), label.to_string()));
        h.ctx.data(|d| d.get_temp(id)).unwrap_or_else(|| panic!("{group} {label} shown"))
    };
    for (group, label) in [
        ("PLAY RANGE", "START"),
        ("PLAY RANGE", "END"),
        ("SELECTION RANGE", "START"),
        ("SELECTION RANGE", "END"),
        ("LOOP", "ACTIVE"),
        ("LOOP", "START"),
        ("LOOP", "END"),
        ("LOOP", "XFADE"),
    ] {
        at(&h, group, label);
    }
    let typed = |h: &mut Harness<'static, App>, r: egui::Rect, text: &str| {
        h.run_steps(40);
        let c = r.center();
        h.hover_at(c);
        h.step();
        for _ in 0..2 {
            for pressed in [true, false] {
                h.event(Event::PointerButton { pos: c, button: PointerButton::Primary, pressed, modifiers: Default::default() });
                h.step();
            }
        }
        h.run_steps(2);
        h.event(Event::Text(text.into()));
        h.step();
        h.event(Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() });
        h.run_steps(3);
    };
    // To the sample, however long the sample is.
    let r = at(&h, "PLAY RANGE", "START");
    typed(&mut h, r, "1237");
    assert_eq!(zone(&h).play_range.0, 1237);
    let r = at(&h, "LOOP", "END");
    typed(&mut h, r, "9011");
    assert_eq!(zone(&h).loop_range.1, 9011);
    let r = at(&h, "LOOP", "START");
    typed(&mut h, r, "1298");
    assert_eq!(zone(&h).loop_range.0, 1298);
    assert_eq!(zone(&h).play_range.0, 1237, "the start stays 61 samples before the loop");
    let r = at(&h, "LOOP", "XFADE");
    typed(&mut h, r, "500");
    assert_eq!(zone(&h).x_fade, 500);
    let r = at(&h, "SELECTION RANGE", "END");
    typed(&mut h, r, "5000");
    assert_eq!(h.state().sampling.selection.map(|s| s.1), Some(5001), "both ends in, as it reads");
    if let Ok(dir) = std::env::var("DECKARD_SHOTS") {
        h.render().unwrap().save(Path::new(&dir).join("sample-edit.png")).unwrap();
    }
    // Nothing selected: still there, and an end selects from the play range.
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("waveform drawn");
    click(&mut h, Pos2::new(wave.center().x, wave.center().y));
    assert_eq!(h.state().sampling.selection, None, "deselected");
    at(&h, "SELECTION RANGE", "START");
    let r = at(&h, "SELECTION RANGE", "END");
    typed(&mut h, r, "6000");
    assert_eq!(h.state().sampling.selection, Some((1237, 6001)));
}

/// A sampled sound opens on the zone it was saved focused on, not always the first.
#[test]
fn a_sound_opens_on_its_saved_zone() {
    let Some(mut h) = harness(false, false) else { return };
    let p = project_of(&h);
    let found = p.groups.iter().enumerate().find_map(|(g, x)| {
        x.sounds.iter().enumerate().find_map(|(s, y)| y.sampler.as_ref().filter(|z| z.focused_zone > 0).map(|z| (g, s, z.focused_zone)))
    });
    let Some((g, s, saved)) = found else {
        eprintln!("no sound saved on a later zone; skipping");
        return;
    };
    (h.state_mut().group, h.state_mut().sound) = (g, s);
    h.run_steps(3);
    assert_eq!(h.state().zone, saved);
    // Focused by hand, it stays while the sound is focused.
    h.state_mut().zone = 0;
    h.run_steps(3);
    assert_eq!(h.state().zone, 0);
}

/// EDIT's MUNGE bar: the tool opens it, the eighths switch off and on, CANCEL closes
/// it; a New Sampler's zone bar (with TAIL and MOTION) is drawn over it.
#[test]
fn the_munge_bar_opens_and_its_eighths_switch() {
    let Some(mut h) = harness(false, true) else { return };
    (h.state_mut().group, h.state_mut().sound) = (0, 0);
    h.run_steps(3);
    let panel_top = 33.0 + 3.0 + 343.0 + 2.0 + 140.0 + 2.0;
    click(&mut h, Pos2::new(3.0 + 16.0, panel_top + 7.0 + 4.0 * 28.0 + 12.0));
    h.run_steps(3);
    h.state_mut().convert_instrument(true);
    // (Converted, it is in Original, which has no MUNGE: Advanced has.)
    h.state_mut()
        .arrange_act(layout::Act::Sampling(layout::sampling::SamplingAct::Sampler(deckard_model::new_sampler::SamplerMode::Advanced)));
    h.state_mut().arrange_act(layout::Act::Sampling(layout::sampling::SamplingAct::Tab(1)));
    h.run_steps(3);
    let tool = |h: &Harness<'static, App>, id: &str| -> egui::Rect {
        h.ctx.data(|d| d.get_temp(egui::Id::new(("deckard-tool", id.to_string())))).expect("tool drawn")
    };
    let r = tool(&h, "MUNGE");
    click(&mut h, r.center());
    h.run_steps(2);
    assert!(h.state().sampling.munge.is_some(), "the bar is open");
    let r = tool(&h, "munge-3");
    click(&mut h, r.center());
    h.run_steps(2);
    assert_eq!(h.state().sampling.munge.unwrap().mutes, [false, false, true, false, false, false, false, false]);
    let r = tool(&h, "munge-3");
    click(&mut h, r.center());
    h.run_steps(2);
    assert!(!h.state().sampling.munge.unwrap().changes(), "and on again");
    let r = tool(&h, "munge-cancel");
    click(&mut h, r.center());
    h.run_steps(2);
    assert!(h.state().sampling.munge.is_none());
}

/// The sample's zooming scroll bar, as the Pattern Editor's: up zooms in round where
/// it was grabbed, along scrolls, an end moves with the other held, double-click shows
/// it all.
#[test]
fn zoom_bar_zooms_and_scrolls_the_sample() {
    let Some(mut h) = harness(false, true) else { return };
    (h.state_mut().group, h.state_mut().sound) = (0, 0);
    h.run_steps(3);
    let panel_top = 33.0 + 3.0 + 343.0 + 2.0 + 140.0 + 2.0;
    click(&mut h, Pos2::new(3.0 + 16.0, panel_top + 7.0 + 4.0 * 28.0 + 12.0));
    h.run_steps(3);
    assert!(h.state().sampling.sample.is_some(), "the kick's sample is shown");
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("waveform drawn");
    let bar_y = wave.bottom() + 1.0 + 8.0;
    let len = h.state().sampling.len() as f64;
    let window = |h: &Harness<'static, App>| {
        let (a, b) = h.state().sampling.view();
        (a / len, (b - a) / len)
    };
    assert_eq!(h.state().sampling.view, None, "all of it");
    // Up from the middle: zoomed in, still round the middle.
    let mid = Pos2::new(wave.center().x, bar_y);
    drag(&mut h, mid, mid - egui::vec2(0.0, 60.0));
    let (from, part) = window(&h);
    assert!(part < 0.6, "zoomed in: {part}");
    assert!((from + part / 2.0 - 0.5).abs() < 0.05, "round the middle: {from} {part}");
    // Along: scrolled right, as far in.
    let thumb = Pos2::new(wave.left() + ((from + part / 2.0) as f32) * wave.width(), bar_y);
    drag(&mut h, thumb, thumb + egui::vec2(40.0, 0.0));
    assert!(window(&h).0 > from, "scrolled");
    assert!((window(&h).1 - part).abs() < 1e-4, "as far in");
    // Its right end, in: the left stays.
    let (from, part) = window(&h);
    let end = Pos2::new(wave.left() + ((from + part) as f32) * wave.width() - 2.0, bar_y);
    drag(&mut h, end, end - egui::vec2(30.0, 0.0));
    assert!((window(&h).0 - from).abs() < 1e-4, "the left end held");
    assert!(window(&h).1 < part, "shorter");
    // Double-click: all of it again.
    let (from, part) = window(&h);
    let thumb = Pos2::new(wave.left() + ((from + part / 2.0) as f32) * wave.width(), bar_y);
    for _ in 0..2 {
        click(&mut h, thumb);
    }
    h.run_steps(2);
    assert_eq!(h.state().sampling.view, None, "reset");
    // Up and up: no further in than the waveform goes.
    drag(&mut h, mid, mid - egui::vec2(0.0, 900.0));
    let (a, b) = h.state().sampling.view();
    assert!(b - a >= 63.0 && b - a < len, "{a} {b}");
}

#[test]
fn small_screen_sampling_pane_scrolls_with_shift_and_side_swipe() {
    let mut app = App {
        settings: settings::Settings { small_screen_workarounds: true, ..Default::default() },
        model: "M3".into(),
        show_controller: true,
        follow: true,
        grid: PPQ / 4,
        prop_set: 1,
        ..Default::default()
    };
    app.new_project();
    let mut h = Harness::builder().with_size(egui::vec2(900.0, 400.0)).with_step_dt(1.0 / 60.0).build_ui_state(
        |ui, app: &mut App| {
            let project = app.doc.as_ref().unwrap().borrow().project().clone();
            let mut acts = Vec::new();
            layout::sampling::panel(
                ui,
                app,
                &project,
                egui::Rect::from_min_size(egui::pos2(20.0, 20.0), egui::vec2(500.0, 300.0)),
                &mut acts,
            );
        },
        app,
    );
    h.run_steps(3);
    h.hover_at(egui::pos2(250.0, 150.0));
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 48.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::SHIFT,
    });
    h.run_steps(2);
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(48.0, 0.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::default(),
    });
    h.run_steps(2);
}

#[test]
fn sampling_edit_and_slice() {
    let Some(mut h) = harness(false, true) else { return };
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    // Edited samples go next to the project: here, a temporary folder.
    h.state_mut().path = Some(dir.join("x.mxprj"));
    (h.state_mut().group, h.state_mut().sound) = (0, 0);
    h.run_steps(3);
    let panel_top = 33.0 + 3.0 + 343.0 + 2.0 + 140.0 + 2.0;
    // The strip's fifth button (after Erase, BUGS #17).
    click(&mut h, Pos2::new(3.0 + 16.0, panel_top + 7.0 + 4.0 * 28.0 + 12.0));
    assert!(h.state().sampling_open);
    h.run_steps(3);
    assert!(h.state().sampling.sample.is_some(), "the kick's sample is shown");
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("waveform drawn");
    // Select from 40 % to 70 % of the waveform (between the S and E markers).
    let (a, b) = (wave.left() + wave.width() * 0.4, wave.left() + wave.width() * 0.7);
    drag(&mut h, egui::pos2(a, wave.center().y), egui::pos2(b, wave.center().y));
    let sel = h.state().sampling.selection.expect("a selection");
    let len = h.state().sampling.len();
    assert!((sel.0 as f64 / len as f64 - 0.4).abs() < 0.02 && (sel.1 as f64 / len as f64 - 0.7).abs() < 0.02, "{sel:?} of {len}");
    // The S flag at the top of the start line: the pointer shows it can be dragged
    // (not over the plain waveform), and dragging it moves the start to 20 %.
    let cursor_at = |h: &mut Harness<'static, App>, p: Pos2| {
        h.hover_at(p);
        h.step();
        h.output().platform_output.cursor_icon
    };
    let lo = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].play_range.0;
    assert_eq!(lo, 0, "the kick plays from its start");
    let flag = egui::pos2(wave.left() + 10.0, wave.top() + 7.0);
    assert_eq!(cursor_at(&mut h, flag), egui::CursorIcon::ResizeHorizontal);
    assert_eq!(cursor_at(&mut h, egui::pos2(wave.left() + wave.width() * 0.5, wave.center().y)), egui::CursorIcon::Default);
    drag(&mut h, flag, egui::pos2(wave.left() + wave.width() * 0.2, wave.top() + 7.0));
    let lo = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].play_range.0 as f64;
    assert!((lo / len as f64 - 0.2).abs() < 0.02, "the start moved to {lo} of {len}");
    // What is between the markers is selected now, in place of what was.
    let sel = h.state().sampling.selection.expect("the play range selected");
    assert_eq!((sel.0, sel.1), (lo as usize, len), "{sel:?}");
    // NORM.
    let tool = |h: &Harness<'static, App>, id: &str| -> egui::Rect {
        h.ctx.data(|d| d.get_temp(egui::Id::new(("deckard-tool", id.to_string())))).expect("tool drawn")
    };
    let before = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].clone();
    let r = tool(&h, "NORM.");
    click(&mut h, r.center());
    let z = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].clone();
    assert!(z.sample.path.ends_with(" - 2.wav") && z.sample.path.starts_with(dir.to_str().unwrap()), "{}", z.sample.path);
    assert!(std::path::Path::new(&z.sample.path).exists());
    h.run_steps(3);
    let edited = h.state().sampling.sample.clone().unwrap();
    let peak = edited.frames[sel.0..sel.1].iter().fold(0f32, |m, f| m.max(f[0].abs()).max(f[1].abs()));
    assert!((peak - 1.0).abs() < 1e-3, "normalized: {peak}");
    h.state_mut().undo();
    h.run_steps(3);
    assert_eq!(project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones[0], before, "undo restores the original sample");
    // SLICE: Split into 8, APPLY.
    h.state_mut().arrange_act(layout::Act::Sampling(layout::sampling::SamplingAct::Tab(2)));
    h.run_steps(3);
    assert_eq!(h.state().sampling.slices.len(), 8);
    let r = tool(&h, "apply");
    click(&mut h, r.center());
    let zones = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones;
    assert_eq!(zones.len(), 8);
    assert_eq!(zones.iter().map(|z| z.root_key).collect::<Vec<_>>(), (60..68).collect::<Vec<_>>());
    assert!(zones.windows(2).all(|w| w[0].play_range.1 + 1 == w[1].play_range.0), "contiguous slices");
    assert_eq!(h.state().sampling.tab, 3, "then the Zone tab");
    h.run_steps(3);
    let grid: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-zone-grid"))).expect("zone map drawn");
    assert!(grid.width() > 100.0);
    // Back on SLICE, from another slice's zone: the slices applied show, not a new split.
    h.state_mut().zone = 5;
    h.run_steps(3);
    h.state_mut().arrange_act(layout::Act::Sampling(layout::sampling::SamplingAct::Tab(2)));
    h.run_steps(3);
    let starts: Vec<usize> = zones.iter().map(|z| z.play_range.0 as usize).collect();
    let got_starts: Vec<usize> = h.state().sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(got_starts, starts, "the slices it was cut at");
    assert_eq!(h.state().sampling.slice_mode, 3, "kept as set (Manual)");
    // Another slice's pad: they stay.
    h.state_mut().zone = 2;
    h.run_steps(3);
    let got_starts: Vec<usize> = h.state().sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(got_starts, starts);
    // One taken out and applied again: seven zones, leaving the deleted range empty.
    h.state_mut().sampling_call(deckard_lua_host::state::SamplingCall::RemoveSlice(3));
    let r = tool(&h, "apply");
    click(&mut h, r.center());
    let again = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones;
    assert_eq!(again.len(), 7);
    assert_eq!((again[0].play_range.0, again[6].play_range.1), (zones[0].play_range.0, zones[7].play_range.1));
    h.state_mut().sampling_act(layout::sampling::SamplingAct::Tab(2));
    h.run_steps(3);
    let slices = &h.state().sampling.slices;
    assert_eq!(slices[2].end, zones[2].play_range.1 as usize + 1);
    assert_eq!(slices[3].start, zones[4].play_range.0 as usize);
}

/// SLICE in the software: CUE and Enter catch a slice where the sample plays, RE-ROLL
/// picks again, a right-click keeps a slice or key shifts it.
#[test]
fn slice_cue_reroll_and_the_slice_menu() {
    use layout::sampling::SamplingAct as S;
    let (app, _tmp) = crate::surface_sampling_tests::app();
    let mut h = harness_of(app, false);
    let act = |h: &mut Harness<'static, App>, a: S| {
        h.state_mut().arrange_act(layout::Act::Sampling(a));
        h.run_steps(3);
    };
    let tool = |h: &Harness<'static, App>, id: &str| -> Option<egui::Rect> {
        h.ctx.data(|d| d.get_temp(egui::Id::new(("deckard-tool", id.to_string()))))
    };
    let check_toolbar_spacing = |h: &Harness<'static, App>, random: bool| {
        let mut row = vec!["slice", "remove", "clear", "cue"];
        if random {
            row.push("reroll");
        }
        let mut boxes: Vec<_> = row.into_iter().map(|id| tool(h, id).unwrap()).collect();
        boxes.push(tool(h, "export").unwrap());
        boxes.push(h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-slice-dropout-zone"))).unwrap());
        let drag = h.output().shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.rect.size() == egui::vec2(38.0, 40.0) && r.rect.top() == boxes[0].top() => Some(r.rect),
            _ => None,
        });
        let drag = drag.expect("DRAG drawn");
        let mode: egui::Rect = h
            .ctx
            .data(|d| d.get_temp(egui::Id::new(("deckard-sample-field".to_string(), "SLICE".to_string(), "MODE".to_string()))))
            .unwrap();
        assert!(
            h.output()
                .shapes
                .iter()
                .any(|s| { matches!(&s.shape, egui::Shape::Rect(r) if r.rect.contains_rect(mode) && r.rect.left() == boxes[1].left()) }),
            "REMOVE aligns with the outer SLICE mode box"
        );
        let gap = boxes[1].left() - boxes[0].right();
        assert!(gap > 0.0);
        for pair in boxes.windows(2) {
            assert!((pair[1].left() - pair[0].right() - gap).abs() < 0.01, "uneven gap between {pair:?}");
        }
        let apply = tool(h, "apply").unwrap();
        assert!(apply.left() >= boxes.last().unwrap().right() + gap - 0.01, "APPLY does not overlap FILE DROP");
        assert!((drag.left() - apply.right() - gap).abs() < 0.01, "APPLY and DRAG keep the toolbar gap");
        let panel: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("sampling-panel-rect"))).unwrap();
        assert!((panel.right() - drag.right() - 6.0).abs() < 0.01, "DRAG is anchored to the right edge");
    };
    act(&mut h, S::Tab(2));
    act(&mut h, S::SliceMode(3));
    check_toolbar_spacing(&h, false);
    act(&mut h, S::ClearSlices);
    // Nothing plays: CUE does nothing.
    let cue = tool(&h, "cue").expect("CUE drawn");
    click(&mut h, cue.center());
    assert!(h.state().sampling.slices.is_empty());
    // A slice's pad plays it from 20 000 on (held there: it starts in a while).
    let soon = std::time::Instant::now() + std::time::Duration::from_secs(600);
    h.state_mut().prehear_from = Some((soon, 20_000, 44_100));
    h.run_steps(2);
    assert_eq!(h.state().sampling.playhead, Some(20_000));
    click(&mut h, cue.center());
    let starts: Vec<usize> = h.state().sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 20_000]);
    h.state_mut().prehear_from = Some((soon, 30_000, 44_100));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    let starts: Vec<usize> = h.state().sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 20_000, 30_000], "Enter catches one too");
    h.state_mut().prehear_from = None;
    h.run_steps(2);
    // Random: RE-ROLL moves its picks on; Manual has no such button.
    assert!(tool(&h, "reroll").is_none());
    act(&mut h, S::SliceMode(5));
    check_toolbar_spacing(&h, true);
    let reroll = tool(&h, "reroll").expect("RE-ROLL drawn");
    click(&mut h, reroll.center());
    assert_eq!(h.state().sampling.seed, 1);
    // Right-click in a slice: kept, then not; and key shifted.
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("waveform drawn");
    h.state_mut().sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 11_025, 22_050], 44_100);
    h.run_steps(2);
    let in_second = egui::pos2(wave.left() + wave.width() * 0.4, wave.center().y);
    right_click(&mut h, in_second);
    h.get_by_label("Keep slice").click();
    h.run_steps(3);
    assert_eq!(h.state().sampling.kept, [11_025]);
    right_click(&mut h, in_second);
    h.get_by_label("Don't keep slice").click();
    h.run_steps(3);
    assert!(h.state().sampling.kept.is_empty());
    right_click(&mut h, in_second);
    h.get_by_label("Key Shift to new sound").click();
    h.run_steps(3);
    let p = project_of(&h);
    let made = p.groups[h.state().group].sounds.iter().find(|x| x.name.ends_with(" keys")).expect("the slice on a new sound");
    assert_eq!(made.sampler.as_ref().unwrap().zones[0].play_range, (11_025, 22_049));
    let starts: Vec<usize> = h.state().sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 11_025, 22_050], "a right-click adds no slice");
}

#[test]
fn slice_tools_toggle_and_hover_focus_survives_leaving_the_waveform() {
    use layout::sampling::{SamplingAct as S, contiguous_slices};
    let (mut app, _tmp) = crate::surface_sampling_tests::app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.sampling.slices = contiguous_slices(&[0, 11_025, 22_050, 33_075], 44_100);
    let mut h = harness_of(app, false);
    h.run_steps(3);
    let tool = |h: &Harness<'static, App>, id: &str| -> Pos2 {
        let r: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new(("deckard-tool", id.to_string())))).expect("tool drawn");
        r.center()
    };
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("waveform drawn");
    let inside = |fraction| egui::pos2(wave.left() + wave.width() * fraction, wave.center().y);
    let slice = tool(&h, "slice");
    let remove = tool(&h, "remove");
    h.hover_at(inside(0.375));
    h.run_steps(2);
    assert_eq!(h.state().sampling.focused_slice, Some(11_025));
    click(&mut h, slice);
    assert!(!h.state().sampling.slice_tool && !h.state().sampling.remove_tool);
    assert_eq!(h.state().sampling.focused_slice, Some(11_025));
    click(&mut h, inside(0.375));
    assert_eq!(h.state().sampling.slices.len(), 4);
    if let Some((_, start, end)) = h.state().prehear_from {
        assert_eq!((start, end), (11_025, 22_050));
    }
    click(&mut h, remove);
    assert!(h.state().sampling.remove_tool);
    click(&mut h, slice);
    assert!(h.state().sampling.slice_tool && !h.state().sampling.remove_tool);
    click(&mut h, remove);
    assert!(h.state().sampling.remove_tool && !h.state().sampling.slice_tool);
    click(&mut h, remove);
    assert!(!h.state().sampling.remove_tool && !h.state().sampling.slice_tool);
    click(&mut h, remove);
    click(&mut h, inside(0.375));
    assert_eq!(h.state().sampling.slices.len(), 3);
    click(&mut h, inside(0.375));
    assert_eq!(h.state().sampling.slices.len(), 4);
    click(&mut h, inside(0.375));
    click(&mut h, inside(0.625));
    assert_eq!(h.state().sampling.empty_slices, contiguous_slices(&[11_025], 33_075));
    assert_eq!(h.state().sampling.slices[0].end, 11_025);
    h.hover_at(inside(0.875));
    h.run_steps(2);
    h.hover_at(remove);
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    assert_eq!(h.state().sampling.slices, contiguous_slices(&[0], 11_025));
    h.state_mut().sampling_act(S::SliceMode(0));
    h.run_steps(2);
    let count = h.state().sampling.slices.len();
    click(&mut h, slice);
    click(&mut h, inside(0.31));
    assert_eq!(h.state().sampling.slices.len(), count + 1);
    assert_eq!(h.state().sampling.slice_mode, 0);
}

#[test]
fn overlapping_slice_marker_drag_keeps_its_focus() {
    use layout::sampling::{SamplingAct as S, SliceMark};
    let (mut app, _tmp) = crate::surface_sampling_tests::app();
    app.sampling_act(S::Tab(2));
    app.sampling.slices = vec![SliceMark { start: 0, end: 22_050 }, SliceMark { start: 11_025, end: 44_100 }];
    let mut h = harness_of(app, false);
    h.run_steps(3);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).unwrap();
    let x = |fraction| wave.left() + wave.width() * fraction;
    h.hover_at(egui::pos2(x(0.4), wave.center().y));
    h.run_steps(2);
    assert_eq!(h.state().sampling.focused_slice, Some(11_025), "latest start wins even when its slice is longer");
    h.hover_at(egui::pos2(x(0.1), wave.center().y));
    h.run_steps(2);
    drag(&mut h, egui::pos2(x(0.5) - 6.0, wave.bottom() - 7.0), egui::pos2(x(0.75), wave.bottom() - 7.0));
    h.run_steps(2);
    assert_eq!(h.state().sampling.focused_slice, Some(0));
    assert!(h.state().sampling.slices[0].end > 30_000);
    assert_eq!(h.state().sampling.slices[1], SliceMark { start: 11_025, end: 44_100 });
}

#[test]
fn shared_slice_divider_drag_keeps_focus_on_the_side_it_was_grabbed_from() {
    use layout::sampling::{SamplingAct as S, contiguous_slices};
    let (mut app, _tmp) = crate::surface_sampling_tests::app();
    app.sampling_act(S::Tab(2));
    app.sampling.slices = contiguous_slices(&[0, 22_050], 44_100);
    let mut h = harness_of(app, false);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).unwrap();
    let y = wave.center().y;
    let divider = wave.center().x;
    h.hover_at(egui::pos2(divider - 20.0, y));
    h.run_steps(2);
    // Grab slightly to the right of the line, still inside its hit area.
    let from = egui::pos2(divider + 2.0, y);
    let to = egui::pos2(divider + 50.0, y);
    h.hover_at(from);
    h.step();
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() };
    h.event(button(from, true));
    h.step();
    h.event(Event::PointerMoved(to));
    h.run_steps(2);
    assert_eq!(h.state().sampling.focused_slice, Some(0));
    let slices = &h.state().sampling.slices;
    assert!(slices[0].end > 22_050);
    assert_eq!(slices[0].end, slices[1].start, "the divider still moves both edges");
    h.event(button(to, false));
    h.run_steps(3);
    assert_eq!(h.state().sampling.focused_slice, Some(0));

    h.hover_at(egui::pos2(to.x + 20.0, y));
    h.run_steps(2);
    drag(&mut h, to, egui::pos2(divider - 50.0, y));
    let slices = &h.state().sampling.slices;
    assert!(slices[1].start < 22_050);
    assert_eq!(slices[0].end, slices[1].start);
    assert_eq!(h.state().sampling.focused_slice, Some(slices[1].start));
}

#[test]
fn remove_tool_merges_start_and_end_dividers_but_toggles_slice_bodies() {
    use layout::sampling::{SamplingAct as S, SliceMark};

    let (mut app, _tmp) = crate::surface_sampling_tests::app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::RemoveTool(true));
    let original = vec![SliceMark::new(0, 11_025), SliceMark::new(13_230, 26_460), SliceMark::new(28_665, 44_100)];
    app.sampling.slices = original.clone();
    let mut h = harness_of(app, false);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).unwrap();
    let at = |fraction| egui::pos2(wave.left() + wave.width() * fraction, wave.center().y);

    click(&mut h, at(0.3)); // Start of the middle slice: merge into the first.
    assert_eq!(h.state().sampling.slices, [SliceMark::new(0, 26_460), original[2]]);
    assert!(h.state().sampling.empty_slices.is_empty());
    assert!(h.state_mut().undo_slice_edit());
    assert_eq!(h.state().sampling.slices, original);
    assert!(h.state_mut().redo_slice_edit());
    assert_eq!(h.state().sampling.slices, [SliceMark::new(0, 26_460), original[2]]);
    assert!(h.state_mut().undo_slice_edit());

    click(&mut h, at(0.6)); // End of the middle slice: merge the last into it.
    assert_eq!(h.state().sampling.slices, [original[0], SliceMark::new(13_230, 44_100)]);
    assert!(h.state_mut().undo_slice_edit());

    click(&mut h, at(0.45)); // Body: disable, and keep the gap restorable.
    assert_eq!(h.state().sampling.slices, [original[0], original[2]]);
    assert_eq!(h.state().sampling.empty_slices, [original[1]]);
    click(&mut h, at(0.25)); // Don't merge through a deliberately disabled slice.
    assert_eq!(h.state().sampling.slices, [original[0], original[2]]);
    click(&mut h, at(0.45));
    assert_eq!(h.state().sampling.slices, original);

    h.state_mut().sampling.slices[0].end = original[1].start;
    click(&mut h, at(0.3)); // Shared divider: a single merge.
    assert_eq!(h.state().sampling.slices, [SliceMark::new(0, 26_460), original[2]]);
}

#[test]
fn space_and_sampling_stop_clear_slice_prehear() {
    use layout::sampling::SamplingAct as S;
    let (mut app, _tmp) = crate::surface_sampling_tests::app();
    app.sampling_act(S::Tab(2));
    let mut h = harness_of(app, false);
    h.run_steps(3);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).unwrap();
    click(&mut h, wave.center());
    h.state_mut().prehear_from = Some((std::time::Instant::now(), 0, 44_100));
    h.key_press(egui::Key::Space);
    h.run_steps(2);
    assert!(h.state().prehear_from.is_none());
    assert!(h.state().playing.is_none());
    h.state_mut().prehear_from = Some((std::time::Instant::now(), 0, 44_100));
    h.state_mut().sampling_act(S::Audition(60));
    assert!(h.state().prehear_from.is_none() && h.state().sampling.playhead.is_none());
    h.state_mut().prehear_from = Some((std::time::Instant::now(), 0, 44_100));
    h.state_mut().surface_act(deckard_surface::Action::Stop);
    assert!(h.state().prehear_from.is_none() && h.state().sampling.playhead.is_none());
}

#[test]
fn slice_placement_at_high_zoom_uses_sample_frames_and_zero_x() {
    use deckard_engine::sample::Sample;
    use layout::sampling::SamplingAct as S;

    let mut frames = vec![[0.5; 2]; 44_100];
    frames[10_030..].fill([-0.5; 2]);
    let (mut app, _tmp) = crate::surface_sampling_tests::app_with(Sample { rate: 44_100, frames });
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.sampling.view = Some((10_000.0, 10_064.0));
    let mut h = harness_of(app, false);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).unwrap();
    let raw = egui::pos2(wave.left() + wave.width() * 27.0 / 64.0, wave.center().y);
    click(&mut h, raw);
    assert_eq!(h.state().sampling.slices[1].start, 10_027);
    assert!(h.state_mut().undo_slice_edit());
    let zx: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new(("deckard-tool", "zero-x".to_string())))).unwrap();
    click(&mut h, zx.center());
    assert!(h.state().sampling.zero_x);
    click(&mut h, raw);
    assert_eq!(h.state().sampling.slices[1].start, 10_030);
}

/// With several notes selected, resizing one resizes all, and dragging one
/// velocity or probability bar changes all of them by as much.
#[test]
fn edits_apply_to_the_whole_selection() {
    let Some(mut h) = harness(false, true) else { return };
    let (g, pi) = (h.state().group, h.state().pattern);
    let start = project_of(&h).groups[g].patterns[pi].start;
    // Two notes of the focused sound, on the 16th grid.
    let sound = h.state().sound;
    let a = Note {
        ratchet: Default::default(),
        expr: None,
        sound,
        position: start + 960,
        length: 240,
        pitch: 60,
        velocity: 100,
        probability: 100,
    };
    let b = Note {
        ratchet: Default::default(),
        expr: None,
        sound,
        position: start + 2880,
        length: 240,
        pitch: 60,
        velocity: 80,
        probability: 100,
    };
    let existing: Vec<Note> = notes_of(&h).into_iter().filter(|n| n.sound == sound).collect();
    h.state().doc.as_ref().unwrap().borrow_mut().edit_notes("setup", g, pi, &existing, &[a, b]).unwrap();
    h.state_mut().selected = vec![a, b];
    h.run_steps(2);

    // Resize: drag a's right edge one beat right.
    let row = sound;
    let (from, to) = (grid_pos(&h, row, 960 + 240) - egui::vec2(2.0, 0.0), grid_pos(&h, row, 960 + 240 + 960) - egui::vec2(2.0, 0.0));
    drag(&mut h, from, to);
    let lens: Vec<i64> = notes_of(&h).iter().filter(|n| n.sound == sound).map(|n| n.length).collect();
    assert_eq!(lens, [1200, 1200], "both notes resized");
    assert_eq!(h.state().selected.len(), 2, "still selected");

    // Velocity: drag a's bar down by about 30 (relative: b goes down as much).
    let (bottom, lane_h) = lane(&h);
    let (vel_bottom, prob_bottom) = (bottom, bottom);
    let x = grid_pos(&h, 0, 960).x + 1.5;
    let y = |bottom: f32, v: f32, max: f32| bottom - lane_h * v / max;
    drag(&mut h, Pos2::new(x, y(vel_bottom, 100.0, 127.0)), Pos2::new(x, y(vel_bottom, 70.0, 127.0)));
    let vels: Vec<i64> = notes_of(&h).iter().filter(|n| n.sound == sound).map(|n| n.velocity).collect();
    assert!((60..=80).contains(&vels[0]), "{vels:?}");
    assert_eq!(vels[0] - vels[1], 20, "relative change keeps the difference: {vels:?}");

    // Probability: drag a's bar from 100 to about 50; b follows.
    pick_lane(&mut h, layout::Lane::Probability);
    drag(&mut h, Pos2::new(x, y(prob_bottom, 100.0, 100.0)), Pos2::new(x, y(prob_bottom, 50.0, 100.0)));
    let probs: Vec<i64> = notes_of(&h).iter().filter(|n| n.sound == sound).map(|n| n.probability).collect();
    assert!((40..=60).contains(&probs[0]) && probs[0] == probs[1], "{probs:?}");
}

/// Moving the play range's start or end selects what is between them: by its marker on
/// the waveform, or by any other way of setting it.
#[test]
fn the_selection_follows_the_play_range() {
    let Some(mut h) = harness(false, true) else { return };
    (h.state_mut().group, h.state_mut().sound) = (0, 0);
    h.run_steps(3);
    let panel_top = 33.0 + 3.0 + 343.0 + 2.0 + 140.0 + 2.0;
    click(&mut h, Pos2::new(3.0 + 16.0, panel_top + 7.0 + 4.0 * 28.0 + 12.0));
    h.run_steps(3);
    let play = |h: &Harness<'static, App>| project_of(h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].play_range;
    let between = |h: &Harness<'static, App>| {
        let (lo, hi) = play(h);
        Some((lo as usize, hi as usize + 1))
    };
    let zone = deckard_doc::Target::Zone(0, 0, 0);
    let len = h.state().sampling.len() as f64;
    // Set (a field, a knob of the controller): the selection is the new range.
    layout::apply_acts(h.state_mut(), vec![layout::Act::SetParam(zone, "play_range/low", (len * 0.25).round())]);
    layout::apply_acts(h.state_mut(), vec![layout::Act::SetParam(zone, "play_range/high", (len * 0.75).round())]);
    h.run_steps(2);
    assert_eq!(play(&h), ((len * 0.25).round() as i64, (len * 0.75).round() as i64));
    assert_eq!(h.state().sampling.selection, between(&h), "what is outside is no longer selected");
    // A selection made by hand gives way when a marker is dragged.
    layout::apply_acts(h.state_mut(), vec![layout::Act::Sampling(layout::sampling::SamplingAct::View(None))]);
    layout::apply_acts(h.state_mut(), vec![layout::Act::Sampling(layout::sampling::SamplingAct::Select(Some((0, 10))))]);
    h.run_steps(2);
    let wave: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-sample-wave"))).expect("waveform drawn");
    let x = |f: f64| wave.left() + (f / len) as f32 * wave.width();
    let before = play(&h);
    let from = Pos2::new(x(before.1 as f64 + 1.0), wave.center().y);
    drag(&mut h, from, from + egui::vec2(-60.0, 0.0));
    assert!(play(&h).1 < before.1, "the end moved: {:?}", play(&h));
    assert_eq!(play(&h).0, before.0);
    assert_eq!(h.state().sampling.selection, between(&h));
    assert!(!h.state().sampling.selected, "the play range, not a selection of its own");
}

/// EDIT ▸ STRETCH shows APPLY / CANCEL / HEAR, drags TUNE at 0.1 st per step, and HEAR
/// audits without mutating the zone.
#[test]
fn stretch_bar_has_hear_button_and_responsive_tune_drag() {
    let tmp = tempfile::tempdir().unwrap();
    let wav = tmp.path().join("tone.wav");
    let mut tone = vec![[0.0f32; 2]; 22_050];
    for (i, f) in tone.iter_mut().enumerate() {
        let v = (i as f32 * 440.0 * std::f32::consts::TAU / 44_100.0).sin() * 0.5;
        *f = [v, v];
    }
    deckard_engine::edit::write_wav(&wav, &deckard_engine::sample::Sample { rate: 44_100, frames: tone }).unwrap();

    let mut app = App::default();
    app.new_project();
    app.path = Some(tmp.path().join("x.mxprj"));
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        d.sampler_only(0, 0).unwrap();
        let spec = crate::new_zone(&wav, 22_050, deckard_doc::ZoneFrom::Template);
        d.set_zones(0, 0, &[spec], "Load").unwrap();
    }
    app.update_sampling();
    app.sampling_act(layout::sampling::SamplingAct::Open(true));
    app.sampling_act(layout::sampling::SamplingAct::Tab(1));
    app.sampling_act(layout::sampling::SamplingAct::StretchOpen(true));

    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    layout::style(&h.ctx);
    h.run_steps(3);

    for id in ["stretch-apply", "stretch-cancel", "stretch-hear"] {
        let r = h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("deckard-tool", id.to_string()))));
        assert!(r.is_some(), "{id} button rendered");
    }

    let tune_rect = h
        .ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("deckard-sample-field", "STRETCH".to_string(), "TUNE".to_string()))))
        .expect("STRETCH TUNE field rendered");
    let c = tune_rect.center();
    // Drag upward 24 px across steps (~0.5 st at 0.1 st per 4 px step).
    h.hover_at(c);
    h.step();
    h.event(Event::PointerButton { pos: c, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(c + egui::vec2(0.0, -4.0 * k as f32)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: c + egui::vec2(0.0, -24.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(2);
    let tune = h.state().sampling.stretch.expect("stretch still open").tune;
    assert!(tune >= 0.45 && tune <= 0.65, "coarse TUNE drag moves ~0.1 st/step (got {tune})");

    let hear_rect =
        h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("deckard-tool", "stretch-hear".to_string())))).expect("HEAR rect");
    let before = project_of(&h).groups[0].sounds[0].sampler.clone().unwrap().zones[0].sample.path.clone();
    click(&mut h, hear_rect.center());
    assert!(h.state().status.contains("STRETCH: playing it"), "{}", h.state().status);
    assert!(h.state().sampling.stretch.is_some(), "HEAR leaves the bar open");
    assert_eq!(project_of(&h).groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].sample.path, before);
}

/// Sampling ▸ ZONE ▸ TUNE drags at 0.10 st per step (matching EDIT ▸ STRETCH and BPM fields).
#[test]
fn zone_tune_drags_at_tenths_of_a_semitone() {
    let tmp = tempfile::tempdir().unwrap();
    let wav = tmp.path().join("tone.wav");
    deckard_engine::edit::write_wav(&wav, &deckard_engine::sample::Sample { rate: 44_100, frames: vec![[0.25; 2]; 4410] }).unwrap();

    let mut app = App::default();
    app.new_project();
    app.path = Some(tmp.path().join("x.mxprj"));
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        d.sampler_only(0, 0).unwrap();
        let spec = crate::new_zone(&wav, 4410, deckard_doc::ZoneFrom::Template);
        d.set_zones(0, 0, &[spec], "Load").unwrap();
    }
    app.update_sampling();
    app.sampling_act(layout::sampling::SamplingAct::Open(true));
    app.sampling_act(layout::sampling::SamplingAct::Tab(3));

    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    layout::style(&h.ctx);
    h.run_steps(3);

    let r = h
        .ctx
        .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("deckard-sample-field", "TUNE / MIX".to_string(), "TUNE".to_string()))))
        .expect("ZONE TUNE field rendered");
    let c = r.center();
    h.hover_at(c);
    h.step();
    h.event(Event::PointerButton { pos: c, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for k in 1..=6 {
        h.event(Event::PointerMoved(c + egui::vec2(0.0, -4.0 * k as f32)));
        h.step();
    }
    h.event(Event::PointerButton {
        pos: c + egui::vec2(0.0, -24.0),
        button: PointerButton::Primary,
        pressed: false,
        modifiers: Default::default(),
    });
    h.run_steps(2);
    let tune = project_of(&h).groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].tune;
    assert!(tune >= 0.45 && tune <= 0.65, "ZONE TUNE drag moves ~0.1 st/step (got {tune})");
}

#[test]
fn slice_undo_survives_same_sound_zone_churn_and_reload() {
    use crate::layout::sampling::{SamplingState, contiguous_slices};
    use deckard_engine::sample::Sample;
    use std::sync::Arc;

    let sample = |n: usize| Arc::new(Sample { rate: 48_000, frames: vec![[0.0; 2]; n] });
    let key = |z: usize| (0, 0, z, "a.wav".to_string());
    let mut st = SamplingState::default();
    st.set_sample(key(0), sample(1000));
    st.slices = contiguous_slices(&[0, 500], 1000);
    st.push_slice_undo();
    st.slices = contiguous_slices(&[0, 250, 500], 1000);
    st.clear_sample();
    st.set_sample(key(0), sample(1000));
    assert!(st.undo_slices());
    assert_eq!(st.slices.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), vec![(0, 500), (500, 1000)]);

    st.slices = contiguous_slices(&[0, 250, 500], 1000);
    st.push_slice_undo();
    st.slices = contiguous_slices(&[0, 100, 250, 500], 1000);
    st.set_sample(key(1), sample(1000));
    assert!(st.undo_slices());
    assert_eq!(st.slices.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), vec![(0, 250), (250, 500), (500, 1000)]);
}

#[test]
fn slice_undo_survives_take_zone_key_churn() {
    use crate::layout::sampling::{SamplingState, contiguous_slices};
    use deckard_engine::sample::Sample;
    use std::sync::Arc;

    let sample = |n: usize| Arc::new(Sample { rate: 48_000, frames: vec![[0.0; 2]; n] });
    let mut st = SamplingState::default();
    let zone_key = (0, 0, 0, "a.wav".to_string());
    let take_key = (0, 0, usize::MAX, "take.wav".to_string());
    st.set_sample(zone_key.clone(), sample(1000));
    st.slices = contiguous_slices(&[0, 500], 1000);
    st.push_slice_undo();
    st.slices = contiguous_slices(&[0, 250, 500], 1000);

    // Simulate take/zone focus churn: keep edits and undo.
    st.set_sample(take_key, sample(1000));
    st.set_sample(zone_key, sample(1000));

    assert_eq!(st.slices.iter().map(|s| (s.start, s.end)).collect::<Vec<_>>(), vec![(0, 250), (250, 500), (500, 1000)]);
    assert!(st.undo_slices());
}
