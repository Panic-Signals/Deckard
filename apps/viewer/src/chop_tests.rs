//! Chopping by playing: slices caught at the playhead, Random and its kept slices,
//! Split from the playhead, Key Shift.

use crate::layout::sampling::SamplingAct as S;
use crate::surface_sampling_tests::{app, app_with};
use deckard_engine::sample::Sample;
use deckard_model::new_sampler::{PlayMode, ZoneMeta};

const RATE: u32 = 44_100;

/// Eight seconds with a burst of noise every half second from a quarter in: sixteen hits.
fn hits() -> Sample {
    let mut frames = vec![[0f32; 2]; 8 * RATE as usize];
    let mut seed = 1u32;
    for k in 0..16 {
        for i in 0..4000 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let v = ((seed >> 8) as f32 / (1u32 << 23) as f32 - 1.0) * 0.6 * (-(i as f32) / 800.0).exp();
            frames[RATE as usize / 4 + k * RATE as usize / 2 + i] = [v; 2];
        }
    }
    Sample { rate: RATE, frames }
}

#[test]
fn catching_drops_a_slice_at_the_playhead_in_manual_mode() {
    let (mut app, _tmp) = app();
    app.sampling_act(S::SliceMode(3));
    let starts = |a: &crate::App| a.sampling.slices.iter().map(|s| s.start).collect::<Vec<_>>();
    assert_eq!(starts(&app), [0], "Manual keeps the range start");
    app.sampling_act(S::Catch(false));
    assert_eq!(starts(&app), [0], "nothing plays: nothing caught");
    app.sampling.playhead = Some(20_000);
    app.sampling_act(S::Catch(false));
    assert_eq!(starts(&app), [0, 20_000], "a sample with no tempo: where it plays");
    app.sampling_act(S::Catch(true));
    assert_eq!(starts(&app), [0, 20_000], "there already");
    app.sampling.playhead = Some(9_000);
    app.sampling_act(S::Catch(true));
    assert_eq!(starts(&app), [0, 9_000, 20_000], "in order");
    // Any other mode: a pad drops nothing.
    app.sampling_act(S::SliceMode(0));
    let split = starts(&app);
    app.sampling.playhead = None;
    app.sampling_act(S::SliceMode(0));
    app.sampling.playhead = Some(30_000);
    app.sampling_act(S::Catch(false));
    assert!(!starts(&app).contains(&30_000));
    assert_eq!(split.len(), app.sampling.slices.len());
}

fn qwerty_event(app: &mut crate::App, key: eframe::egui::Key, pressed: bool, repeat: bool, focus: Option<eframe::egui::Id>) {
    qwerty_event_with_modifiers(app, key, pressed, repeat, focus, Default::default());
}

fn qwerty_event_with_modifiers(
    app: &mut crate::App,
    key: eframe::egui::Key,
    pressed: bool,
    repeat: bool,
    focus: Option<eframe::egui::Id>,
    modifiers: eframe::egui::Modifiers,
) -> bool {
    use eframe::egui::{Context, Event, RawInput};
    let ctx = Context::default();
    let input = |pressed| RawInput {
        events: vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }],
        ..Default::default()
    };
    if repeat {
        // egui detects repeat from keys held across passes.
        ctx.begin_pass(input(true));
        ctx.end_pass().textures_delta.clear();
    }
    ctx.begin_pass(input(pressed));
    if let Some(id) = focus {
        ctx.memory_mut(|m| m.request_focus(id));
    }
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new("slice-wave-focus"), eframe::egui::Id::new("wave")));
    app.keyboard_keys(&ctx);
    let consumed = ctx.input(|i| i.events.is_empty());
    ctx.end_pass().textures_delta.clear();
    consumed
}

#[test]
fn qwerty_manual_slicing_adds_only_the_next_slice_without_restarting_playback() {
    use eframe::egui::{Id, Key};
    let mut frames = vec![[0.5; 2]; RATE as usize];
    frames[20_002..].fill([-0.5; 2]);
    let (mut app, _tmp) = app_with(Sample { rate: RATE, frames });
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    let starts = |app: &crate::App| app.sampling.slices.iter().map(|s| s.start).collect::<Vec<_>>();
    let press = |app: &mut crate::App, key| qwerty_event(app, key, true, false, Some(Id::new("wave")));

    app.sampling.playhead = Some(10_000);
    press(&mut app, Key::W);
    assert_eq!(starts(&app), [0], "computer keyboard off");
    app.keys.on = true;
    app.sampling.playhead = None;
    press(&mut app, Key::W);
    assert_eq!(starts(&app), [0], "nothing playing");

    let playback = Some((std::time::Instant::now(), 0, RATE as usize));
    app.prehear_from = playback;
    app.sampling.playhead = Some(10_000);
    press(&mut app, Key::S);
    qwerty_event(&mut app, Key::W, true, false, Some(Id::new("text field")));
    assert_eq!(starts(&app), [0], "skipped key and focused field do not chop");
    press(&mut app, Key::W);
    assert_eq!(starts(&app), [0, 10_000]);
    app.sampling.playhead = Some(20_000);
    qwerty_event(&mut app, Key::S, true, true, Some(Id::new("wave")));
    qwerty_event(&mut app, Key::W, false, false, Some(Id::new("wave")));
    assert_eq!(starts(&app), [0, 10_000], "repeat and release do not chop");
    app.sampling_act(S::ZeroX(true));
    press(&mut app, Key::S);
    assert_eq!(starts(&app), [0, 10_000, 20_002]);
    assert_eq!(app.prehear_from, playback);
    assert!(app.keys.held.is_empty(), "slice keys never start MIDI notes");
    assert!(app.undo_slice_edit());
    assert_eq!(starts(&app), [0, 10_000]);
    assert!(app.redo_slice_edit());
    assert_eq!(starts(&app), [0, 10_000, 20_002]);

    app.sampling_act(S::Tab(1));
    app.output = Some(Err("no audio device needed for this test".into()));
    qwerty_event(&mut app, Key::E, true, false, None);
    assert_eq!(app.keys.held, [(Key::E, 63)], "the Edit tab keeps normal MIDI key handling");
    qwerty_event(&mut app, Key::E, false, false, None);
    assert!(app.keys.held.is_empty());
    assert_eq!(starts(&app), [0, 10_000, 20_002]);
}

#[test]
fn qwerty_manual_slicing_auditions_assigned_keys() {
    use eframe::egui::Key;
    let (mut app, _tmp) = app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.keys.on = true;
    app.sampling_act(S::ClearSlices);
    qwerty_event(&mut app, Key::A, true, false, None);
    let Some((_, start, end)) = app.prehear_from else {
        assert!(matches!(&app.output, Some(Err(_))), "A must request playback even after DELETE ALL");
        return;
    };
    assert_eq!((start, end), (0, RATE as usize));
    app.sampling.playhead = Some(12_000);
    qwerty_event(&mut app, Key::W, true, false, None);
    qwerty_event(&mut app, Key::W, false, false, None);
    qwerty_event(&mut app, Key::W, true, false, None);
    let (_, start, end) = app.prehear_from.expect("W auditions slice 2 after creating it");
    assert_eq!((start, end), (12_000, RATE as usize));
}

#[test]
fn qwerty_manual_slicing_nudges_the_last_slice_at_mk3_speed() {
    use eframe::egui::{Key, Modifiers};
    let (mut app, _tmp) = app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.output = Some(Err("no audio device needed for this test".into()));
    app.keys.on = true;
    app.sampling.view = Some((0.0, 10_000.0));
    app.sampling.playhead = Some(12_000);
    qwerty_event(&mut app, Key::W, true, false, None);
    qwerty_event(&mut app, Key::W, false, false, None);
    let nudge = |app: &mut crate::App, key, repeat, mods| qwerty_event_with_modifiers(app, key, true, repeat, None, mods);
    let divider = |app: &crate::App| (app.sampling.slices[0].end, app.sampling.slices[1].start);

    assert!(nudge(&mut app, Key::ArrowLeft, false, Modifiers::NONE));
    assert_eq!(divider(&app), (11_990, 11_990));
    assert!(nudge(&mut app, Key::ArrowLeft, true, Modifiers::NONE));
    assert_eq!(divider(&app), (11_980, 11_980));
    assert!(nudge(&mut app, Key::ArrowRight, false, Modifiers::SHIFT));
    assert_eq!(divider(&app), (11_981, 11_981));
    assert_eq!(app.sampling.focused_slice, Some(11_981));
    assert_eq!(app.sampling.playhead, Some(12_000));
    assert!(app.undo_slice_edit());
    assert_eq!(divider(&app), (12_000, 12_000));
    assert!(app.redo_slice_edit());
    assert_eq!(divider(&app), (11_981, 11_981));

    qwerty_event_with_modifiers(&mut app, Key::W, true, false, None, Modifiers::SHIFT);
    app.sampling.view = Some((11_981.0, 12_081.0));
    for _ in 0..9 {
        assert!(nudge(&mut app, Key::ArrowRight, false, Modifiers::NONE));
    }
    assert_eq!(divider(&app), (11_981, 11_981), "sub-frame turns accumulate");
    assert!(nudge(&mut app, Key::ArrowRight, false, Modifiers::NONE));
    assert_eq!(divider(&app), (11_982, 11_982));
    app.sampling_act(S::Tab(1));
    assert!(!nudge(&mut app, Key::ArrowRight, false, Modifiers::NONE));
    assert_eq!(divider(&app), (11_982, 11_982));
}

#[test]
fn qwerty_manual_slicing_nudges_zero_x_in_the_requested_direction() {
    use eframe::egui::Key;
    let mut frames = vec![[0.5; 2]; RATE as usize];
    frames[12_000..12_030].fill([-0.5; 2]);
    let (mut app, _tmp) = app_with(Sample { rate: RATE, frames });
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.sampling_act(S::ZeroX(true));
    app.keys.on = true;
    app.sampling.playhead = Some(12_000);
    app.sampling.view = Some((7_000.0, 17_000.0));
    qwerty_event(&mut app, Key::W, true, false, None);
    assert_eq!(app.sampling.slices[1].start, 12_000);
    qwerty_event(&mut app, Key::ArrowRight, true, false, None);
    assert_eq!(app.sampling.slices[1].start, 12_030);
    qwerty_event(&mut app, Key::ArrowLeft, true, false, None);
    assert_eq!(app.sampling.slices[1].start, 12_000);
}

#[test]
fn qwerty_manual_slicing_zooms_around_the_active_slice() {
    use eframe::egui::{Id, Key};
    let (mut app, _tmp) = app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.keys.on = true;
    app.sampling.playhead = Some(12_000);
    qwerty_event(&mut app, Key::W, true, false, None);
    qwerty_event(&mut app, Key::W, false, false, None);
    app.sampling.view = Some((10_000.0, 20_000.0));
    let slices = app.sampling.slices.clone();
    let zoom = |app: &mut crate::App, key, repeat, focus| qwerty_event_with_modifiers(app, key, true, repeat, focus, Default::default());
    assert!(zoom(&mut app, Key::ArrowUp, true, Some(Id::new("wave"))));
    let (left, right) = app.sampling.view();
    assert!((right - left - 10_000.0 / 1.06).abs() < 1e-8);
    assert!(((12_000.0 - left) / (right - left) - 0.2).abs() < 1e-8);
    assert!(zoom(&mut app, Key::ArrowDown, false, None));
    let (left, right) = app.sampling.view();
    assert!((left - 10_000.0).abs() < 1e-8 && (right - 20_000.0).abs() < 1e-8);

    app.sampling.view = Some((20_000.0, 30_000.0));
    assert!(zoom(&mut app, Key::ArrowUp, false, None));
    let (left, right) = app.sampling.view();
    assert!((f64::midpoint(left, right) - 12_000.0).abs() < 1e-8, "zoom finds an off-screen marker");
    assert_eq!(app.sampling.slices, slices);
    assert!(!zoom(&mut app, Key::ArrowUp, false, Some(Id::new("text field"))));
    app.sampling_act(S::Tab(1));
    assert!(!zoom(&mut app, Key::ArrowDown, false, None));
    assert_eq!(app.sampling.view(), (left, right));
}

#[test]
fn qwerty_manual_slicing_reveals_off_screen_starts_without_changing_zoom() {
    use eframe::egui::Key;
    let (mut app, _tmp) = app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    app.output = Some(Err("no audio device needed for this test".into()));
    app.keys.on = true;
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 12_000, 44_000], RATE as usize);
    app.sampling.view = Some((0.0, 4_000.0));
    let press = |app: &mut crate::App, key| qwerty_event(app, key, true, false, None);

    press(&mut app, Key::W);
    assert_eq!(app.sampling.view(), (11_000.0, 15_000.0));
    app.sampling.view = Some((12_000.0, 16_000.0));
    press(&mut app, Key::W);
    assert_eq!(app.sampling.view(), (12_000.0, 16_000.0), "a visible marker leaves the view alone");
    press(&mut app, Key::ArrowLeft);
    assert_eq!(app.sampling.slices[1].start, 11_996);
    assert_eq!(app.sampling.view(), (10_996.0, 14_996.0), "follow the start when it moves out of view");

    press(&mut app, Key::S);
    assert_eq!(app.sampling.view(), (40_100.0, 44_100.0));
    press(&mut app, Key::A);
    assert_eq!(app.sampling.view(), (0.0, 4_000.0));
}

#[test]
fn entering_manual_mode_starts_with_no_existing_markers() {
    let (mut app, _tmp) = app();
    let end = 44_100;
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 11_025, 22_050], end);
    app.sampling.kept = vec![11_025];

    app.sampling_act(S::SliceMode(3));

    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0]);
    assert!(app.sampling.kept.is_empty());
}

#[test]
fn a_caught_slice_lands_on_the_samples_eighths() {
    let (mut app, _tmp) = app();
    app.convert_instrument(true);
    crate::layers_tests::advanced(&app);
    let (g, s) = (app.group, app.sound);
    let doc = app.doc.clone().unwrap();
    let file = doc.borrow().project().groups[g].sounds[s].sampler.as_ref().unwrap().zones[0].sample.path.clone();
    // 120 BPM at 44.1 kHz: an 8th is 11 025 frames.
    let meta = ZoneMeta { file, mode: PlayMode::Sync, bpm: Some(120.0), beats: Some(2.0), ..ZoneMeta::default() };
    doc.borrow_mut().set_zone_meta(g, s, 0, &meta, "Zone Tempo").unwrap();
    app.sampling_act(S::SliceMode(3));
    app.sampling.playhead = Some(12_000);
    app.sampling_act(S::Catch(false));
    let starts = |a: &crate::App| a.sampling.slices.iter().map(|s| s.start).collect::<Vec<_>>();
    assert_eq!(starts(&app), [0, 11_025]);
    app.sampling_act(S::Catch(true));
    assert_eq!(starts(&app), [0, 11_025, 12_000], "SHIFT: exactly there");
}

#[test]
fn split_starts_at_the_playhead() {
    let (mut app, _tmp) = app();
    // A slice's pad sounding (or the song playing the sound): from the start as ever.
    app.sampling.playhead = Some(11_025);
    app.sampling_act(S::SliceMode(0));
    app.sampling_act(S::SplitCount(0));
    assert_eq!((app.sampling.slices.len(), app.sampling.slices[0].start), (4, 0));
    // PLAY plays it: from where it is.
    app.audition = Some((app.group, app.sound, 60));
    app.sampling_act(S::SplitCount(0));
    assert_eq!((app.sampling.slices.len(), app.sampling.slices[0].start), (4, 11_025));
    app.sampling_act(S::SliceMode(1));
    assert_eq!(app.sampling.slices[0].start, 11_025, "Grid too");
    app.sampling_act(S::SliceMode(0));
    // Stopped: all of it again.
    (app.audition, app.sampling.playhead) = (None, None);
    app.sampling_act(S::SplitCount(0));
    assert_eq!(app.sampling.slices[0].start, 0);
    // The selection a sample comes up with isn't a place to start; one made on EDIT is.
    app.sampling.selection = Some((22_050, 30_000));
    app.sampling_act(S::SplitCount(0));
    assert_eq!(app.sampling.slices[0].start, 0);
    app.sampling_act(S::Tab(1));
    app.sampling_act(S::Select(Some((22_050, 30_000))));
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SplitCount(0));
    assert_eq!(app.sampling.slices[0].start, 22_050);
    app.sampling_act(S::Select(None));
    app.sampling_act(S::SplitCount(0));
    assert_eq!(app.sampling.slices[0].start, 0);
}

#[test]
fn random_rerolls_and_keeps() {
    let (mut app, _tmp) = app_with(hits());
    app.sampling_act(S::SliceMode(5));
    app.sampling_act(S::RandomCount(1));
    let first = app.sampling.slices.clone();
    assert_eq!(first.len(), 8, "eight of the sixteen hits: {first:?}");
    assert!(first.iter().all(|f| (f.start + 600 + RATE as usize / 4) % (RATE as usize / 2) < 1500), "each on a hit: {first:?}");
    // A slice kept stays through re-rolls and another count; the rest change.
    app.sampling_act(S::KeepSlice(3));
    let kept = first[3].start;
    assert_eq!(app.sampling.kept, [kept]);
    // Dragged, the mark goes with it.
    app.sampling_act(S::MoveSliceBoundary(3, kept + 10));
    assert_eq!(app.sampling.kept, [kept + 10]);
    app.sampling_act(S::MoveSliceBoundary(3, kept));
    assert_eq!(app.sampling.kept, [kept]);
    // One kept where slicing no longer reaches is forgotten.
    app.sampling.kept.push(100_000_000);
    app.sampling_act(S::Reroll);
    assert_eq!(app.sampling.kept, [kept]);
    let mut seen = vec![first.clone()];
    for _ in 0..4 {
        app.sampling_act(S::Reroll);
        assert_eq!(app.sampling.slices.len(), 8);
        assert!(app.sampling.slices.iter().any(|s| s.start == kept));
        seen.push(app.sampling.slices.clone());
    }
    seen.dedup();
    assert!(seen.len() > 2, "re-rolls pick others: {seen:?}");
    app.sampling_act(S::RandomCount(0));
    assert_eq!(app.sampling.slices.len(), 4);
    assert!(app.sampling.slices.iter().any(|s| s.start == kept));
    // More asked for than there are hits: as many as there are.
    app.sampling_act(S::RandomCount(3));
    assert!(app.sampling.slices.len() <= 17 && app.sampling.slices.len() >= 12, "{:?}", app.sampling.slices);
    // Find keeps it too.
    app.sampling_act(S::SliceMode(4));
    app.sampling_act(S::FindCount(0));
    assert!(app.sampling.slices.iter().any(|s| s.start == kept) && app.sampling.slices.len() == 4, "{:?}", app.sampling.slices);
    // Removed, its mark goes.
    app.sampling.kept.clear();
    let second = app.sampling.slices[1].start;
    app.sampling_act(S::KeepSlice(1));
    assert_eq!(app.sampling.kept, [second]);
    app.sampling_act(S::RemoveSliceAt(second + 5));
    assert!(app.sampling.kept.is_empty() && !app.sampling.slices.iter().any(|s| s.start == second));
    app.sampling_act(S::KeepSlice(1));
    assert_eq!(app.sampling.kept.len(), 1);
    app.sampling_act(S::KeepSlice(1));
    assert!(app.sampling.kept.is_empty(), "kept or not, in turn");
    app.sampling_act(S::KeepSlice(1));
    app.sampling_act(S::SliceMode(0));
    assert!(app.sampling.kept.is_empty(), "Split keeps none");
    app.sampling_act(S::KeepSlice(1));
    assert!(app.sampling.kept.is_empty(), "nor can one be kept there");
    // APPLY: the kept marks are done with.
    app.sampling_act(S::SliceMode(5));
    app.sampling_act(S::KeepSlice(1));
    assert_eq!(app.sampling.kept.len(), 1);
    app.sampling_act(S::ApplySlices);
    assert!(app.sampling.kept.is_empty());
}

#[test]
fn a_slice_pad_gives_a_playhead() {
    use deckard_lua_host::state::SamplingCall as C;
    let (mut app, _tmp) = app();
    app.sampling_call(C::Prehear(11_025, 44_100));
    if app.prehear_from.is_none() {
        // (No audio output on this machine: nothing plays.)
        return;
    }
    app.update_sampling();
    let at = app.sampling.playhead.expect("the slice plays");
    assert!((11_025..22_050).contains(&at), "{at}");
    // Past its end: no playhead.
    app.prehear_from = app.prehear_from.map(|(t, a, b)| (t - std::time::Duration::from_secs(2), a, b));
    app.update_sampling();
    assert_eq!(app.sampling.playhead, None);
    assert!(app.prehear_from.is_none());
}

#[test]
fn a_click_in_a_slice_plays_it() {
    let (mut app, _tmp) = app();
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 11_025, 22_050], 44_100);
    app.sampling_act(S::PlaySliceAt(15_000));
    let Some((_, a, b)) = app.prehear_from else {
        // (No audio output on this machine: nothing plays.)
        return;
    };
    assert_eq!((a, b), (11_025, 22_050));
    // The last one: to the end of the sample.
    app.sampling_act(S::PlaySliceAt(30_000));
    let (_, a, b) = app.prehear_from.unwrap();
    assert_eq!((a, b), (22_050, app.sampling.len()));
}

fn sounds(app: &crate::App) -> Vec<deckard_model::Sound> {
    app.doc.as_ref().unwrap().borrow().project().groups[app.group].sounds.clone()
}

#[test]
fn key_shift_puts_a_slice_on_the_next_empty_sound() {
    let (mut app, _tmp) = app();
    let before = sounds(&app);
    let target = before.iter().position(|x| x.slots.is_empty()).unwrap();
    let focus = (app.group, app.sound, app.zone);
    app.sampling_act(S::SliceMode(3));
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 11_025, 22_050], 44_100);
    app.sampling_act(S::KeyShift(1));
    let after = sounds(&app);
    let new = &after[target];
    let zones = &new.sampler.as_ref().expect("a Sampler there").zones;
    assert_eq!(zones.len(), 1);
    assert_eq!((zones[0].play_range, zones[0].key_range, zones[0].root_key), ((11_025, 22_049), (0, 127), 60));
    assert_eq!(zones[0].sample.path, before[app.sound].sampler.as_ref().unwrap().zones[0].sample.path);
    assert!(new.new_sampler.is_some(), "a Sampler Preview");
    // A Sampler's zone has no tempo: said to play as a sampler does (left unsaid, the
    // analysis of a New Sampler zone would put a loop in Sync).
    let m = zones[0].meta.clone().expect("how it plays is set");
    assert_eq!((m.mode, m.file.as_str()), (PlayMode::Repitch, zones[0].sample.path.as_str()));
    assert!(new.name.ends_with(" keys"), "{}", new.name);
    assert_eq!(focus, (app.group, app.sound, app.zone), "the focus stays");
    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 11_025, 22_050], "and the slices");
    assert!(app.status.contains(&format!("pad {}", target + 1)), "{}", app.status);
    // The sliced sound is as it was; one undo takes the new one away.
    assert_eq!(after[app.sound].sampler.as_ref().unwrap().zones.len(), 1);
    let doc = app.doc.clone().unwrap();
    assert_eq!(doc.borrow().undo_label(), Some("Key Shift"));
    assert!(doc.borrow_mut().undo());
    assert!(sounds(&app)[target].slots.is_empty());
    // No such slice: nothing.
    app.sampling_act(S::KeyShift(7));
    assert!(sounds(&app)[target].slots.is_empty());
}

#[test]
fn key_shift_of_a_sync_zone_plays_in_keys_and_leaves_its_notes() {
    let (mut app, _tmp) = app();
    app.convert_instrument(true);
    crate::layers_tests::advanced(&app);
    let (g, s) = (app.group, app.sound);
    let doc = app.doc.clone().unwrap();
    let file = doc.borrow().project().groups[g].sounds[s].sampler.as_ref().unwrap().zones[0].sample.path.clone();
    let meta = ZoneMeta { file, mode: PlayMode::Sync, bpm: Some(120.0), beats: Some(2.0), ..ZoneMeta::default() };
    doc.borrow_mut().set_zone_meta(g, s, 0, &meta, "Zone Tempo").unwrap();
    // A note of the sliced sound in the pattern: not the new sound's.
    let note = deckard_model::Note {
        ratchet: Default::default(),
        expr: None,
        sound: s,
        position: 0,
        length: 240,
        pitch: 60,
        velocity: 100,
        probability: 100,
    };
    let pi = doc.borrow_mut().add_pattern(g, 0, "Pattern 1").unwrap();
    doc.borrow_mut().edit_notes("Note", g, pi, &[], &[note]).unwrap();
    let target = sounds(&app).iter().position(|x| x.slots.is_empty()).unwrap();
    app.sampling_act(S::SliceMode(3));
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 22_050], 44_100);
    app.sampling_act(S::KeyShift(0));
    let new = sounds(&app)[target].clone();
    let m = new.sampler.as_ref().unwrap().zones[0].meta.clone().expect("its tempo comes along");
    assert_eq!((m.mode, m.bpm), (PlayMode::Keys, Some(120.0)));
    assert_eq!(new.sampler.as_ref().unwrap().zones[0].play_range, (0, 22_049));
    let d = doc.borrow();
    let notes = &d.project().groups[g].patterns[pi].notes;
    assert!(notes.iter().all(|n| n.sound == s) && notes.len() == 1, "{notes:?}");
}

#[test]
fn key_shift_without_an_empty_sound_says_so() {
    let (mut app, tmp) = app();
    let g = app.group;
    let path = tmp.path().join("Tone.wav");
    while let Some(s) = sounds(&app).iter().position(|x| x.slots.is_empty()) {
        app.load_take(g, s, &path, 44_100);
    }
    let doc = app.doc.clone().unwrap();
    let label = doc.borrow().undo_label().map(str::to_string);
    app.sampling_act(S::SliceMode(3));
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 11_025], 44_100);
    app.sampling_act(S::KeyShift(1));
    assert!(app.status.contains("empty sound"), "{}", app.status);
    assert_eq!(doc.borrow().undo_label().map(str::to_string), label);
}

/// The app's tone as a half-bar loop at 120 BPM (four eighths of 11 025 frames), its
/// edits written beside a project in the test's folder.
fn loop_at_120(warped: bool) -> (crate::App, tempfile::TempDir) {
    let (mut app, tmp) = app();
    app.path = Some(tmp.path().join("Song.mxprj"));
    app.convert_instrument(true);
    crate::layers_tests::advanced(&app);
    let (g, s) = (app.group, app.sound);
    let doc = app.doc.clone().unwrap();
    let file = doc.borrow().project().groups[g].sounds[s].sampler.as_ref().unwrap().zones[0].sample.path.clone();
    let warps = if warped {
        deckard_model::new_sampler::warps_at(&ZoneMeta { bpm: Some(120.0), ..ZoneMeta::default() }, RATE, &[0, 22_050])
    } else {
        Vec::new()
    };
    let meta = ZoneMeta { file, mode: PlayMode::Sync, bpm: Some(120.0), beats: Some(2.0), warps, ..ZoneMeta::default() };
    doc.borrow_mut().set_zone_meta(g, s, 0, &meta, "Zone Tempo").unwrap();
    app.update_sampling();
    (app, tmp)
}

fn zone0(app: &crate::App) -> deckard_model::Zone {
    let d = app.doc.as_ref().unwrap().borrow();
    d.project().groups[app.group].sounds[app.sound].sampler.as_ref().unwrap().zones[0].clone()
}

#[test]
fn munge_takes_an_eighth_out_of_the_bar() {
    use crate::layout::sampling::EditOp;
    let (mut app, _tmp) = loop_at_120(true);
    let before = zone0(&app);
    app.sampling_act(S::MungeOpen(true));
    let m = app.sampling.munge.expect("the bar is open");
    assert!(!m.changes());
    // Nothing set: APPLY keeps the sample as it is.
    app.sampling_act(S::MungeApply);
    assert_eq!(zone0(&app), before);
    assert!(app.status.contains("nothing to change"), "{}", app.status);
    let mut mutes = m.mutes;
    mutes[3] = true;
    app.sampling_act(S::SetMunge(deckard_engine::munge::Munge { mutes, ..m }));
    app.sampling_act(S::MungeHear);
    assert_eq!(zone0(&app), before, "HEAR keeps nothing");
    app.sampling_act(S::MungeApply);
    assert!(app.sampling.munge.is_none(), "the bar closes");
    let z = zone0(&app);
    assert_ne!(z.sample.path, before.sample.path, "a new file: {}", app.status);
    let made = Sample::load(std::path::Path::new(&z.sample.path)).unwrap();
    assert_eq!(made.frames.len(), 3 * 11_025, "three eighths left");
    let meta = z.meta.clone().expect("it keeps what it knows");
    assert_eq!((meta.bpm, meta.beats, meta.mode), (Some(120.0), Some(1.5), PlayMode::Sync));
    assert_eq!(meta.file, z.sample.path);
    // Its warp markers follow: the result is even from its start to its (new) end.
    let map = deckard_model::new_sampler::BeatMap::of(&meta, RATE).unwrap();
    assert_eq!((meta.warps.len(), map.beat_at(33_075.0), map.beat_at(11_025.0)), (2, 1.5, 0.5));
    assert_eq!(z.play_range, (0, 33_074));
    app.undo();
    assert_eq!(zone0(&app), before, "one step back");
    // The other edits don't answer to it, and STRETCH closes it.
    app.sampling_act(S::MungeOpen(true));
    app.sampling_act(S::Edit(EditOp::Munge));
    assert_eq!(zone0(&app), before);
    app.sampling_act(S::StretchOpen(true));
    assert!(app.sampling.munge.is_none() && app.sampling.stretch.is_some());
    app.sampling_act(S::MungeOpen(true));
    assert!(app.sampling.stretch.is_none());
}

#[test]
fn munge_swings_a_selection_and_keeps_the_rest() {
    let (mut app, _tmp) = loop_at_120(false);
    let before = app.sampling.sample.clone().unwrap();
    app.sampling.selection = Some((22_050, 44_100));
    app.sampling_act(S::MungeOpen(true));
    let m = app.sampling.munge.unwrap();
    app.sampling_act(S::SetMunge(deckard_engine::munge::Munge { swing: 0.6, sixteenths: false, ..m }));
    app.sampling_act(S::MungeApply);
    let z = zone0(&app);
    let made = Sample::load(std::path::Path::new(&z.sample.path)).unwrap();
    assert_eq!(made.frames.len(), before.frames.len(), "swing keeps the length");
    let near = |a: &[[f32; 2]], b: &[[f32; 2]]| a.iter().zip(b).all(|(x, y)| (x[0] - y[0]).abs() < 1e-4);
    assert!(near(&made.frames[..22_050], &before.frames[..22_050]));
    assert!(!near(&made.frames[22_050..], &before.frames[22_050..]), "the selection is swung");
    assert_eq!(z.meta.unwrap().beats, Some(2.0));
}

#[test]
fn munge_needs_a_tempo() {
    let (mut app, tmp) = app();
    app.path = Some(tmp.path().join("Song.mxprj"));
    let before = zone0(&app);
    app.sampling_act(S::MungeOpen(true));
    let m = app.sampling.munge.unwrap();
    app.sampling_act(S::SetMunge(deckard_engine::munge::Munge { swing: 0.5, ..m }));
    app.sampling_act(S::MungeApply);
    assert_eq!(zone0(&app), before);
    assert!(app.status.contains("tempo"), "{}", app.status);
    app.sampling_act(S::MungeHear);
    assert!(app.status.contains("tempo"), "{}", app.status);
    // Every eighth off: nothing would be left.
    let (mut app, _tmp) = loop_at_120(false);
    let before = zone0(&app);
    app.sampling_act(S::MungeOpen(true));
    let m = app.sampling.munge.unwrap();
    app.sampling_act(S::SetMunge(deckard_engine::munge::Munge { mutes: [true; 8], ..m }));
    app.sampling_act(S::MungeApply);
    assert_eq!(zone0(&app), before);
    assert!(app.status.contains("nothing would be left"), "{}", app.status);
}

/// MOTION (the sound's) and TAIL (the zone's), from the window and from the MK3's knobs:
/// each one undo step, and both reach the engine.
#[test]
fn motion_and_tail_are_set_and_undone() {
    use deckard_model::new_sampler::Motion;
    let (mut app, _tmp) = loop_at_120(false);
    let (g, s) = (app.group, app.sound);
    let sound = |app: &crate::App| app.doc.as_ref().unwrap().borrow().project().groups[g].sounds[s].clone();
    let state = |app: &crate::App| (sound(app).new_sampler.unwrap().motion, zone0(app).meta.unwrap().tail);
    assert_eq!(state(&app), (Motion::Off, 0.0));
    app.sampling_act(S::Motion(Motion::Next));
    assert_eq!(state(&app), (Motion::Next, 0.0));
    app.sampling_act(S::Motion(Motion::Next));
    app.undo();
    assert_eq!(state(&app), (Motion::Off, 0.0), "one step, and setting it again was none");
    app.sampling_act(S::Meta(ZoneMeta { tail: 250.0, ..zone0(&app).meta.unwrap() }));
    assert_eq!(state(&app), (Motion::Off, 250.0));
    // The MK3 has a page for both.
    let knob = |app: &mut crate::App, key: &str| {
        let pages = app.surface_view().sampling.pages;
        pages[1].iter().flat_map(|p| p.knobs.clone()).find(|k| k.key == key)
    };
    let tail = knob(&mut app, "Play.Tail").expect("a TAIL knob");
    assert_eq!((tail.text.as_str(), tail.value), ("250 ms", 250.0));
    assert_eq!(knob(&mut app, "Play.Motion").expect("a MOTION knob").text, "Off");
    app.record_apply.insert("Play.Tail".into(), crate::sampling_hw::Apply::Tail);
    app.record_apply.insert("Play.Motion".into(), crate::sampling_hw::Apply::Motion);
    app.sampling_knob("Play.Tail", 404.0);
    app.sampling_knob("Play.Motion", 2.0);
    assert_eq!(state(&app), (Motion::Random, 400.0), "the knob steps by 10 ms");
    assert_eq!(knob(&mut app, "Play.Tail").unwrap().text, "400 ms");
    assert_eq!(knob(&mut app, "Play.Motion").unwrap().text, "Random");
    app.undo();
    assert_eq!(state(&app), (Motion::Off, 400.0));
    // A plain Sampler has neither.
    app.convert_instrument(false);
    app.sampling_act(S::Motion(Motion::Next));
    assert!(sound(&app).new_sampler.is_none());
    assert!(knob(&mut app, "Play.Tail").is_none() && knob(&mut app, "Play.Motion").is_none());
}

/// A zone that plays part of its file goes on playing that part, munged: not the whole
/// file. The eighths count from the bar, not from where the range starts; a range that
/// starts between two eighths is munged from the next one.
#[test]
fn munge_keeps_what_the_zone_plays() {
    use deckard_engine::munge::Munge;
    let (mut app, _tmp) = loop_at_120(false);
    let (g, s) = (app.group, app.sound);
    let set = |app: &mut crate::App, field: &str, v: i64| {
        let t = deckard_doc::Target::Zone(g, s, 0);
        app.doc.as_ref().unwrap().borrow_mut().set("Play Range", t, field, mxprj::decode::Value::Int(v)).unwrap();
    };
    // From the bar's second eighth to its end: three eighths.
    set(&mut app, "play_range/low", 11_025);
    set(&mut app, "play_range/high", 44_099);
    app.update_sampling();
    app.sampling.selection = None;
    app.sampling_act(S::MungeOpen(true));
    let m = app.sampling.munge.unwrap();
    // Eighth 1 isn't in what it plays: nothing changes.
    let mut mutes = [false; 8];
    mutes[0] = true;
    app.sampling_act(S::SetMunge(Munge { mutes, ..m }));
    let before = zone0(&app);
    app.sampling_act(S::MungeApply);
    assert_eq!(zone0(&app), before, "{}", app.status);
    assert!(app.sampling.munge.is_some(), "the bar stays");
    // Eighth 3 is its second.
    mutes = [false; 8];
    mutes[2] = true;
    app.sampling_act(S::SetMunge(Munge { mutes, ..m }));
    app.sampling_act(S::MungeApply);
    let z = zone0(&app);
    let made = Sample::load(std::path::Path::new(&z.sample.path)).unwrap();
    assert_eq!(made.frames.len(), 33_075);
    assert_eq!(z.play_range, (11_025, 33_074), "what it played, an eighth shorter");
    assert_eq!(z.meta.unwrap().grid_offset, 0, "the grid stays where it was");
    // A selection from between two eighths: munged from the next eighth on.
    let (mut app, _tmp) = loop_at_120(false);
    let before = app.sampling.sample.clone().unwrap();
    app.sampling.selection = Some((5_000, 44_100));
    app.sampling_act(S::MungeOpen(true));
    mutes = [false; 8];
    mutes[1] = true;
    app.sampling_act(S::SetMunge(Munge { mutes, ..m }));
    app.sampling_act(S::MungeApply);
    let z = zone0(&app);
    let made = Sample::load(std::path::Path::new(&z.sample.path)).unwrap();
    assert_eq!(made.frames.len(), 33_075);
    let near = |a: &[[f32; 2]], b: &[[f32; 2]]| a.iter().zip(b).all(|(x, y)| (x[0] - y[0]).abs() < 1e-4);
    assert!(near(&made.frames[..11_025], &before.frames[..11_025]), "the first eighth is whole");
    assert_eq!(z.play_range, (0, 33_074));
    // A range with no eighth line in it.
    let (mut app, _tmp) = loop_at_120(false);
    let before = zone0(&app);
    app.sampling.selection = Some((43_000, 44_100));
    app.sampling_act(S::MungeOpen(true));
    app.sampling_act(S::SetMunge(Munge { swing: 0.5, ..m }));
    app.sampling_act(S::MungeApply);
    assert_eq!(zone0(&app), before);
    assert!(app.status.contains("no eighth"), "{}", app.status);
}

/// Dragged out of the window, the sample is a file: itself when all of it goes (or
/// Alt is held), else the part selected (or the part the zone plays) written once as a
/// WAV in the project's `Samples/Dragged`.
#[test]
fn a_drag_out_gives_the_part_as_a_file() {
    let (mut app, tmp) = loop_at_120(false);
    let original = std::path::PathBuf::from(zone0(&app).sample.path);
    let len = app.sampling.len();
    app.sampling.selection = None;
    assert_eq!(app.drag_file(None, false).unwrap(), original, "all of it: the file itself");
    // A part selected: that part, in Samples/Dragged next to the project.
    app.sampling.selection = Some((11_025, 22_050));
    let part = app.drag_file(None, false).unwrap();
    assert_eq!(part.parent().unwrap(), tmp.path().join("Samples").join("Dragged"));
    let name = part.file_name().unwrap().to_string_lossy().into_owned();
    assert!(name.ends_with(" 0.250-0.500s.wav"), "{name}");
    let made = Sample::load(&part).unwrap();
    assert_eq!((made.frames.len(), made.rate), (11_025, RATE));
    assert_eq!(made.frames[0], app.sampling.sample.as_ref().unwrap().frames[11_025]);
    // The same part again is the same file, not written again.
    let written = std::fs::metadata(&part).unwrap().modified().unwrap();
    assert_eq!(app.drag_file(None, false).unwrap(), part);
    assert_eq!(std::fs::metadata(&part).unwrap().modified().unwrap(), written);
    // Alt: the whole file, whatever is selected.
    assert_eq!(app.drag_file(None, true).unwrap(), original);
    // No selection: the part the zone plays.
    app.sampling.selection = None;
    let t = deckard_doc::Target::Zone(app.group, app.sound, 0);
    app.doc.as_ref().unwrap().borrow_mut().set("Play Range", t, "play_range/high", mxprj::decode::Value::Int(22_049)).unwrap();
    app.update_sampling();
    app.sampling.selection = None;
    let played = app.drag_file(None, false).unwrap();
    assert_eq!(Sample::load(&played).unwrap().frames.len(), 22_050);
    assert!(len > 22_050);
    // A stem lane it doesn't have.
    assert!(app.drag_file(Some(2), false).is_err());
    // Nothing was changed in the project.
    assert_eq!(std::path::PathBuf::from(zone0(&app).sample.path), original);
}

#[test]
fn stretch_hear_and_apply_work_and_undo_in_one_step() {
    let (mut app, _tmp) = loop_at_120(true);
    let before = zone0(&app);
    app.sampling_act(S::StretchOpen(true));
    let mut sx = app.sampling.stretch.expect("the stretch bar opens");
    sx.beat = false;
    sx.speed = 50.0;
    sx.tune = 3.0;
    app.sampling_act(S::SetStretch(sx));

    app.sampling_act(S::StretchHear);
    assert_eq!(zone0(&app), before, "HEAR leaves the zone unchanged");
    assert!(app.sampling.stretch.is_some(), "HEAR keeps the stretch bar open");
    assert!(app.status.contains("STRETCH: playing it"), "{}", app.status);

    app.sampling_act(S::StretchApply);
    assert!(app.sampling.stretch.is_none(), "APPLY closes the stretch bar");
    let z = zone0(&app);
    assert_ne!(z.sample.path, before.sample.path, "wrote a new file: {}", app.status);
    let made = Sample::load(std::path::Path::new(&z.sample.path)).unwrap();
    // 50% speed = 2x length (factor 2.0 on 44,100 frames).
    assert!((made.frames.len() as f64 - 88_200.0).abs() <= 2.0, "{}", made.frames.len());
    assert_eq!(z.play_range, (0, made.frames.len() as i64 - 1));

    app.undo();
    assert_eq!(zone0(&app), before, "one undo step restores the original zone");
}

#[test]
fn slice_prehear_respects_mute_and_choke_groups() {
    use crate::chop_app::{should_choke_prehear, slice_prehear_gain};
    use deckard_doc::Target;
    use mxprj::decode::Value;

    let (mut app, _tmp) = app();
    let doc = app.doc.clone().unwrap();
    {
        let p = doc.borrow();
        assert!(slice_prehear_gain(p.project(), 0, 0) > 0.0);
    }
    doc.borrow_mut().set("Mute", Target::Sound(0, 0), "mute", Value::Int(1)).unwrap();
    assert_eq!(slice_prehear_gain(doc.borrow().project(), 0, 0), 0.0, "muted sound zeroes slice prehear gain");
    doc.borrow_mut().set("Unmute", Target::Sound(0, 0), "mute", Value::Int(0)).unwrap();
    doc.borrow_mut().set("Mute Group", Target::Group(0), "mute", Value::Int(1)).unwrap();
    assert_eq!(slice_prehear_gain(doc.borrow().project(), 0, 0), 0.0, "muted group zeroes slice prehear gain");
    doc.borrow_mut().set("Unmute Group", Target::Group(0), "mute", Value::Int(0)).unwrap();

    // Sound 0 in choke group 2 (Master), sound 1 in choke group 2 (Send vs Receive), sound 2 ungrouped.
    doc.borrow_mut().set("Choke", Target::Sound(0, 0), "choke_group", Value::Int(2)).unwrap();
    doc.borrow_mut().set("Choke", Target::Sound(0, 1), "choke_group", Value::Int(2)).unwrap();
    assert!(should_choke_prehear(doc.borrow().project(), (0, 0), (0, 1)), "same choke group Send cuts prehear");
    assert!(!should_choke_prehear(doc.borrow().project(), (0, 0), (0, 2)), "other sound does not choke");
    doc.borrow_mut().set("Receive", Target::Sound(0, 1), "choke_mode", Value::Int(1)).unwrap();
    assert!(!should_choke_prehear(doc.borrow().project(), (0, 0), (0, 1)), "Receive-only sound does not cut prehear");

    // App::choke_prehear_for_pad clears prehear_from only when the hit chokes the previewed sound.
    doc.borrow_mut().set("Send", Target::Sound(0, 1), "choke_mode", Value::Int(0)).unwrap();
    app.prehear_from = Some((std::time::Instant::now(), 0, 1000));
    app.choke_prehear_for_pad(0, 2);
    assert!(app.prehear_from.is_some(), "unrelated pad keeps slice prehear active");
    app.choke_prehear_for_pad(0, 1);
    assert!(app.prehear_from.is_none(), "pad in same choke group cuts active slice prehear");
}

#[test]
fn slice_marker_edits_are_undoable_when_sampling_is_open() {
    use crate::layout::sampling::{SamplingAct as S, contiguous_slices};
    let (mut app, _tmp) = app();
    app.sampling_open = true;
    app.sampling.tab = 2;
    app.sampling.slice_mode = 3;
    let end = app.sampling.len();
    app.sampling.slices = contiguous_slices(&[0, end / 2], end);

    app.sampling_act(S::SliceAt(end / 4));
    assert_eq!(app.sampling.slices.len(), 3);
    app.undo();
    assert_eq!(app.sampling.slices.len(), 2);
    app.redo();
    assert_eq!(app.sampling.slices.len(), 3);

    app.sampling_act(S::MoveSliceStart(1, end / 3));
    let moved = app.sampling.slices[1].start;
    app.undo();
    assert_ne!(app.sampling.slices[1].start, moved);

    app.sampling_act(S::RemoveSliceAt(end / 4 + 1));
    let n = app.sampling.slices.len();
    app.undo();
    assert_eq!(app.sampling.slices.len(), n + 1);

    app.sampling_act(S::Sensitivity(0.7));
    app.sampling_act(S::ZeroX(false));
    app.sampling_act(S::RemoveTool(true));
    assert!((app.sampling.sensitivity - 0.7).abs() < 1e-6);
    assert!(!app.sampling.zero_x);
    assert!(app.sampling.remove_tool);
}

#[test]
fn removing_and_restoring_slices_preserves_individual_ranges() {
    use crate::layout::sampling::{SamplingAct as S, contiguous_slices};
    let (mut app, tmp) = app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    let original = contiguous_slices(&[0, 11_025, 22_050], 44_100);
    app.sampling.slices = original.clone();
    app.sampling_act(S::RemoveSliceAt(0));
    assert_eq!(app.sampling.slices, original[1..]);
    assert!(app.undo_slice_edit());
    assert_eq!(app.sampling.slices, original);
    assert!(app.sampling.empty_slices.is_empty());
    assert!(app.redo_slice_edit());
    app.sampling_act(S::MoveSliceStart(0, 0));
    assert_eq!(app.sampling.slices[0].start, 11_025, "dragging a marker cannot fill a reserved gap");
    app.sampling_act(S::RemoveSliceAt(44_099));
    app.sampling_act(S::RemoveSliceAt(11_025));
    assert!(app.sampling.slices.is_empty());
    assert_eq!(app.sampling.empty_slices, contiguous_slices(&[0], 44_100));
    app.sampling_act(S::Tab(2));
    assert!(app.sampling.slices.is_empty());
    assert_eq!(app.export_slices_to(tmp.path(), false), Ok(0));
    app.sampling_act(S::RemoveSliceAt(15_000));
    assert_eq!(app.sampling.slices, original[1..2]);
    assert_eq!(app.sampling.empty_slices, [original[0], original[2]]);
    assert!(app.undo_slice_edit());
    assert!(app.sampling.slices.is_empty());
    assert!(app.redo_slice_edit());
    app.sampling_act(S::RemoveSliceAt(0));
    app.sampling_act(S::RemoveSliceAt(44_099));
    assert_eq!(app.sampling.slices, original);
    assert!(app.sampling.empty_slices.is_empty());
}

#[test]
fn a_slice_can_be_added_without_switching_modes() {
    let (mut app, _tmp) = app_with(hits());
    app.sampling_act(S::Tab(2));
    for mode in 0..crate::layout::sampling::SLICE_MODES.len() {
        app.sampling_act(S::SliceMode(mode));
        let original = app.sampling.slices.clone();
        let slice = original.iter().find(|slice| slice.end - slice.start >= 2).expect("a slice to split");
        app.sampling_act(S::SliceAt(slice.start + 1));
        assert_eq!(app.sampling.slices.len(), original.len() + 1);
        assert_eq!(app.sampling.slice_mode, mode);
        assert!(app.undo_slice_edit());
        assert_eq!(app.sampling.slices, original);
    }
}

#[test]
fn zero_x_snaps_existing_cuts_and_dragged_markers_without_closing_a_gap() {
    use crate::layout::sampling::SliceMark;
    use deckard_engine::sample::Sample;
    use std::sync::Arc;

    let (mut app, _tmp) = app();
    app.sampling_act(S::Tab(2));
    let mut frames = vec![[1.0, 0.5]; 44_100];
    for frame in &mut frames[11_000..16_510] {
        *frame = [-1.0, -0.5];
    }
    app.sampling.sample = Some(Arc::new(Sample { rate: 44_100, frames }));
    app.sampling.slices = vec![
        SliceMark { start: 0, end: 11_025 },
        SliceMark { start: 11_025, end: 22_050 },
        SliceMark { start: 22_050, end: 33_075 },
        SliceMark { start: 33_075, end: 44_100 },
    ];
    app.sampling_act(S::RemoveSliceAt(25_000));
    let gap = app.sampling.empty_slices.clone();
    app.sampling_act(S::ZeroX(true));
    assert_eq!(app.sampling.slices[0].end, 11_000);
    assert_eq!(app.sampling.slices[1].start, 11_000);
    assert_eq!(app.sampling.empty_slices, gap);
    assert!(app.undo_slice_edit());
    assert_eq!(app.sampling.slices[0].end, 11_025);
    assert!(app.redo_slice_edit());
    app.sampling_act(S::SliceAt(16_500));
    assert_eq!(app.sampling.slices[2].start, 16_510);
    app.sampling_act(S::MoveSliceEnd(0, 16_505));
    assert_eq!(app.sampling.slices[0].end, 16_510);
    app.sampling_act(S::ZeroX(false));
    app.sampling_act(S::MoveSliceEnd(0, 16_505));
    assert_eq!(app.sampling.slices[0].end, 16_505);
}

#[test]
fn zero_x_snaps_new_split_layouts_only_while_enabled() {
    use crate::layout::sampling::SPLIT_COUNTS;

    let mut frames = vec![[0.5, 0.25]; 44_100];
    frames[22_040..].fill([-0.5, -0.25]);
    let (mut app, _tmp) = app_with(Sample { rate: 44_100, frames });
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(0));
    let four = SPLIT_COUNTS.iter().position(|&count| count == 4).unwrap();
    app.sampling_act(S::SplitCount(four));
    assert_eq!(app.sampling.slices[2].start, 22_050);
    app.sampling_act(S::ZeroX(true));
    app.sampling_act(S::SplitCount(four));
    assert_eq!(app.sampling.slices[2].start, 22_040);
    assert_eq!(app.sampling.slices[1].end, 22_040);
    app.sampling_act(S::ZeroX(false));
    assert_eq!(app.sampling.slices[2].start, 22_040);
    app.sampling_act(S::SplitCount(four));
    assert_eq!(app.sampling.slices[2].start, 22_050);
}

#[test]
fn slice_boundary_end_and_clear_actions_work() {
    use crate::layout::sampling::{SamplingAct as S, contiguous_slices};
    let (mut app, _tmp) = app();
    app.sampling_open = true;
    app.sampling.tab = 2;
    app.sampling.slice_mode = 3;
    let end = app.sampling.len();
    app.sampling.slices = contiguous_slices(&[0, end / 4, end / 2], end);

    app.sampling_act(S::MoveSliceEnd(0, end / 3));
    assert_eq!(app.sampling.slices[0].end, end / 3);

    let before = app.sampling.slices[1].start;
    app.sampling_act(S::MoveSliceBoundary(1, before + 10));
    assert!(app.sampling.slices[1].start != before || app.sampling.slices[0].end != end / 3);

    app.sampling_act(S::ClearSlices);
    assert!(app.sampling.slices.is_empty());
    app.undo();
    assert!(!app.sampling.slices.is_empty());
}

#[test]
fn drag_file_for_slice_exports_wav() {
    use crate::layout::sampling::contiguous_slices;
    let (mut app, _tmp) = app();
    let end = app.sampling.len();
    app.sampling.slices = contiguous_slices(&[0, end / 2], end);
    let sample = app.sampling.sample.clone().unwrap();
    let file = app.drag_file_for_sample(&sample, "Tone.wav", 0, end / 2, false).unwrap();
    assert!(file.exists());
    assert!(file.to_string_lossy().ends_with(".wav"));
}

#[test]
fn drag_out_slice_without_sample_sets_status() {
    let (mut app, _tmp) = app();
    app.sampling.sample = None;
    app.drag_out_slice(&eframe::egui::Context::default(), 0, 10);
    assert!(app.status.contains("no sample"));
}

#[test]
fn slice_mode_split_grid_reroll_keep_and_catch_work() {
    use crate::layout::sampling::{SPLIT_COUNTS, SamplingAct as S};
    let (mut app, _tmp) = app();
    app.sampling_open = true;
    app.sampling.tab = 2;
    let end = app.sampling.len();
    app.sampling_act(S::SliceMode(0));
    app.sampling_act(S::SplitCount(SPLIT_COUNTS.iter().position(|c| *c == 8).unwrap()));
    assert_eq!(app.sampling.slices.len(), 8);

    app.sampling_act(S::SliceMode(1));
    app.sampling_act(S::GridDiv(1));
    assert!(!app.sampling.slices.is_empty());

    app.sampling_act(S::SliceMode(4));
    app.sampling_act(S::FindCount(1));
    let before = app.sampling.slices.clone();
    app.sampling_act(S::Reroll);
    // reroll should produce a valid slice set
    assert!(!app.sampling.slices.is_empty());
    let _ = before;

    app.sampling_act(S::SliceMode(5));
    app.sampling_act(S::RandomCount(1));
    app.sampling_act(S::Reroll);
    assert!(!app.sampling.slices.is_empty());

    if !app.sampling.slices.is_empty() {
        app.sampling_act(S::KeepSlice(0));
        app.sampling_act(S::Catch(true));
    }
}
