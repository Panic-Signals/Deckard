//! The Maschine Mikro MK3's script driving a real project: what it asks the app for does what it
//! should. Hardware-free, as `mikro_events` takes made-up events; `App::mikro` stays `None`, so
//! nothing opens a device.

use crate::mikro_io::{DEVICE, coalesced};
use deckard_engine::sample::Sample;
use deckard_mikro::{Event, Screen, leds::Leds};
use deckard_surface::device::{Device, PadMap};
use std::time::Instant;

fn app() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    (app.grid, app.scale) = (deckard_model::PPQ / 4, (60, 0, 0));
    let view = app.surface_view();
    let mut d = Device::new(DEVICE, None);
    assert_eq!(d.error(), None);
    d.open(&view, Instant::now());
    app.mikro_device = Some(d);
    app
}

fn run(app: &mut crate::App, events: Vec<Event>) -> (Leds, Screen, PadMap) {
    let res = app.mikro_events(events, Instant::now());
    assert_eq!(app.mikro_error, None);
    res
}

fn press(app: &mut crate::App, name: &'static str) {
    run(app, vec![Event::Button(name, true)]);
    run(app, vec![Event::Button(name, false)]);
}

#[test]
fn mikro_keyboard_route_uses_physical_pad_one_and_tracks_changes() {
    let io = crate::mikro_io::MikroIo::detached();
    assert_eq!(io.last_used(), None);
    assert_eq!(io.keyboard_key(0), None);
    assert!(io.active_pitches(0, 0).is_empty());

    let mut route = PadMap::default();
    route.pads = vec![Vec::new(); 64];
    route.pads[24] = vec![(0, 0, 60), (0, 1, 72)];
    route.pads[0] = vec![(0, 0, 84)];
    io.set_route(route.clone());
    assert_eq!(io.last_used(), None, "initial route setup is not user activity");
    assert_eq!(io.keyboard_key(0), Some(60));
    assert_eq!(io.keyboard_key(1), Some(72));
    assert_eq!(io.keyboard_key(2), None);

    route.pads[24][0].2 = 72;
    io.set_route(route);
    assert!(io.last_used().is_some(), "a changed route records recent use");
    assert_eq!(io.keyboard_key(0), Some(72));
}

#[test]
fn mikro_coalesced_strip_moves() {
    let events = vec![Event::Strip(0, 0.1), Event::Strip(1, 0.2), Event::Strip(1, 0.3), Event::Strip(1, 0.4), Event::Strip(2, 0.4)];
    let c = coalesced(events);
    assert_eq!(c.len(), 3);
    assert_eq!(c[0], Event::Strip(0, 0.1));
    assert_eq!(c[1], Event::Strip(1, 0.4));
    assert_eq!(c[2], Event::Strip(2, 0.4));
}

#[test]
fn mikro_mode_switching_updates_leds_and_screen() {
    let mut app = app();
    let (leds, _screen, route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_PAD_MODE"), Some(deckard_mikro::leds::ON));
    assert_eq!(route.pads.iter().filter(|p| !p.is_empty()).count(), 16);

    // Press KEYBOARD button
    press(&mut app, "BUTTON_KEYBOARD");
    let (leds, _screen, _) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_KEYBOARD"), Some(deckard_mikro::leds::ON));
    assert_eq!(leds.get("LED_PAD_MODE"), Some(deckard_mikro::leds::DIM));
}

#[test]
fn mikro_pad_hits_focus_sounds() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    doc.borrow_mut().add_slot(0, 2, 0, &deckard_doc::NewModule::Sampler).unwrap();

    // In pad mode, hitting loaded pad 3 focuses sound 3 (0-based index 2).
    run(&mut app, vec![Event::PadOn(3, 0.8), Event::PadOff(3)]);
    assert_eq!(app.sound, 2, "focused sound should be 0-based index 2 (sound 3)");

    // Empty slots follow On Trigger too, so the next load goes to the struck pad.
    run(&mut app, vec![Event::PadOn(5, 0.8), Event::PadOff(5)]);
    assert_eq!(app.sound, 4);
    app.settings.focus_pinned = true;
    run(&mut app, vec![Event::PadOn(6, 0.8), Event::PadOff(6)]);
    assert_eq!(app.sound, 4, "Pinned leaves the target alone");
}

#[test]
fn mikro_pad_chops_manual_slice_at_playhead() {
    let mut app = app();
    app.sampling_open = true;
    app.sampling.tab = 2;
    app.sampling.slice_mode = 3;
    app.sampling.sample = Some(std::sync::Arc::new(Sample { rate: 1_000, frames: vec![[0.0; 2]; 1_000] }));
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0], 1_000);
    app.sampling.playhead = Some(237);

    run(&mut app, vec![Event::PadOn(1, 0.8)]);
    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 237]);

    // Pressure and release are playback events, not additional chop triggers.
    run(&mut app, vec![Event::PadPressure(1, 0.9), Event::PadOff(1)]);
    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 237]);

    // A second press at the same playhead does not duplicate the marker.
    run(&mut app, vec![Event::PadOn(2, 0.8)]);
    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 237]);
}

#[test]
fn mikro_pads_do_not_chop_outside_manual_slice_mode() {
    let mut app = app();
    app.sampling_open = true;
    app.sampling.tab = 2;
    app.sampling.slice_mode = 0;
    app.sampling.sample = Some(std::sync::Arc::new(Sample { rate: 1_000, frames: vec![[0.0; 2]; 1_000] }));
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0], 1_000);
    app.sampling.playhead = Some(237);

    run(&mut app, vec![Event::PadOn(1, 0.8)]);
    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0]);
}

#[test]
fn mikro_stop_ends_chopping_but_preserves_markers() {
    let mut app = app();
    app.sampling_open = true;
    app.sampling.tab = 2;
    app.sampling.slice_mode = 3;
    app.sampling.sample = Some(std::sync::Arc::new(Sample { rate: 1_000, frames: vec![[0.0; 2]; 1_000] }));
    app.sampling.slices = crate::layout::sampling::contiguous_slices(&[0, 237], 1_000);
    app.sampling.playhead = Some(400);
    app.audition = Some((app.group, app.sound, 60));
    app.prehear_from = Some((std::time::Instant::now(), 0, 1_000));

    press(&mut app, "BUTTON_TRANSPORT_STOP");

    let starts: Vec<usize> = app.sampling.slices.iter().map(|s| s.start).collect();
    assert_eq!(starts, [0, 237]);
    assert!(app.sampling.playhead.is_none());
    assert!(app.audition.is_none());
    assert!(app.prehear_from.is_none());
}

#[test]
fn mikro_transport_controls() {
    let mut app = app();
    // Record toggle
    assert!(!app.recording);
    press(&mut app, "BUTTON_TRANSPORT_RECORD");
    assert!(app.recording);
    press(&mut app, "BUTTON_TRANSPORT_RECORD");
    assert!(!app.recording);

    // Follow toggle
    assert!(!app.follow);
    press(&mut app, "BUTTON_FOLLOW");
    assert!(app.follow);
    press(&mut app, "BUTTON_FOLLOW");
    assert!(!app.follow);

    // Loop toggle with Shift + Restart
    assert!(!app.looping);
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", true)]);
    press(&mut app, "BUTTON_TRANSPORT_LOOP");
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", false)]);
    assert!(app.looping);

    // Play action attempted
    press(&mut app, "BUTTON_TRANSPORT_PLAY");
    assert!(app.playing.is_some() || app.status.contains("audio"));
    press(&mut app, "BUTTON_TRANSPORT_STOP");
    assert!(app.playing.is_none());
}

#[test]
fn mikro_step_knob_moves_discrete_and_continuous_groove_params() {
    use deckard_surface::Action as A;
    let mut app = app();
    app.update_slot_view();
    app.surface_act(A::GroovePage(1)); // Variation page

    let get = |app: &crate::App, f: &str| app.groove_setting(0, 0, f).unwrap_or(0.0);

    // Knob 8 (0-based 7): Live toggle flips in 1 detent click.
    assert_eq!(get(&app, "sequence_variation/live"), 0.0);
    app.surface_act(A::StepKnob { knob: 7, steps: 1, fine: false });
    assert_eq!(get(&app, "sequence_variation/live"), 1.0, "Live should flip on in 1 click");
    app.surface_act(A::StepKnob { knob: 7, steps: -1, fine: false });
    assert_eq!(get(&app, "sequence_variation/live"), 0.0, "Live should flip off in 1 click");

    // Knob 7 (0-based 6): Distribution choice (default 1 = Natural) steps in 1 click.
    let dist_before = app.groove_setting(0, 0, "sequence_variation/distribution").unwrap_or(1.0);
    app.surface_act(A::StepKnob { knob: 6, steps: 1, fine: false });
    assert_eq!(
        app.groove_setting(0, 0, "sequence_variation/distribution").unwrap_or(1.0),
        dist_before + 1.0,
        "Distribution choice should advance in 1 click"
    );

    // Knob 1 (0-based 0): Velocity Amount (0..100 %) moves +5% normal, +1% fine.
    assert_eq!(get(&app, "sequence_variation/velocity_amount"), 0.0);
    app.surface_act(A::StepKnob { knob: 0, steps: 1, fine: false });
    assert_eq!(get(&app, "sequence_variation/velocity_amount"), 5.0);
    app.surface_act(A::StepKnob { knob: 0, steps: 1, fine: true });
    assert_eq!(get(&app, "sequence_variation/velocity_amount"), 6.0);
}

#[test]
fn mikro_groove_apply_triggers_variation() {
    use deckard_surface::Action as A;
    let mut app = app();
    app.update_slot_view();
    // Create a pattern with 4 notes on sound 0 at velocity 60: below Humanize's default
    // band (100-127), so Apply moves every one whatever it draws. (At 100, the band's
    // low end, four downward draws in a row changed nothing, and the test failed.)
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_pattern(0, 0, "P").unwrap();
    for step in 0..4 {
        app.surface_act(A::StepToggle { at: step * 240, length: 240, velocity: 60 });
    }
    app.surface_act(A::GroovePage(1)); // Variation
    app.surface_act(A::StepKnob { knob: 0, steps: 10, fine: false }); // Velocity Amount = 50%
    app.surface_act(A::GrooveApply);

    let d = doc.borrow();
    let notes = &d.project().groups[0].patterns[0].notes;
    assert_eq!(notes.len(), 4);
    assert!(
        notes.iter().all(|n| (100..=127).contains(&n.velocity)),
        "GrooveApply on Variation should move every velocity into the band: {notes:?}"
    );
}

#[test]
fn mikro_browser_view_populated_when_open() {
    use deckard_surface::{Action as A, Browse};
    let mut app = app();
    app.surface_act(A::Library(true));
    app.surface_act(A::Browse(Browse::Kind(5))); // Loops (0-based)
    let view = app.surface_view();
    assert_eq!(view.browser.kind, 5, "surface_view must populate browser when mikro_device is open and browser.open is true");
}

#[test]
fn mikro_fixed_velocity_and_sixteen_levels_drive_hit_velocity() {
    let mut app = app();
    // New projects open with fixed_velocity = true, velocity = 100.
    let (_leds, _screen, route) = run(&mut app, vec![]);
    assert!(route.fixed_velocity);
    let (_notes, vel_soft) = crate::mikro_io::hit(Some(&route), 1, 0.1, 0);
    let (_notes, vel_hard) = crate::mikro_io::hit(Some(&route), 1, 0.95, 0);
    assert_eq!(vel_soft, 100);
    assert_eq!(vel_hard, 100);

    // Toggle Fixed Velocity OFF -> soft vs hard pressure yields different velocities.
    press(&mut app, "BUTTON_FIX_VELOCITY");
    let (_leds, _screen, route) = run(&mut app, vec![]);
    assert!(!route.fixed_velocity);
    let (_notes, vel_soft) = crate::mikro_io::hit(Some(&route), 1, 0.1, 0);
    let (_notes, vel_hard) = crate::mikro_io::hit(Some(&route), 1, 0.95, 0);
    assert!(vel_hard > vel_soft, "pressure velocity should differ when Fixed Velocity is off");

    // SHIFT + FIXED VEL -> 16 Velocities (pad 1 = 8, pad 16 = 127 regardless of pressure).
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", true)]);
    press(&mut app, "BUTTON_FIX_VELOCITY");
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", false)]);
    let (_leds, _screen, route) = run(&mut app, vec![]);
    let (_n1, v1) = crate::mikro_io::hit(Some(&route), 1, 0.95, 0);
    let (_n16, v16) = crate::mikro_io::hit(Some(&route), 16, 0.1, 0);
    assert_eq!(v1, 8);
    assert_eq!(v16, 127);
}

#[test]
fn mikro_browse_toggles_app_browser_panel() {
    let mut app = app();
    assert!(!app.browser.open);
    press(&mut app, "BUTTON_BROWSE");
    assert!(app.browser.open, "BROWSE toggle should open library panel");
    press(&mut app, "BUTTON_BROWSE");
    assert!(!app.browser.open, "second BROWSE press should close library panel");
}

#[test]
fn mikro_shift_duplicate_doubles_real_pattern() {
    use deckard_surface::Action as A;
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_pattern(0, 0, "P").unwrap();
    let before_len = doc.borrow().project().groups[0].patterns[0].length;
    app.surface_act(A::StepToggle { at: 0, length: 240, velocity: 100 });
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes.len(), 1);

    // SHIFT + DUPLICATE doubles the focused pattern.
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", true)]);
    press(&mut app, "BUTTON_DUPLICATE");
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", false)]);

    let d = doc.borrow();
    let pat = &d.project().groups[0].patterns[0];
    assert_eq!(pat.length, before_len * 2, "pattern length should double");
    assert_eq!(pat.notes.len(), 2, "notes should be duplicated into the second half");
}

#[test]
fn mikro_scene_and_pattern_create_in_app() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    let initial_scenes = doc.borrow().project().scenes.len();

    // Hold SCENE + press pad (initial_scenes + 1) creates a new scene.
    run(&mut app, vec![Event::Button("BUTTON_SCENE", true)]);
    run(&mut app, vec![Event::PadOn(initial_scenes + 1, 0.8), Event::PadOff(initial_scenes + 1)]);
    run(&mut app, vec![Event::Button("BUTTON_SCENE", false)]);
    assert_eq!(doc.borrow().project().scenes.len(), initial_scenes + 1);

    // Hold PATTERN + press pad 2 creates a new pattern in slot 2.
    let initial_pats = doc.borrow().project().groups[0].patterns.len();
    run(&mut app, vec![Event::Button("BUTTON_PATTERN", true)]);
    run(&mut app, vec![Event::PadOn(2, 0.8), Event::PadOff(2)]);
    run(&mut app, vec![Event::Button("BUTTON_PATTERN", false)]);
    assert_eq!(doc.borrow().project().groups[0].patterns.len(), initial_pats + 1);
}

#[test]
fn mikro_variation_encoder_and_apply_end_to_end() {
    use deckard_surface::Action as A;
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_pattern(0, 0, "P").unwrap();
    for step in 0..4 {
        app.surface_act(A::StepToggle { at: step * 240, length: 240, velocity: 60 });
    }

    // Press VARIATION -> enters Variation mode and selects Groove ▸ Variation.
    press(&mut app, "BUTTON_VARIATION");
    // Turn encoder +10 on knob 1 (Velocity Amount -> 50%).
    run(&mut app, vec![Event::EncoderTurn(10)]);
    assert_eq!(app.groove_setting(0, 0, "sequence_variation/velocity_amount"), Some(50.0));

    // Push encoder -> GrooveApply varies the notes.
    press(&mut app, "BUTTON_ENCODER_PRESS");
    let d = doc.borrow();
    let notes = &d.project().groups[0].patterns[0].notes;
    assert_eq!(notes.len(), 4);
    assert!(
        notes.iter().all(|n| (100..=127).contains(&n.velocity)),
        "pushing encoder in Variation should move every velocity into the band: {notes:?}"
    );
}

#[test]
fn mikro_empty_pads_are_off_and_loaded_pads_flash_then_settle() {
    use deckard_mikro::leds::{SHADE_BRIGHT, SHADE_FLASH, colour};

    let mut app = app();
    let (leds, _screen, _route) = run(&mut app, vec![]);
    // New project: all sounds empty -> every pad is off (0), including slot 1.
    for pad in 1..=16 {
        assert_eq!(leds.get(&format!("LED_PAD_{pad}")), Some(0), "empty pad {pad} must be dark");
    }

    // Empty pads take focus without flashing like loaded sounds.
    let (leds, _screen, _route) = run(&mut app, vec![Event::PadOn(5, 0.8)]);
    assert_eq!(app.sound, 4);
    assert_eq!(leds.get("LED_PAD_5"), Some(0));
    run(&mut app, vec![Event::PadOff(5)]);

    // Loading a sampler onto sound 1: holding pad 1 flashes SHADE_FLASH and returns to SHADE_BRIGHT on release.
    app.doc.clone().unwrap().borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    let group_color = app.surface_view().groups[0].color as i64;
    let (leds, _screen, _route) = run(&mut app, vec![Event::PadOn(1, 0.8)]);
    assert_eq!(leds.get("LED_PAD_1"), Some(colour(group_color, SHADE_FLASH)));
    let (leds, _screen, _route) = run(&mut app, vec![Event::PadOff(1)]);
    assert_eq!(leds.get("LED_PAD_1"), Some(colour(group_color, SHADE_BRIGHT)));
}

#[test]
fn mikro_shift_mute_triggers_choke_without_muting_pads() {
    let mut app = app();
    app.prehear_from = Some((std::time::Instant::now(), 0, 1000));
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", true)]);
    let (leds, _screen, _route) = run(&mut app, vec![Event::Button("BUTTON_MUTE", true)]);
    assert_eq!(leds.get("LED_MUTE"), Some(deckard_mikro::leds::DIM));
    assert!(app.prehear_from.is_none(), "SHIFT+MUTE choke must stop active sample/slice prehear too");
    let (leds, _screen, route) = run(&mut app, vec![Event::Button("BUTTON_MUTE", false), Event::Button("BUTTON_SHIFT", false)]);
    assert_eq!(leds.get("LED_MUTE"), Some(deckard_mikro::leds::DIM));
    assert_eq!(route.pads.iter().filter(|p| !p.is_empty()).count(), 16, "SHIFT+MUTE choke must not latch MUTE");
}

#[test]
fn mikro_plugin_button_loads_module_edits_param_bypasses_and_opens_macro() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();

    // Press PLUG-IN -> enters plug-in view in app.
    press(&mut app, "BUTTON_PLUGIN");
    assert!(!app.channel, "PLUG-IN must switch viewer control panel to plug-ins");
    assert!(app.surface_view().control.modules.iter().any(|m| m.name == "EQ"));

    // Push encoder -> Module Loader; Sound 1 is empty, starts at KIND=INST, item 1 (Sampler).
    press(&mut app, "BUTTON_ENCODER_PRESS");
    press(&mut app, "BUTTON_ENCODER_PRESS");
    assert!(
        !doc.borrow().project().groups[0].sounds[0].slots.is_empty(),
        "pushing encoder twice on empty Sound 1 should load Sampler into slot 1"
    );

    // Move to "+" slot (Hold PLUG-IN + turn +1) and load the first internal effect (Compressor).
    run(&mut app, vec![Event::Button("BUTTON_PLUGIN", true)]);
    run(&mut app, vec![Event::EncoderTurn(1)]);
    run(&mut app, vec![Event::Button("BUTTON_PLUGIN", false)]);
    assert_eq!(app.slot, None, "should advance to the + slot");
    press(&mut app, "BUTTON_ENCODER_PRESS");
    press(&mut app, "BUTTON_ENCODER_PRESS");
    {
        let d = doc.borrow();
        let slots = &d.project().groups[0].sounds[0].slots;
        assert_eq!(slots.len(), 2, "first internal effect should load into slot 2");
        assert!(slots[1].active);
    }

    // Turning encoder in PLUG-IN mode tweaks the focused effect knob (text and/or value changes).
    let knob_state =
        |app: &crate::App| app.surface_view().control.knobs.iter().flatten().next().map(|k| (k.text.clone(), k.value)).unwrap();
    let before_knob = knob_state(&app);
    run(&mut app, vec![Event::EncoderTurn(1)]);
    let after_knob = knob_state(&app);
    assert_ne!(before_knob, after_knob, "turning encoder in PLUG-IN mode must edit the focused parameter");

    // Hold PLUG-IN + MUTE -> bypasses focused slot 2.
    run(&mut app, vec![Event::Button("BUTTON_PLUGIN", true)]);
    press(&mut app, "BUTTON_MUTE");
    run(&mut app, vec![Event::Button("BUTTON_PLUGIN", false)]);
    assert!(!doc.borrow().project().groups[0].sounds[0].slots[1].active, "PLUG-IN + MUTE should bypass slot");

    // SHIFT + PLUG-IN -> opens Channel ▸ Macro.
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", true)]);
    press(&mut app, "BUTTON_PLUGIN");
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", false)]);
    assert!(app.channel);
    assert_eq!(app.prop_set, 3, "SHIFT + PLUG-IN must open Channel Macro (prop_set = 3)");
}

#[test]
fn mikro_browse_screen_renders_live_deckard_results_and_kind_changes() {
    use deckard_library::{Item, Kind};

    let mut app = app();
    app.browser.open = true;
    app.browser.query.kind = Kind::OneShot;
    app.browser.set_test_items(vec![
        Item { name: "ASURA kick 1".into(), kind: Kind::OneShot, ..Default::default() },
        Item { name: "Snare 02".into(), kind: Kind::OneShot, favorite: true, ..Default::default() },
    ]);
    app.browser.selected = Some(0);

    // Press BROWSE on Mikro -> screen returned from mikro_events MUST show live results, not (NO RESULTS)/PROJECTS!
    press(&mut app, "BUTTON_BROWSE");
    let (_leds, screen, _route) = run(&mut app, vec![]);
    let mut want = Screen::new();
    want.status_bar("BROWSE", "ONE-SHOTS");
    want.draw_text(13, 2, "> RESULTS: 1/2", true);
    want.draw_text(23, 2, "ASURA kick 1", true);
    assert!(screen == want, "Mikro OLED must show Deckard's live browse kind and focused result");

    // Encoder +1 moves focus to item 2 ("* Snare 02") -> screen updates immediately.
    let (_leds, screen, _route) = run(&mut app, vec![Event::EncoderTurn(1)]);
    let mut want_next = Screen::new();
    want_next.status_bar("BROWSE", "ONE-SHOTS");
    want_next.draw_text(13, 2, "> RESULTS: 2/2", true);
    want_next.draw_text(23, 2, "* Snare 02", true);
    assert!(screen == want_next, "Mikro OLED must update when scrolling browse results");

    // Changing kind in Deckard (e.g. to Sounds) reflects on Mikro OLED immediately.
    app.browser.query.kind = Kind::Sound;
    let (_leds, screen, _route) = run(&mut app, vec![]);
    let mut want_sounds = Screen::new();
    want_sounds.status_bar("BROWSE", "SOUNDS");
    want_sounds.draw_text(13, 2, "> RESULTS: 2/2", true);
    want_sounds.draw_text(23, 2, "* Snare 02", true);
    assert!(screen == want_sounds, "Mikro OLED must reflect kind change in Deckard");
}

#[test]
fn mikro_complete_workflows_group_controls_and_shift_shortcuts_end_to_end() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();

    // GROUP + pad 2 (#groups+1) adds group 2; ERASE + GROUP + pad 2 deletes it.
    run(&mut app, vec![Event::Button("BUTTON_GROUP", true), Event::PadOn(2, 0.8), Event::PadOff(2), Event::Button("BUTTON_GROUP", false)]);
    assert_eq!(doc.borrow().project().groups.len(), 2, "GROUP + next pad should add a group");

    run(
        &mut app,
        vec![
            Event::Button("BUTTON_TRANSPORT_ERASE", true),
            Event::Button("BUTTON_GROUP", true),
            Event::PadOn(2, 0.8),
            Event::PadOff(2),
            Event::Button("BUTTON_GROUP", false),
            Event::Button("BUTTON_TRANSPORT_ERASE", false),
        ],
    );
    assert_eq!(doc.borrow().project().groups.len(), 1, "ERASE + GROUP + pad should delete group");

    // SAMPLING, AUTO, LOCK, NOTE_REPEAT, SHIFT+SCENE (Song View), SHIFT+FOLLOW (Grid)
    assert!(!app.sampling_open);
    press(&mut app, "BUTTON_SAMPLING");
    assert!(app.sampling_open);
    press(&mut app, "BUTTON_SAMPLING");
    assert!(!app.sampling_open);

    press(&mut app, "BUTTON_AUTO");
    assert!(app.auto_write);

    press(&mut app, "BUTTON_LOCK");
    assert!(app.surface_view().lock.active);

    press(&mut app, "BUTTON_NOTE_REPEAT");
    assert!(app.repeat_soft);

    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_SCENE", true),
            Event::Button("BUTTON_SCENE", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    assert!(app.song_view);
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_SCENE", true),
            Event::Button("BUTTON_SCENE", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    assert!(!app.song_view);

    let before_grid = app.grid;
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_FOLLOW", true),
            Event::Button("BUTTON_FOLLOW", false),
            Event::Button("BUTTON_SHIFT", false),
            Event::PadOn(3, 0.8), // 1/4 step grid
            Event::PadOff(3),
        ],
    );
    assert_ne!(app.grid, before_grid, "Grid overlay pad pick must update step grid");
    press(&mut app, "BUTTON_FOLLOW");

    // SHIFT + SWING (POSITION) scrubs parked playhead.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SWING", true),
            Event::Button("BUTTON_SHIFT", true),
            Event::EncoderTurn(2),
            Event::Button("BUTTON_SHIFT", false),
            Event::Button("BUTTON_SWING", false),
        ],
    );
    assert!(app.parked.is_some_and(|p| p.position > 0.0), "SHIFT + SWING should scrub playhead");

    // SHIFT + VOLUME (VELOCITY) updates velocity.
    let v0 = app.surface_view().velocity;
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_VOLUME", true),
            Event::Button("BUTTON_SHIFT", true),
            Event::EncoderTurn(1),
            Event::Button("BUTTON_SHIFT", false),
            Event::Button("BUTTON_VOLUME", false),
        ],
    );
    assert_eq!(app.surface_view().velocity, (v0 + 5).clamp(1, 127));

    // SHIFT + Pad 14 transposes notes +1 semitone, SHIFT + Pad 1 undoes it.
    doc.borrow_mut().add_pattern(0, 0, "P").unwrap();
    doc.borrow_mut()
        .add_note(
            0,
            0,
            deckard_model::Note {
                ratchet: Default::default(),
                expr: None,
                sound: 0,
                position: 0,
                length: 240,
                pitch: 60,
                velocity: 100,
                probability: 100,
            },
        )
        .unwrap();
    run(
        &mut app,
        vec![Event::Button("BUTTON_SHIFT", true), Event::PadOn(14, 0.8), Event::PadOff(14), Event::Button("BUTTON_SHIFT", false)],
    );
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].pitch, 61);
    run(&mut app, vec![Event::Button("BUTTON_SHIFT", true), Event::PadOn(1, 0.8), Event::PadOff(1), Event::Button("BUTTON_SHIFT", false)]);
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].pitch, 60);
}

#[test]
fn mikro_browse_encoder_scrolls_past_16_wrap_and_prehears_sounds() {
    use deckard_library::{Item, Kind};

    let mut app = app();
    app.browser.open = true;
    app.browser.query.kind = Kind::Sound;
    app.browser.set_test_items((1..=30).map(|i| Item { name: format!("Sound {i:02}"), kind: Kind::Sound, ..Default::default() }).collect());
    app.browser.selected = None;

    press(&mut app, "BUTTON_BROWSE");

    // Simulate raw 4-bit hardware HID encoder reports cycling 0..15 -> 0..9 (25 clockwise steps total).
    let mut dec = deckard_mikro::Decoder::new();
    let mut r = [0u8; 64];
    r[0] = 0x01;
    r[7] = 0;
    let mut dummy = Vec::new();
    dec.decode(&r, &mut dummy); // baseline 0

    for step in 1u8..=25 {
        r[7] = step & 0x0f;
        let mut ev = Vec::new();
        dec.decode(&r, &mut ev);
        run(&mut app, ev);
        assert_eq!(app.browser.selected, Some(step as usize), "step {step} should advance monotonically without wrapping back");
    }
    assert_eq!(app.browser.selected, Some(25));

    // Prehear on a fresh idle project starts an engine on Output if an output device is open
    // (previously Output::prehear silently dropped previews until a sound was loaded/played).
    let tmp = tempfile::tempdir().unwrap();
    let wav_path = tmp.path().join("preview.wav");
    let mut wav_bytes = Vec::new();
    // Minimal 1-sample 44100 Hz stereo 16-bit PCM WAV header + frame.
    wav_bytes.extend_from_slice(b"RIFF");
    wav_bytes.extend_from_slice(&(36u32 + 4).to_le_bytes());
    wav_bytes.extend_from_slice(b"WAVEfmt ");
    wav_bytes.extend_from_slice(&16u32.to_le_bytes());
    wav_bytes.extend_from_slice(&1u16.to_le_bytes());
    wav_bytes.extend_from_slice(&2u16.to_le_bytes());
    wav_bytes.extend_from_slice(&44100u32.to_le_bytes());
    wav_bytes.extend_from_slice(&(44100u32 * 4).to_le_bytes());
    wav_bytes.extend_from_slice(&4u16.to_le_bytes());
    wav_bytes.extend_from_slice(&16u16.to_le_bytes());
    wav_bytes.extend_from_slice(b"data");
    wav_bytes.extend_from_slice(&4u32.to_le_bytes());
    wav_bytes.extend_from_slice(&[0u8; 4]);
    std::fs::write(&wav_path, wav_bytes).unwrap();

    if let Ok(out) = deckard_engine::output::Output::new() {
        assert!(!out.has_engine(), "fresh output starts with no engine");
        app.output = Some(Ok(out));
        app.browser.query.kind = Kind::OneShot;
        app.browser.set_test_items(vec![
            Item { name: "A".into(), kind: Kind::OneShot, path: wav_path.clone(), ..Default::default() },
            Item { name: "B".into(), kind: Kind::OneShot, path: wav_path, ..Default::default() },
        ]);
        app.browser.selected = Some(0);
        run(&mut app, vec![Event::EncoderTurn(1)]);
        assert!(app.output.as_ref().unwrap().as_ref().unwrap().has_engine(), "scrolling to prehear must start an idle engine");
    }
}

#[test]
fn mikro_stop_led_and_solo_sound_and_group() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_group().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    doc.borrow_mut().add_slot(0, 1, 0, &deckard_doc::NewModule::Sampler).unwrap();

    // Stopped: PLAY dim, STOP backlight (off).
    let (leds, _screen, _route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_TRANSPORT_PLAY"), Some(deckard_mikro::leds::DIM));
    assert_eq!(leds.get("LED_TRANSPORT_STOP"), Some(deckard_mikro::leds::BACKLIGHT));

    // Simulate active playback: STOP must remain lit while playing.
    app.playing = Some(deckard_engine::Mode::Arrangement);
    let (leds, _screen, _route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_TRANSPORT_PLAY"), Some(deckard_mikro::leds::ON));
    assert_eq!(leds.get("LED_TRANSPORT_STOP"), Some(deckard_mikro::leds::DIM));
    app.playing = None;

    // SOLO + Pad 1 mutes sounds 2..16 in the group and leaves sound 1 unmuted; second tap unsolos.
    run(&mut app, vec![Event::Button("BUTTON_SOLO", true), Event::PadOn(1, 0.8), Event::PadOff(1), Event::Button("BUTTON_SOLO", false)]);
    {
        let d = doc.borrow();
        let sounds = &d.project().groups[0].sounds;
        assert!(!sounds[0].muted, "soloed sound 1 must stay unmuted");
        assert!(sounds[1..].iter().all(|s| s.muted), "all other sounds in group must be muted");
    }
    run(&mut app, vec![Event::Button("BUTTON_SOLO", true), Event::PadOn(1, 0.8), Event::PadOff(1), Event::Button("BUTTON_SOLO", false)]);
    assert!(doc.borrow().project().groups[0].sounds.iter().all(|s| !s.muted), "second solo tap unmutes all sounds");

    // SOLO + GROUP + Pad 1 mutes group 2 and leaves group 1 unmuted; second tap unsolos.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_GROUP", true),
            Event::Button("BUTTON_SOLO", true),
            Event::PadOn(1, 0.8),
            Event::PadOff(1),
            Event::Button("BUTTON_SOLO", false),
            Event::Button("BUTTON_GROUP", false),
        ],
    );
    {
        let d = doc.borrow();
        assert!(!d.project().groups[0].muted, "soloed group 1 must stay unmuted");
        assert!(d.project().groups[1].muted, "other groups must be muted");
    }
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_GROUP", true),
            Event::Button("BUTTON_SOLO", true),
            Event::PadOn(1, 0.8),
            Event::PadOff(1),
            Event::Button("BUTTON_SOLO", false),
            Event::Button("BUTTON_GROUP", false),
        ],
    );
    assert!(doc.borrow().project().groups.iter().all(|g| !g.muted), "second group solo tap unmutes all groups");
}

#[test]
fn mikro_octave_pads_shift_the_live_keyboard_only_in_keyboard_mode() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_pattern(0, 0, "P").unwrap();
    doc.borrow_mut()
        .add_note(
            0,
            0,
            deckard_model::Note {
                sound: 0,
                position: 0,
                length: 240,
                pitch: 60,
                velocity: 100,
                probability: 100,
                ratchet: Default::default(),
                expr: None,
            },
        )
        .unwrap();
    let shift_pad = |app: &mut crate::App, pad| {
        run(
            app,
            vec![Event::Button("BUTTON_SHIFT", true), Event::PadOn(pad, 0.8), Event::PadOff(pad), Event::Button("BUTTON_SHIFT", false)],
        )
        .2
    };
    press(&mut app, "BUTTON_KEYBOARD");
    for (pad, pitch) in [(15, 48), (15, 36), (15, 24), (15, 24), (16, 36)] {
        let route = shift_pad(&mut app, pad);
        assert_eq!(route.pads[24].as_slice(), &[(0, 0, pitch)]);
        assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].pitch, 60);
    }
    press(&mut app, "BUTTON_PAD_MODE");
    shift_pad(&mut app, 15);
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].pitch, 48);
    shift_pad(&mut app, 16);
    assert_eq!(doc.borrow().project().groups[0].patterns[0].notes[0].pitch, 60);
}

#[test]
fn mikro_keyboard_mode_lights_arrows_and_shifts_octaves() {
    use deckard_mikro::leds::{BACKLIGHT, DIM};

    let mut app = app();
    let (leds, _screen, _route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_LEFT"), Some(BACKLIGHT));
    assert_eq!(leds.get("LED_RIGHT"), Some(BACKLIGHT));

    // Keyboard page 1 (SCALE): RIGHT lit to advance to page 2 (ROOT).
    press(&mut app, "BUTTON_KEYBOARD");
    let (leds, _screen, route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_LEFT"), Some(BACKLIGHT));
    assert_eq!(leds.get("LED_RIGHT"), Some(DIM));
    assert_eq!(route.pads[24].as_slice(), &[(0, 0, 60)]);

    // Plain RIGHT switches parameter page (1 SCALE -> 2 ROOT).
    press(&mut app, "BUTTON_RIGHT");
    let (leds, _screen, _route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_LEFT"), Some(DIM));
    assert_eq!(leds.get("LED_RIGHT"), Some(BACKLIGHT));

    // SHIFT + RIGHT shifts octave (+12 semitones -> 72).
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_RIGHT", true),
            Event::Button("BUTTON_RIGHT", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    let (_leds, _screen, route) = run(&mut app, vec![]);
    assert_eq!(route.pads[24].as_slice(), &[(0, 0, 72)]);
}

#[test]
fn mikro_step_sequencer_leds_match_group_color_and_dark_empty_pads() {
    use deckard_mikro::leds::{SHADE_BRIGHT, colour};

    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    let grp_color = app.surface_view().groups[0].color as i64;

    press(&mut app, "BUTTON_STEP");

    // Initially no steps: all 16 pads must be completely dark (0).
    let (leds, _screen, _route) = run(&mut app, vec![]);
    for pad in 1..=16 {
        assert_eq!(leds.get(&format!("LED_PAD_{pad}")), Some(0), "empty step pad {pad} must be off");
    }

    // Toggle step 1 and step 5 on.
    run(&mut app, vec![Event::PadOn(1, 0.8), Event::PadOff(1), Event::PadOn(5, 0.8), Event::PadOff(5)]);
    let (leds, _screen, _route) = run(&mut app, vec![]);
    for pad in 1..=16 {
        let want = if pad == 1 || pad == 5 { colour(grp_color, SHADE_BRIGHT) } else { 0 };
        assert_eq!(leds.get(&format!("LED_PAD_{pad}")), Some(want), "pad {pad} step color");
    }

    // Toggle step 1 back off -> returns to 0 while step 5 stays lit in group color.
    run(&mut app, vec![Event::PadOn(1, 0.8), Event::PadOff(1)]);
    let (leds, _screen, _route) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_PAD_1"), Some(0));
    assert_eq!(leds.get("LED_PAD_5"), Some(colour(grp_color, SHADE_BRIGHT)));
}

#[test]
fn mikro_shift_perform_adds_and_selects_perform_fx_and_touchstrip_works() {
    let mut app = app();
    assert_eq!(app.surface_view().groups[0].perform_mode, None);

    // SHIFT + PERFORM adds Perform FX to focused group and opens selector.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_PERFORM", true),
            Event::Button("BUTTON_PERFORM", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    assert!(app.perform_slot(0).is_some(), "SHIFT + PERFORM must load Perform FX");
    assert_eq!(app.surface_view().groups[0].perform_mode, Some((0, "Filter".to_string())));

    // Tap Pad 3 (Burst Echo) and turn encoder +1 (Reso Echo) while selector is open.
    run(&mut app, vec![Event::PadOn(3, 0.8), Event::PadOff(3)]);
    assert_eq!(app.surface_view().groups[0].perform_mode, Some((2, "Burst Echo".to_string())));

    run(&mut app, vec![Event::EncoderTurn(1)]);
    assert_eq!(app.surface_view().groups[0].perform_mode, Some((3, "Reso Echo".to_string())));

    // Confirm with encoder press, then engage & move Perform strip.
    press(&mut app, "BUTTON_ENCODER_PRESS");
    let (leds, _screen, _route) = run(&mut app, vec![Event::Strip(0, 0.25), Event::Strip(1, 0.75)]);
    assert_eq!(leds.get("LED_PERFORM"), Some(deckard_mikro::leds::ON));
    assert_eq!(app.surface_view().groups[0].perform, Some((true, 0.75)));
    run(&mut app, vec![Event::Strip(2, 0.75)]);
    assert_eq!(app.surface_view().groups[0].perform, Some((false, 0.75)));
}

#[test]
fn mikro_quick_param_latch_and_sound_group_targeting() {
    use deckard_mikro::leds::{DIM, ON};

    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_group().unwrap();
    doc.borrow_mut().add_slot(0, 1, 0, &deckard_doc::NewModule::Sampler).unwrap();
    doc.borrow_mut().add_slot(1, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();

    // Tap VOLUME -> latches on, holds Pad 2 to lower Sound 2 level, GROUP + Pad 2 to raise Group 2 level,
    // and tapping VOLUME again unlatches.
    press(&mut app, "BUTTON_VOLUME");
    let (leds, _screen, _) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_VOLUME"), Some(ON));

    let s2_before = doc.borrow().project().groups[0].sounds[1].level;
    run(&mut app, vec![Event::PadOn(2, 0.8), Event::EncoderTurn(-3), Event::PadOff(2)]);
    assert!(doc.borrow().project().groups[0].sounds[1].level < s2_before, "Pad 2 held in VOLUME lowers Sound 2 level");

    let g2_before = doc.borrow().project().groups[1].level;
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_GROUP", true),
            Event::PadOn(2, 0.8),
            Event::EncoderTurn(3),
            Event::PadOff(2),
            Event::Button("BUTTON_GROUP", false),
        ],
    );
    assert!(doc.borrow().project().groups[1].level > g2_before, "GROUP + Pad 2 in VOLUME raises Group 2 level");

    press(&mut app, "BUTTON_VOLUME");
    let (leds, _screen, _) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_VOLUME"), Some(DIM));

    // SHIFT + TEMPO latches TUNE, Pad 2 held tunes Sound 2, GROUP + Pad 2 tunes Group 2.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_TEMPO", true),
            Event::Button("BUTTON_TEMPO", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    run(&mut app, vec![Event::PadOn(2, 0.8), Event::EncoderTurn(2), Event::PadOff(2)]);
    assert!((doc.borrow().project().groups[0].sounds[1].sampler.as_ref().unwrap().tune - 2.0 / 36.0).abs() < 1e-9);
    assert!((app.surface_view().groups[0].sounds[1].mix.tune.unwrap() - 2.0).abs() < 1e-9);

    run(
        &mut app,
        vec![
            Event::Button("BUTTON_GROUP", true),
            Event::PadOn(2, 0.8),
            Event::EncoderTurn(-4),
            Event::PadOff(2),
            Event::Button("BUTTON_GROUP", false),
        ],
    );
    assert!((doc.borrow().project().groups[1].sounds[0].sampler.as_ref().unwrap().tune + 4.0 / 36.0).abs() < 1e-9);
    assert!((app.surface_view().groups[1].mix.tune.unwrap() + 4.0).abs() < 1e-9);

    press(&mut app, "BUTTON_TEMPO");
    let (leds, _screen, _) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_TEMPO"), Some(DIM));
}

#[test]
fn mikro_tap_led_lit_and_shift_tap_toggles_metronome() {
    use deckard_mikro::leds::{DIM, ON};

    let mut app = app();
    let (leds, _screen, _) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_TAP"), Some(DIM));

    let (leds, _screen, _) = run(&mut app, vec![Event::Button("BUTTON_TAP", true)]);
    assert_eq!(leds.get("LED_TAP"), Some(ON));
    let (leds, _screen, _) = run(&mut app, vec![Event::Button("BUTTON_TAP", false)]);
    assert_eq!(leds.get("LED_TAP"), Some(DIM));

    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_TAP", true),
            Event::Button("BUTTON_TAP", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    assert!(app.metronome);
    let (leds, _screen, _) = run(&mut app, vec![]);
    assert_eq!(leds.get("LED_TAP"), Some(ON));
}

#[test]
fn quitting_blanks_the_mikro_screen() {
    let mut app = app();
    app.mikro = Some(crate::mikro_io::MikroIo::detached());
    eframe::App::on_exit(&mut app);
    let scr = app.mikro.as_ref().unwrap().queued_screen().expect("a blank screen frame is queued");
    assert!(scr.buf.iter().all(|&b| b == 0xff), "every OLED byte must be 0xff (dark) on exit");
}

#[test]
fn mikro_chords_mode_plays_polyphonic_chords_and_edits_scale_end_to_end() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();

    // Enter CHORDS (Page 1 = CHORD): default Harmonizer / Chromatic / Major plays 3-note triad on Pad 1.
    press(&mut app, "BUTTON_CHORDS");
    let (_leds, _screen, route) = run(&mut app, vec![]);
    assert_eq!(route.pads[24].as_slice(), &[(0, 0, 60), (0, 0, 64), (0, 0, 67)]);

    // Turning encoder edits Chord Type (Major -> Minor).
    let (_leds, _screen, route) = run(&mut app, vec![Event::EncoderTurn(1)]);
    assert_eq!(route.pads[24].as_slice(), &[(0, 0, 60), (0, 0, 63), (0, 0, 67)]);

    // Press RIGHT twice: CHORD (1) -> POS (2) -> SCALE (3), turn +1 -> Major scale.
    for _ in 0..2 {
        press(&mut app, "BUTTON_RIGHT");
    }
    let (_leds, _screen, route) = run(&mut app, vec![Event::EncoderTurn(1)]);
    assert_eq!(app.surface_view().scale_kind, 1, "scale switched to Major");
    assert_eq!(route.pads[25].as_slice(), &[(0, 0, 62), (0, 0, 65), (0, 0, 69)], "Pad 2 plays D minor triad in C Major");

    // Encoder press on SCALE page jumps directly to next Bank without backing out!
    press(&mut app, "BUTTON_ENCODER_PRESS");
    assert_eq!(app.surface_view().scale_bank, 1, "encoder press jumps bank in place");
    assert_eq!(app.surface_view().scale_kind, 0);

    // Switching to Keyboard keeps the selected scale (pad 2 = 62 in Dorian/Modes bank).
    press(&mut app, "BUTTON_KEYBOARD");
    let (_leds, _screen, route) = run(&mut app, vec![]);
    assert_eq!(route.pads[25].as_slice(), &[(0, 0, 62)]);
}

#[test]
fn mikro_pad_flash_updates_immediately_on_press_and_restores_on_release() {
    use deckard_mikro::leds::{Leds, SHADE_BRIGHT, SHADE_DIM, SHADE_FLASH, colour};

    let mut tracker = crate::mikro_io::PadFlash::default();
    let mut base = Leds::default();
    base.pad(1, colour(3, SHADE_DIM));
    base.pad_off(4); // empty pad stays off
    tracker.on_script_leds(base);

    // Sub-frame PadOn immediately flashes pad 1 without waiting for Lua, leaves pad 4 dark.
    tracker.on_pad(1, true);
    tracker.on_pad(4, true);
    assert_eq!(tracker.leds().get_pad(1), Some(colour(3, SHADE_FLASH)));
    assert_eq!(tracker.leds().get_pad(4), Some(0));

    // Lua frame arrives while pad 1 is held and echoes SHADE_FLASH; pre-flash DIM byte is still remembered.
    let mut while_held = Leds::default();
    while_held.pad(1, colour(3, SHADE_FLASH));
    tracker.on_script_leds(while_held);
    assert_eq!(tracker.leds().get_pad(1), Some(colour(3, SHADE_FLASH)));

    // Immediate PadOff snaps back to pre-flash shade before Lua sees the release.
    tracker.on_pad(1, false);
    assert_eq!(tracker.leds().get_pad(1), Some(colour(3, SHADE_DIM)));

    // Post-release Lua frame sets SHADE_BRIGHT (focused sound): clears temporary restore cleanly.
    let mut after_release = Leds::default();
    after_release.pad(1, colour(3, SHADE_BRIGHT));
    tracker.on_script_leds(after_release);
    assert_eq!(tracker.leds().get_pad(1), Some(colour(3, SHADE_BRIGHT)));
}

#[test]
fn mikro_note_repeat_and_arpeggiator_end_to_end() {
    use deckard_engine::repeat::RepeatMode;

    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    let _ = app.surface_view();

    // Momentary NOTE_REPEAT hold + pad strike engages Repeat and turns it off on release.
    run(&mut app, vec![Event::Button("BUTTON_NOTE_REPEAT", true), Event::PadOn(1, 0.8), Event::PadOff(1)]);
    assert!(app.repeat_soft);
    assert!(matches!(app.repeat_sent, Some((_, RepeatMode::NoteRepeat))));
    run(&mut app, vec![Event::Button("BUTTON_NOTE_REPEAT", false)]);
    assert!(!app.repeat_soft);
    assert!(app.repeat_sent.is_none());

    // SHIFT + NOTE_REPEAT activates latched Arpeggiator in Keyboard mode and forwards settings + presets.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_NOTE_REPEAT", true),
            Event::Button("BUTTON_NOTE_REPEAT", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    assert!(app.piano_roll, "SHIFT + NOTE_REPEAT switches App to keyboard/arp mode");
    assert!(app.arp_locked);
    assert!(matches!(app.repeat_sent, Some((_, RepeatMode::Arp))));

    // Turn Encoder on param 1 (TYPE: Up -> Down) and touch Strip zone 4 (1/32 preset).
    run(&mut app, vec![Event::EncoderTurn(1)]);
    assert_eq!(app.surface_view().note_repeat.settings[0].text, "Down");
    run(&mut app, vec![Event::Strip(0, 0.90), Event::Strip(2, 0.90)]);
    assert_eq!(app.surface_view().note_repeat.preset, 3);

    // Second SHIFT + NOTE_REPEAT toggles Arp off.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_NOTE_REPEAT", true),
            Event::Button("BUTTON_NOTE_REPEAT", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    assert!(!app.arp_locked);
    assert!(app.repeat_sent.is_none());
}

#[test]
fn mikro_pad_pressure_velocity_respects_fixed_and_per_pad_overrides() {
    use deckard_surface::device::PadMap;

    let mut map = PadMap::default();
    assert!(crate::mikro_io::repeat_pressure_velocity(Some(&map), 1, 0.5, 0).is_some());

    map.fixed_velocity = true;
    assert_eq!(crate::mikro_io::repeat_pressure_velocity(Some(&map), 1, 0.5, 0), None);

    map.fixed_velocity = false;
    map.pad_velocities = vec![None; 64];
    map.pad_velocities[24] = Some(100); // Pad 1 maps to col 0, row 3 => index 24
    assert_eq!(crate::mikro_io::repeat_pressure_velocity(Some(&map), 1, 0.5, 0), None);
    assert!(crate::mikro_io::repeat_pressure_velocity(Some(&map), 2, 0.5, 0).is_some());
}

#[test]
fn mikro_notes_strip_end_to_end() {
    let mut app = app();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();

    // Enter CHORDS + NOTES strip mode; light LED_NOTES, hold Pad 1 (C Major), and strum across the strip.
    press(&mut app, "BUTTON_CHORDS");
    press(&mut app, "BUTTON_NOTES");
    let (leds, _screen, _route) = run(&mut app, vec![Event::PadOn(1, 0.8), Event::Strip(0, 0.1)]);
    assert_eq!(leds.get("LED_NOTES"), Some(deckard_mikro::leds::ON));
    // (A machine with no audio output, as CI's are, has no engine to start.)
    match &app.output {
        Some(Ok(out)) => assert!(out.has_engine(), "strumming must start/drive audio engine"),
        _ => eprintln!("no audio output; skipping the engine check"),
    }

    // Swipe through strings and toggle 2-octave spread via SHIFT + NOTES + ENCODER_PRESS cleanly.
    run(
        &mut app,
        vec![
            Event::Strip(1, 0.5),
            Event::Strip(1, 0.9),
            Event::Strip(2, 0.9),
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_NOTES", true),
            Event::Button("BUTTON_NOTES", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    let (_leds, screen, _route) =
        run(&mut app, vec![Event::Button("BUTTON_ENCODER_PRESS", true), Event::Button("BUTTON_ENCODER_PRESS", false)]);
    assert!(screen.buf.iter().any(|&b| b != 0xff));
    assert_eq!(app.mikro_error, None);
    run(&mut app, vec![Event::PadOff(1)]);
}

#[test]
fn mikro_auto_hold_strip_and_extended_lock_end_to_end() {
    let mut app = app();

    // Hold AUTO while sliding MOD strip -> auto_write releases back to false on button up.
    press(&mut app, "BUTTON_MOD");
    run(&mut app, vec![Event::Button("BUTTON_AUTO", true), Event::Strip(1, 0.5)]);
    assert!(app.surface_view().auto_write);
    run(&mut app, vec![Event::Button("BUTTON_AUTO", false)]);
    assert!(!app.surface_view().auto_write, "hold AUTO + touch strip must unlatch on release");

    // SHIFT + LOCK enters Extended Lock, saves Pad 1 & Pad 2 snapshots, enables Morph, updates, deletes Pad 2.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_LOCK", true),
            Event::Button("BUTTON_LOCK", false),
            Event::Button("BUTTON_SHIFT", false),
            Event::PadOn(1, 0.8),
            Event::PadOff(1),
            Event::PadOn(2, 0.8),
            Event::PadOff(2),
        ],
    );
    let lock = app.surface_view().lock;
    assert_eq!(lock.slots, vec![0, 1]);
    assert_eq!(lock.focus, Some(1));

    // Switch to MORPH via RIGHT, turn +1 -> morph enabled; advance Bank via LEFT + EncoderTurn +1 -> Bank 2!
    press(&mut app, "BUTTON_RIGHT");
    run(&mut app, vec![Event::EncoderTurn(1)]);
    assert!(app.surface_view().lock.morph);
    press(&mut app, "BUTTON_LEFT");
    run(&mut app, vec![Event::EncoderTurn(1)]);
    assert_eq!(app.surface_view().lock.bank, 1, "Encoder on BANK steps to bank 2 (0-based 1)");

    // Return to Bank 1, delete Slot 2 via ERASE + Pad 2, then close Extended Lock with LOCK.
    run(&mut app, vec![Event::EncoderTurn(-1)]);
    run(&mut app, vec![Event::Button("BUTTON_ERASE", true), Event::PadOn(2, 0.8), Event::PadOff(2), Event::Button("BUTTON_ERASE", false)]);
    assert_eq!(app.surface_view().lock.slots, vec![0]);
    press(&mut app, "BUTTON_LOCK");
    assert_eq!(app.mikro_error, None);
}

#[test]
fn mikro_sampling_duplicate_pad_endpoints_and_export_chops_end_to_end() {
    let mut app = app();
    let rate = 44_100;
    let tone = deckard_engine::sample::Sample {
        rate,
        frames: (0..rate as usize).map(|i| [(i as f32 * 220.0 * std::f32::consts::TAU / rate as f32).sin() * 0.5; 2]).collect(),
    };
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("Break.wav");
    deckard_engine::edit::write_wav(&path, &tone).unwrap();
    app.load_take(0, 0, &path, tone.frames.len());
    app.update_sampling();

    // 1. Duplicate Sound 1 -> Sound 2, focus Sound 2, open SAMPLING on EDIT, and trim START via Touch Strip.
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_DUPLICATE", true),
            Event::PadOn(1, 0.8),
            Event::PadOff(1),
            Event::PadOn(2, 0.8),
            Event::PadOff(2),
            Event::Button("BUTTON_DUPLICATE", false),
            Event::Button("BUTTON_SELECT", true),
            Event::PadOn(2, 0.8),
            Event::PadOff(2),
            Event::Button("BUTTON_SELECT", false),
        ],
    );
    assert_eq!(app.sound, 1, "Sound 2 is focused after duplication");
    press(&mut app, "BUTTON_SAMPLING");
    app.update_sampling();
    assert_eq!(app.sampling.tab, 1, "SAMPLING opens straight onto EDIT tab when a sample is loaded");

    // Slide Touch Strip right to zoom waveform in, then turn Encoder to adjust Sound 2's START endpoint; Sound 1 remains untouched at 0..44099!
    run(&mut app, vec![Event::Strip(0, 0.25), Event::Strip(1, 0.75), Event::Strip(2, 0.75)]);
    app.update_sampling();
    assert!(app.sampling.view.is_some_and(|(a, b)| b - a < 44_100.0), "Touch Strip slide right zooms waveform in: {:?}", app.sampling.view);
    run(&mut app, vec![Event::EncoderTurn(4)]);
    app.update_sampling();
    {
        let doc = app.doc.as_ref().unwrap().borrow();
        let snd1 = &doc.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0];
        let snd2 = &doc.project().groups[0].sounds[1].sampler.as_ref().unwrap().zones[0];
        assert_eq!(snd1.play_range, (0, 44099), "original Pad 1 endpoints stay untouched");
        assert!(
            snd2.play_range.0 > 0 && snd2.play_range.0 < 44099,
            "duplicated Pad 2 START trimmed independently via Encoder: {:?}",
            snd2.play_range
        );
    }

    // 2. Focus Sound 1, switch to SLICE tab, set Split=4 & ApplyTo=Group, prehear Slice 2, and APPLY CHOPS!
    run(
        &mut app,
        vec![
            Event::Button("BUTTON_SELECT", true),
            Event::PadOn(1, 0.8),
            Event::PadOff(1),
            Event::Button("BUTTON_SELECT", false),
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_RIGHT", true),
            Event::Button("BUTTON_RIGHT", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    app.update_sampling();
    assert_eq!(app.sampling.tab, 2, "SLICE tab open");

    // Set Slice.Split -> 4 slices and Slice.To -> Group
    let v = app.surface_view().sampling;
    let split = v.slice.iter().position(|k| k.key == "Slice.Split").unwrap();
    let four =
        (v.slice[split].min as usize..=v.slice[split].max as usize).find(|&i| crate::layout::sampling::SPLIT_COUNTS[i] == 4).unwrap();
    let to_key = v.slice.iter().position(|k| k.key == "Slice.To").unwrap();
    app.surface_act(deckard_surface::Action::SamplingKnob { page: 0, knob: split, value: four as f64 });
    app.surface_act(deckard_surface::Action::SamplingKnob { page: 0, knob: to_key, value: 1.0 }); // Group
    app.update_sampling();
    assert_eq!(app.sampling.slices.len(), 4);

    // Hit Pad 2 to prehear Slice 2, then press SHIFT + ENCODER_PRESS to export chops to a new Group!
    let groups_before = app.doc.as_ref().unwrap().borrow().project().groups.len();
    run(
        &mut app,
        vec![
            Event::PadOn(2, 0.8),
            Event::PadOff(2),
            Event::Button("BUTTON_SHIFT", true),
            Event::Button("BUTTON_ENCODER_PRESS", true),
            Event::Button("BUTTON_ENCODER_PRESS", false),
            Event::Button("BUTTON_SHIFT", false),
        ],
    );
    let doc = app.doc.as_ref().unwrap().borrow();
    assert_eq!(doc.project().groups.len(), groups_before + 1, "exported 4 chops onto a new Group's pads");
    let chop_grp = &doc.project().groups[groups_before];
    assert_eq!(chop_grp.sounds[0].sampler.as_ref().unwrap().zones[0].play_range.0, 0);
    assert!(chop_grp.sounds[1].sampler.as_ref().unwrap().zones[0].play_range.0 > 0);
}
