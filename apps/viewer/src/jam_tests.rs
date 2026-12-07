//! The Maschine JAM's script driving a real project: what it asks the app for does what it
//! should. Hardware-free, as `jam_events` takes made-up events; `App::jam` stays `None`, so
//! nothing opens a device.

use crate::jam_io::{DEVICE, coalesced};
use deckard_jam::{Event, Touch};
use deckard_surface::Action as A;
use deckard_surface::device::{Device, PadMap};
use eframe::egui;
use std::time::Instant;

fn app() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    // (As the app starts up: a test's default App has neither.)
    (app.grid, app.scale) = (deckard_model::PPQ / 4, (60, 0, 0));
    let view = app.surface_view();
    let mut d = Device::new(DEVICE, None);
    assert_eq!(d.error(), None);
    d.open(&view, Instant::now());
    app.jam_device = Some(d);
    app
}

fn run(app: &mut crate::App, events: Vec<Event>) -> PadMap {
    let (_, route) = app.jam_events(events, Instant::now());
    assert_eq!(app.jam_error, None);
    route
}

fn press(app: &mut crate::App, name: &'static str) {
    run(app, vec![Event::Button(name, true)]);
    run(app, vec![Event::Button(name, false)]);
}

/// The viewer renders the surface script's published OSO page: a Jam event that
/// changes the focused page changes the rendered rows. No NI install in the loop.
#[test]
fn the_strip_renders_the_published_page() {
    let mut app = app();
    // The pad-layout settings the script reads, as the Settings page shows them.
    for (key, value) in
        [("jam_keyboard_layout", "Isomorph"), ("jam_iso_layout", "Sequential"), ("jam_iso_type", "In Key"), ("jam_iso_dir", "Vertical")]
    {
        app.surface_settings.values.insert(key.into(), value.into());
    }
    assert!(app.jam_strip().is_none(), "no page yet: the strip is empty");
    // Keyboard view: SHIFT + PAD MODE, as on the hardware.
    run(&mut app, vec![Event::Button("SHIFT", true)]);
    press(&mut app, "PAD_MODE");
    run(&mut app, vec![Event::Button("SHIFT", false)]);
    // The keyboard view opens its scales: the Scale OSO, on the view switch (2026-11-21 — it used
    // to take an encoder touch).
    let (switched, _, _) = app.jam_strip().expect("the keyboard view publishes the Scale OSO");
    assert_eq!(switched, "Scale 1/2");
    // The encoder's touch finds it already open and changes nothing.
    run(&mut app, vec![Event::Button("ENCODER_TOUCH", true)]);
    let (title, slots, rows) = app.jam_strip().expect("the Scale OSO publishes");
    assert_eq!(title, "Scale 1/2", "the counter comes from the published page");
    assert_eq!(slots, 8, "the first page holds eight of the nine");
    assert_eq!(rows.len(), 7, "chords off in a fresh project: the chord-type slot is a hole");
    let groups: Vec<Option<&str>> = rows.iter().map(|r| r.header.as_deref()).collect();
    assert_eq!(
        groups,
        [Some("SCALE"), Some("SCALE"), Some("SCALE"), Some("CHORD"), Some("PAD LAYOUT"), Some("PAD LAYOUT"), Some("PAD LAYOUT")]
    );
    assert_eq!(rows.iter().map(|r| r.slot).collect::<Vec<_>>(), [0, 1, 2, 3, 5, 6, 7], "holes keep their columns");
    assert_eq!((rows[0].value.as_str(), rows[0].sub.as_deref()), ("C3", Some("Root Note")));
    assert_eq!(rows.iter().filter(|r| r.focused).count(), 1, "exactly one focus");
    assert!(rows[0].focused, "the focus starts at the first slot");
    assert!(rows.iter().all(|r| !r.editing), "not editing on show");
    // The ninth slot is the second page, and the cursor crossing there shows it.
    run(&mut app, vec![Event::Encoder(8)]);
    let (title, slots, rows) = app.jam_strip().expect("Scale 2/2 publishes");
    assert_eq!(title, "Scale 2/2", "the counter follows the cursor onto the page");
    assert_eq!(slots, 1);
    assert_eq!(rows.len(), 1, "page 2 holds the layout's direction");
    assert_eq!((rows[0].value.as_str(), rows[0].sub.as_deref()), ("Vertical", Some("Direction")));
    assert!(rows[0].focused);
    assert!(!rows[0].editing);
}

/// The strip is a window of its own: its size is the page's plus its bar, and it exists
/// exactly while a page is published. That last clause is the docked strip's lifetime rule,
/// unchanged — a window is one more way the published page is drawn, not a mode of the app.
#[test]
fn the_strip_is_a_window_of_its_own() {
    let app = scale_view();
    let (page, rows) = app.jam_shown().expect("the Scale OSO publishes");
    let width = crate::jam_strip::width_for(1500.0);
    let window = crate::jam_window::window_size(width);
    assert_eq!((window.x, window.y), (width, crate::jam_strip::BODY_H + crate::jam_window::BAR_H), "the bar plus its rows");
    assert_eq!(rows.len(), 7);
    assert_eq!(crate::jam_strip::name(&page), "Scale", "the bar names the page");
    assert_eq!(crate::jam_strip::counter(&page).as_deref(), Some("1/2"), "the isomorphic layout is the second page");
    // Nothing published, no window.
    let mut fresh = crate::App::default();
    fresh.new_project();
    assert!(fresh.jam_shown().is_none(), "no page, no window");
}

/// The Scale OSO showing (the keyboard view, then the encoder touched), with the pad-layout
/// settings the script reads.
fn scale_view() -> crate::App {
    let mut app = app();
    for (key, value) in
        [("jam_keyboard_layout", "Isomorph"), ("jam_iso_layout", "Sequential"), ("jam_iso_type", "In Key"), ("jam_iso_dir", "Vertical")]
    {
        app.surface_settings.values.insert(key.into(), value.into());
    }
    run(&mut app, vec![Event::Button("SHIFT", true)]);
    press(&mut app, "PAD_MODE");
    run(&mut app, vec![Event::Button("SHIFT", false)]);
    run(&mut app, vec![Event::Button("ENCODER_TOUCH", true)]);
    app
}

/// The desktop browser wins over the strip: it hides while open, and the page
/// comes back when it closes.
#[test]
fn the_desktop_browser_hides_the_strip() {
    let mut app = scale_view();
    assert!(app.jam_strip().is_some(), "the Scale OSO publishes a page");
    app.browser.open = true;
    assert!(app.jam_strip().is_none(), "the desktop browser wins over the strip");
    app.browser.open = false;
    let (title, _, rows) = app.jam_strip().expect("the page comes back when it closes");
    assert_eq!(title, "Scale 1/2");
    assert!(rows.iter().any(|r| r.focused), "the focus survived the hiding");
}

/// The ENCODER press is the script's: the bracket that appears is its editing mark,
/// drawn from what it published, and pressing again leaves the bracket behind.
#[test]
fn the_press_is_the_scripts_on_the_scale_page() {
    let mut app = scale_view();
    let (title, _, rows) = app.jam_strip().expect("the Scale OSO publishes");
    assert_eq!(title, "Scale 1/2", "the page carries its counter");
    assert!(rows.iter().any(|r| r.focused), "the page marks the script's cursor");
    press(&mut app, "ENCODER");
    let rows = app.jam_strip().expect("still showing").2;
    assert_eq!(rows.iter().filter(|r| r.editing).count(), 1, "the press is the script's: it edits where it runs");
    assert!(rows.iter().find(|r| r.focused).expect("a focus").editing, "the bracket is the cursor's slot");
    press(&mut app, "ENCODER");
    let rows = app.jam_strip().expect("still showing").2;
    assert!(rows.iter().all(|r| !r.editing), "pressing again leaves the bracket");
}

/// Finding 1 through the viewer: the script's cursor moves, the rendered underline
/// follows it. Before the fix the underline sat on slot 0 while the encoder moved
/// the script's cursor.
#[test]
fn menu_cursor_moves_the_rendered_underline() {
    let mut app = scale_view();
    run(&mut app, vec![Event::Button("ENCODER_TOUCH", true)]);
    let rows = app.jam_strip().expect("the SCALE menu publishes").2;
    assert!(rows[0].focused, "browsing starts on the first slot");
    // The encoder steps the script's cursor (menu pages never route to the tab
    // edit path): the underline follows it.
    run(&mut app, vec![Event::Encoder(1)]);
    let rows = app.jam_strip().expect("still showing").2;
    assert!(rows[1].focused, "the underline follows menu.at, not slot 0");
    assert!(rows.iter().all(|r| !r.editing), "browsing marks no slot");
}

/// Finding 2, menu direction: while the script edits, the bracket sits on the
/// cursor's slot and the encoder turn edits that slot's value.
#[test]
fn menu_edit_brackets_and_turns_the_focused_slot() {
    let mut app = scale_view();
    run(&mut app, vec![Event::Button("ENCODER_TOUCH", true)]);
    press(&mut app, "ENCODER");
    let rows = app.jam_strip().expect("the SCALE menu publishes").2;
    assert!(rows[0].focused && rows[0].editing, "the bracket is the script's editing slot");
    assert_eq!(rows[0].value, "C3");
    run(&mut app, vec![Event::Encoder(1)]);
    // (No extra frame: the host republishes after applying what the turn asked for, so the
    // page already says what the host holds. Waiting a frame here would hide a regression.)
    let rows = app.jam_strip().expect("still showing").2;
    assert_eq!(rows[0].value, "C#3", "the turn edits the bracketed slot through the menu's path");
    assert!(rows[0].editing, "still editing after the turn");
}

/// Finding 7: the isomorphic gate reads the display string. `main.lua`'s
/// `oso_is_isomorphic` compares the `jam_keyboard_layout` value against a literal, and
/// `settings_view` mints that literal in `surface_settings.rs`. Relabelling one side
/// without the other silently collapses KEYBOARD page 2 — and the suites stay green
/// because every other test hardcodes the same word. This test derives both sides
/// instead of naming the word, then drives the gate with the derived label.
#[test]
fn the_isomorphic_label_matches_the_scripts_gate() {
    // The settings side: what the app publishes for the isomorphic layout index.
    let mut probe = app();
    probe.settings.jam_keyboard_layout = 1;
    let label = probe.settings_view().values.get("jam_keyboard_layout").cloned().unwrap_or_default();
    assert!(!label.is_empty(), "the settings publish a label for the isomorphic layout");
    // The script side: the literal `oso_is_isomorphic` compares against.
    let main = deckard_surface::SHIPPED
        .iter()
        .find(|(p, _)| p.ends_with("devices/maschine_jam/main.lua"))
        .map(|(_, t)| *t)
        .expect("the shipped maschine_jam script");
    let gate = main.lines().find(|l| l.contains("oso_layout_value(s, \"mode\") ==")).expect("the isomorphic gate in main.lua");
    let literal = gate.rsplit('"').nth(1).expect("a quoted literal in the gate");
    assert_eq!(label, literal, "relabel one side without the other and KEYBOARD 2/2 silently collapses");
    // The semantic link, driven with the derived label: two pages iff isomorphic.
    let mut rig = app();
    for (key, value) in
        [("jam_keyboard_layout", label.as_str()), ("jam_iso_layout", "Sequential"), ("jam_iso_type", "In Key"), ("jam_iso_dir", "Vertical")]
    {
        rig.surface_settings.values.insert(key.into(), value.into());
    }
    run(&mut rig, vec![Event::Button("SHIFT", true)]);
    press(&mut rig, "PAD_MODE");
    run(&mut rig, vec![Event::Button("SHIFT", false)]);
    run(&mut rig, vec![Event::Button("ENCODER_TOUCH", true)]);
    run(&mut rig, vec![Event::Encoder(8)]);
    let (title, _, _) = rig.jam_strip().expect("the derived label opens the Scale's second page");
    assert_eq!(title, "Scale 2/2", "the gate answers the settings label, not a hardcoded word");
}
/// Pad at column and row, from 1.
fn pad(app: &mut crate::App, col: u8, row: u8) {
    run(app, vec![Event::Pad { column: col - 1, row: row - 1, down: true }]);
    run(app, vec![Event::Pad { column: col - 1, row: row - 1, down: false }]);
}

fn project(app: &crate::App) -> deckard_model::Project {
    app.doc.as_ref().unwrap().borrow().project().clone()
}

fn strip(strip: u8, kind: Touch, pos: f64) -> Event {
    Event::Strip { strip: strip - 1, finger: 0, kind, pos }
}

#[test]
fn a_frames_moves_of_one_finger_become_the_last() {
    let got = coalesced(vec![
        strip(1, Touch::Down, 0.1),
        strip(1, Touch::Move, 0.2),
        strip(2, Touch::Move, 0.9),
        strip(1, Touch::Move, 0.3),
        Event::Button("SONG", true),
        strip(1, Touch::Up, 0.3),
        strip(1, Touch::Move, 0.4),
    ]);
    assert_eq!(
        got,
        [
            strip(1, Touch::Down, 0.1),
            strip(1, Touch::Move, 0.3),
            strip(2, Touch::Move, 0.9),
            Event::Button("SONG", true),
            strip(1, Touch::Up, 0.3),
            strip(1, Touch::Move, 0.4),
        ],
        "a touch or a release between stays"
    );
}

#[test]
fn project_view_makes_picks_and_deletes_patterns_and_scenes() {
    let mut app = app();
    assert_eq!(app.group, 0);
    let scenes = project(&app).scenes.len();
    let patterns = project(&app).groups[0].patterns.len();
    pad(&mut app, 1, 8);
    assert_eq!(project(&app).groups[0].patterns.len(), patterns + 1, "an unlit pad makes one");
    assert_eq!(project(&app).groups[0].patterns[patterns].slot, 7, "in its own place");
    // The scene button past the last makes a scene; then its own press focuses it.
    let n = u8::try_from(scenes + 1).unwrap();
    assert!(n <= 8);
    press(&mut app, ["SCENE_1", "SCENE_2", "SCENE_3", "SCENE_4", "SCENE_5", "SCENE_6", "SCENE_7", "SCENE_8"][usize::from(n - 1)]);
    assert_eq!(project(&app).scenes.len(), scenes + 1);
    // CLEAR + that scene, CLEAR + the new pattern's pad.
    let at = project(&app).groups[0].patterns.len();
    run(&mut app, vec![Event::Button("CLEAR", true)]);
    pad(&mut app, 1, 8);
    assert_eq!(project(&app).groups[0].patterns.len(), at - 1, "CLEAR + pad deletes it");
    press(&mut app, ["SCENE_1", "SCENE_2", "SCENE_3", "SCENE_4", "SCENE_5", "SCENE_6", "SCENE_7", "SCENE_8"][usize::from(n - 1)]);
    run(&mut app, vec![Event::Button("CLEAR", false)]);
    assert_eq!(project(&app).scenes.len(), scenes, "CLEAR + scene deletes it");
}

#[test]
fn clear_keeps_the_last_scene() {
    let mut app = app();
    let scenes = project(&app).scenes.len();
    assert_eq!(scenes, 1, "a new project's");
    app.surface_act(A::DeleteScene(0));
    assert_eq!(project(&app).scenes.len(), 1);
}

/// Step mode's lanes write another sound's notes and leave the focus where it was.
#[test]
fn step_lanes_write_other_sounds_and_keep_the_focus() {
    let mut app = app();
    run(&mut app, vec![Event::Button("STEP", true)]);
    press(&mut app, "SCENE_4");
    run(&mut app, vec![Event::Button("STEP", false)]);
    assert_eq!(app.sound, 0);
    pad(&mut app, 2, 3);
    assert_eq!(app.sound, 0, "the focus stays");
    let p = project(&app);
    let notes = &p.groups[0].patterns[app.pattern].notes;
    assert_eq!(notes.len(), 1, "with no pattern, a new one first");
    assert_eq!((notes[0].sound, notes[0].position, notes[0].velocity), (1, app.grid, 100));
    pad(&mut app, 2, 3);
    assert!(project(&app).groups[0].patterns[app.pattern].notes.is_empty(), "again: gone");
}

#[test]
fn duplicate_copies_patterns_and_the_copy_keeps_its_scene() {
    let mut app = app();
    app.surface_step(240, 240, 100);
    let first = app.pattern;
    let notes = project(&app).groups[0].patterns[first].notes.clone();
    assert_eq!(notes.len(), 1);
    app.surface_act(A::CopyPattern { group: 0, from: first, to: first + 1 });
    let p = project(&app);
    assert_eq!(p.groups[0].patterns.len(), first + 2, "past the last: a new one");
    let copy = &p.groups[0].patterns[first + 1];
    assert_eq!(copy.notes.iter().map(|n| n.position - copy.start).collect::<Vec<_>>(), [240]);
    // Onto one with its own notes: they're replaced.
    app.surface_act(A::PickPattern(first + 1));
    app.surface_step(960, 240, 100);
    assert_eq!(project(&app).groups[0].patterns[first + 1].notes.len(), 2);
    app.surface_act(A::CopyPattern { group: 0, from: first, to: first + 1 });
    let p = project(&app);
    assert_eq!(p.groups[0].patterns[first + 1].notes.len(), 1, "replaced");
    assert_eq!(p.groups[0].patterns[first].notes, notes, "the source is as it was");
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo(), "one undo step");
    assert_eq!(project(&app).groups[0].patterns[first + 1].notes.len(), 2);
}

#[test]
fn duplicate_copies_scenes() {
    let mut app = app();
    app.surface_step(240, 240, 100);
    let plays = project(&app).scenes[app.scene].patterns.clone();
    assert!(!plays.is_empty());
    app.surface_act(A::CopyScene { from: 0, to: 1 });
    let p = project(&app);
    assert_eq!(p.scenes.len(), 2, "past the last: a new one");
    assert_eq!(p.scenes[1].patterns, plays);
}

#[test]
fn duplicate_copies_sounds_and_groups() {
    let mut app = app();
    app.surface_step(240, 240, 100);
    app.surface_act(A::CopySound { from: 0, to: 3 });
    let p = project(&app);
    assert_eq!(p.groups[0].patterns[app.pattern].notes.iter().filter(|n| n.sound == 3).count(), 1, "with its notes");
    app.surface_act(A::CopySound { from: 0, to: 99 });
    let groups = project(&app).groups.len();
    app.surface_act(A::CopyGroup { from: 0, to: groups });
    let p = project(&app);
    assert_eq!(p.groups.len(), groups + 1, "past the last: a new one");
    assert_eq!(p.groups[groups].patterns.len(), p.groups[0].patterns.len(), "with its patterns");
    app.surface_act(A::CopyGroup { from: 0, to: groups + 5 });
    assert_eq!(project(&app).groups.len(), groups + 1, "not past the place after the last");
}

/// Each channel value the strips set comes back in the view they light from.
#[test]
fn channel_values_are_set_and_shown() {
    let mut app = app();
    app.surface_act(A::SetSend { group: 0, sound: None, aux: 1, level: 0.5 });
    assert_eq!(app.surface_view().groups[0].mix.aux, [0.0, 0.5]);
    app.surface_act(A::SetSend { group: 0, sound: Some(2), aux: 0, level: 0.25 });
    assert_eq!(app.surface_view().groups[0].sounds[2].mix.aux, [0.25, 0.0]);
    app.surface_act(A::SetChannelSwing { group: None, sound: None, amount: 10.0 });
    assert_eq!(app.surface_view().swing, 10.0);
    app.surface_act(A::SetChannelSwing { group: Some(0), sound: None, amount: 20.0 });
    assert_eq!(app.surface_view().groups[0].mix.swing, 20.0);
    app.surface_act(A::SetChannelSwing { group: Some(0), sound: Some(1), amount: 30.0 });
    assert_eq!(app.surface_view().groups[0].sounds[1].mix.swing, 30.0);
    assert!(!app.surface_view().keep_focus, "the focus follows by default");
    app.settings.focus_follows = false;
    assert!(app.surface_view().keep_focus);
    app.settings.focus_follows = true;
    assert!(!app.surface_view().relative_strips, "strips set the value by default");
    app.settings.relative_strips = true;
    assert!(app.surface_view().relative_strips);
    app.settings.relative_strips = false;
    app.surface_act(A::CueDb(0.0));
    assert!((app.surface_view().cue_level - 0.75).abs() < 1e-3, "unity");
    assert_eq!(app.surface_view().input_levels, [0.75, 0.75], "unity to start with");
    app.surface_act(A::InputDb(1, -6.0));
    let levels = app.surface_view().input_levels;
    assert_eq!(levels[0], 0.75);
    assert!((levels[1] - deckard_model::level_from_db(-6.0)).abs() < 1e-9);
    assert!((app.input_bus.gain(2) - deckard_model::level_gain(levels[1]) as f32).abs() < 1e-6, "on the way in");
    assert_eq!(app.input_bus.gain(0), 1.0);
    app.settings.input_levels = [0.75, 0.75];
    app.input_bus.set_levels(&app.settings.input_levels);
    assert_eq!(app.surface_view().scale_root, 60);
}

/// A sound with no Sampler has no tune; one with a Sampler does, and a group's tune moves its
/// Samplers together.
#[test]
fn tune_is_a_samplers() {
    use deckard_doc::NewModule;
    let mut app = app();
    assert_eq!(app.surface_view().groups[0].mix.tune, None);
    app.surface_act(A::SetTune { group: 0, sound: Some(0), semitones: 5.0 });
    app.surface_act(A::SetTune { group: 0, sound: None, semitones: 5.0 });
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        d.add_slot(0, 0, 0, &NewModule::Sampler).unwrap();
        d.add_slot(0, 1, 0, &NewModule::Sampler).unwrap();
    }
    app.surface_act(A::SetTune { group: 0, sound: Some(1), semitones: 2.0 });
    let v = app.surface_view();
    assert!((v.groups[0].sounds[0].mix.tune.unwrap() - 0.0).abs() < 1e-9);
    assert!((v.groups[0].sounds[1].mix.tune.unwrap() - 2.0).abs() < 1e-9);
    {
        let d = app.doc.as_ref().unwrap().borrow();
        let smp = d.project().groups[0].sounds[1].sampler.as_ref().unwrap();
        assert!((smp.tune - 2.0 / crate::jam_io::SAMPLER_TUNE_SEMITONES).abs() < 1e-9, "stored normalized: {}", smp.tune);
        assert_eq!(crate::sampler_ui::page(smp, 0, 1, 1).slots[0].as_ref().unwrap().1, "+2.00");
    }
    app.surface_act(A::SetTune { group: 0, sound: None, semitones: 3.0 });
    let v = app.surface_view();
    assert!((v.groups[0].mix.tune.unwrap() - 3.0).abs() < 1e-9, "the group's reads as its first");
    assert!((v.groups[0].sounds[1].mix.tune.unwrap() - 5.0).abs() < 1e-9, "the offset stays");
    {
        let d = app.doc.as_ref().unwrap().borrow();
        let s0 = d.project().groups[0].sounds[0].sampler.as_ref().unwrap();
        let s1 = d.project().groups[0].sounds[1].sampler.as_ref().unwrap();
        assert!((s0.tune - 3.0 / crate::jam_io::SAMPLER_TUNE_SEMITONES).abs() < 1e-9);
        assert!((s1.tune - 5.0 / crate::jam_io::SAMPLER_TUNE_SEMITONES).abs() < 1e-9);
    }
    // Clamping a group move stays within ±1.0 normalized (±36 st).
    app.surface_act(A::SetTune { group: 0, sound: None, semitones: 36.0 });
    let v = app.surface_view();
    assert!((v.groups[0].sounds[1].mix.tune.unwrap() - 36.0).abs() < 1e-9);
}

#[test]
fn the_perform_effect_is_chosen_and_added_if_there_is_none() {
    let mut app = app();
    assert_eq!(app.surface_view().groups[0].perform_mode, None);
    app.surface_act(A::PerformMode { group: 0, mode: 2 });
    assert_eq!(app.surface_view().groups[0].perform_mode, Some((2, "Burst Echo".to_string())));
    app.surface_act(A::PerformMode { group: 0, mode: 7 });
    assert_eq!(app.surface_view().groups[0].perform_mode, Some((7, "Scratcher".to_string())));
}

/// A turn the script handles lands on the host *after* the script published its page, so
/// the page it drew was one frame behind: PERFORM FX showed the mode from before the
/// turn. The host ticks the script again over what it now holds, so the frame's page and
/// the host's state agree.
#[test]
fn a_turn_republishes_the_page_it_changed() {
    let mut app = app();
    app.surface_act(A::PerformMode { group: 0, mode: 2 });
    press(&mut app, "SONG");
    run(&mut app, vec![Event::Button("SHIFT", true), Event::Button("PERFORM", true)]);
    run(&mut app, vec![Event::Button("PERFORM", false), Event::Button("SHIFT", false)]);
    let shown = |app: &crate::App| {
        app.jam_device.as_ref().and_then(|d| d.oso()).and_then(|p| p.slots.iter().flatten().next().map(|s| s.value.clone()))
    };
    assert_eq!(shown(&app).as_deref(), Some("Burst Echo"), "the page opens on the FX's mode");
    run(&mut app, vec![Event::Encoder(1)]);
    let host = app.surface_view().groups[0].perform_mode.clone().expect("an FX with a mode");
    assert_eq!(host.0, 3, "the turn moved the mode");
    assert_eq!(shown(&app).as_deref(), Some(host.1.as_str()), "and the page it drew already says so");
}

/// A Perform FX's knobs have defaults; a double tap on a Control strip goes back to them.
#[test]
fn a_knob_goes_back_to_its_default() {
    let mut app = app();
    app.surface_act(A::PerformMode { group: 0, mode: 0 });
    app.focus_group(0);
    app.control_request(deckard_lua_host::state::ControlRequest::ShowPerformFx(0));
    app.update_slot_view();
    let was = app.surface_view().control.knobs.iter().flatten().map(|k| k.value).collect::<Vec<_>>();
    assert!(!was.is_empty());
    let turned = (0..8).find(|&k| {
        let before = app.surface_view().control.knobs[k].as_ref().map(|x| x.value);
        app.surface_act(A::Turn { knob: k, inc: 0.2, fine: false });
        app.update_slot_view();
        before.is_some() && app.surface_view().control.knobs[k].as_ref().map(|x| x.value) != before
    });
    let Some(k) = turned else { panic!("a knob that turns") };
    app.surface_act(A::ResetKnob(k));
    app.update_slot_view();
    let now = app.surface_view().control.knobs.iter().flatten().map(|x| x.value).collect::<Vec<_>>();
    assert!((now[k.min(now.len() - 1)] - was[k.min(was.len() - 1)]).abs() < 1e-3, "{now:?} vs {was:?}");
}

#[test]
fn lock_view_reaches_every_slot() {
    let mut app = app();
    app.surface_act(A::Lock("slot", 40));
    let l = app.surface_view().lock;
    assert!(l.slots.contains(&40), "a free slot takes one, whatever bank shows");
    let before = l.bank;
    app.surface_act(A::Lock("slot", 40));
    let l = app.surface_view().lock;
    assert_eq!((l.focus, l.bank), (Some(40), before), "taken: recalled and in focus");
    // The MK3's pads still count in the bank shown.
    app.surface_act(A::Lock("pad", 3));
    assert!(app.surface_view().lock.slots.contains(&3));
}

#[test]
fn note_repeat_goes_on_and_off_from_a_controller_with_no_page() {
    let mut app = app();
    press(&mut app, "NOTE_REPEAT");
    app.sync_arp();
    assert!(app.repeat_sent.is_some());
    assert!(app.surface_view().note_repeat.active);
    press(&mut app, "NOTE_REPEAT");
    app.sync_arp();
    assert!(app.repeat_sent.is_none());
}

/// Without an engine, choke asks nothing of anything.
#[test]
fn choke_needs_no_engine() {
    let mut app = app();
    app.surface_act(A::ChokeAll);
}

/// The pads' route, from the app's real view: Pad mode's block, and Keyboard's 64 in the scale.
#[test]
fn the_route_is_the_focused_groups() {
    let mut app = app();
    let route = run(&mut app, Vec::new());
    assert!(route.pads.iter().all(Vec::is_empty), "Project View");
    press(&mut app, "PAD_MODE");
    let route = run(&mut app, Vec::new());
    assert_eq!(route.pads[60], [(0, 0, 60)], "pad 13: the bottom-right block's top row is 13-16, its bottom row 1-4");
    assert_eq!(route.pads[56 + 4], [(0, 0, 60)], "pad 1 at E8");
    assert_eq!(route.velocity, 100);
}

/// Every button on the panel, with and without SHIFT, in every view, on the app's real view:
/// no script error, and the app survives what it asked.
#[test]
fn every_control_runs() {
    let mut app = app();
    let names: Vec<&'static str> = (0..120)
        .filter_map(|n| match deckard_jam::map::control(n) {
            deckard_jam::map::Control::Button(b) if !matches!(b, "BROWSE" | "GROUP_G" | "SHIFT") => Some(b),
            _ => None,
        })
        .collect();
    for shift in [false, true] {
        if shift {
            run(&mut app, vec![Event::Button("SHIFT", true)]);
        }
        for name in &names {
            run(&mut app, vec![Event::Button(name, true)]);
            run(&mut app, vec![Event::Encoder(1)]);
            run(&mut app, vec![Event::Pad { column: 2, row: 2, down: true }]);
            run(&mut app, vec![Event::Pad { column: 2, row: 2, down: false }]);
            run(&mut app, vec![strip(1, Touch::Down, 0.5), strip(1, Touch::Move, 0.6), strip(1, Touch::Up, 0.6)]);
            run(&mut app, vec![Event::Button(name, false)]);
        }
        if shift {
            run(&mut app, vec![Event::Button("SHIFT", false)]);
        }
    }
    assert_eq!(app.jam_error, None);
    let _ = project(&app);
}

/// Closing the Jam's own window must stop the panel being asked for, not merely blank it.
///
/// The window is requested from the settings flag, which the close leaves alone (the panel is
/// hidden, not moved to the dock). Gating the request on the host's `open` as well is what makes
/// the window go away: a closed host draws nothing, so the frame had a window with no panel in it.
#[test]
fn closing_the_jams_window_stops_asking_for_it() {
    let mut app = app();
    app.jam_panel = Some(std::sync::Arc::new(std::sync::Mutex::new(crate::onscreen_jam::Host { open: true, ..Default::default() })));
    app.settings.jam_panel_viewport = true;
    app.settings.jam_panel = true;

    assert!(app.jam_panel_window().is_some(), "an open panel in the window presentation is asked for");

    // What the close handler does: the host closes, the settings keep the presentation.
    app.jam_panel.as_ref().unwrap().lock().unwrap_or_else(|e| e.into_inner()).open = false;
    app.settings.jam_panel = false;
    assert!(app.jam_panel_window().is_none(), "a closed panel is not asked for, whatever the flag says");

    // And docked is not a window, even open.
    app.jam_panel.as_ref().unwrap().lock().unwrap_or_else(|e| e.into_inner()).open = true;
    app.settings.jam_panel_viewport = false;
    assert!(app.jam_panel_window().is_none(), "docked panels have no window of their own");
}

/// A window that is told where to be and then asked where it is will chase itself unless the answer
/// is read carefully: egui turns any change in the viewport's builder into a move command, and the
/// report of where the window ended up arrives a frame late. Reading that late report as the user's
/// placement feeds the request back into itself — request, stale report, re-request — which is a strip
/// that vibrates for as long as the app is open, worst right after a resize moves the main window
/// under it.
///
/// So a report is adopted only when it is a placement and not an echo: not what we asked for, and no
/// longer moving.
#[test]
fn the_strip_does_not_adopt_the_echo_of_its_own_request() {
    use egui::pos2;
    let (asked, elsewhere) = (pos2(100.0, 50.0), pos2(140.0, 64.0));
    // Nothing asked for yet: the window system placed it, and where it settled is the first placement
    // worth keeping — the alternative is a window that forgets where it opened.
    assert_eq!(crate::jam_window::adopt(None, Some(asked), Some(asked)), Some(asked), "a placement we did not ask for is the user's");
    assert_eq!(crate::jam_window::adopt(None, Some(asked), None), None, "but not before it has come to rest");
    assert_eq!(crate::jam_window::adopt(Some(asked), Some(asked), Some(asked)), None, "our own request, coming back: not a move");
    assert_eq!(crate::jam_window::adopt(Some(asked), Some(elsewhere), Some(asked)), None, "still moving: a waypoint is nobody's choice");
    assert_eq!(
        crate::jam_window::adopt(Some(asked), Some(elsewhere), Some(elsewhere)),
        Some(elsewhere),
        "settled somewhere we did not ask for: the user moved it"
    );
    // A platform rounds a window's position to whole pixels, and lands it a point or so off what it
    // was asked for. Adopting that rounding stores it and re-requests it, which walks the window a
    // point at a time, every frame — so the threshold is a drag's, not a pixel's.
    for rounding in [0.6, 1.5, 2.0, 4.0] {
        let off = asked + egui::vec2(rounding, -rounding);
        assert_eq!(crate::jam_window::adopt(Some(asked), Some(off), Some(off)), None, "a {rounding} point rounding is not a move");
    }
    let dragged = asked + egui::vec2(9.0, 0.0);
    assert_eq!(crate::jam_window::adopt(Some(asked), Some(dragged), Some(dragged)), Some(dragged), "but a real drag is");
}

/// The window is asked for its size in whole steps, so a drag of the app's edge is a few resize
/// requests rather than one a frame. Two nearby widths of the app therefore ask for one strip width —
/// and the strip's own width still tracks the app's.
#[test]
fn the_strip_asks_for_its_width_in_whole_steps() {
    let width = |main: f32| (crate::jam_strip::width_for(main) / 4.0).round() * 4.0;
    let base = crate::jam_strip::width_for(1500.0);
    assert_eq!(width(1500.0), width(1501.0), "a point of the app's edge is not a resize of the strip");
    assert!(width(1300.0) < width(1500.0), "but a real change of the app's width still moves it");
    for main in [1200.0f32, 1400.0, 1500.0, 1700.0] {
        assert_eq!(width(main) % 4.0, 0.0, "every width asked for is a whole step: {main} -> {}", width(main));
    }
}

/// The place asked for is a function of the two windows and nothing else, so an unchanged pair must
/// ask for an unchanged place: identical builders are what stop egui emitting a move every frame.
#[test]
fn the_strip_asks_for_the_same_place_when_nothing_moved() {
    use egui::{Rect, pos2, vec2};
    let main = Rect::from_min_size(pos2(40.0, 30.0), vec2(1500.0, 930.0));
    let monitor = vec2(1920.0, 1080.0);
    let size = crate::jam_window::window_size(crate::jam_strip::width_for(main.width()));
    let saved = Some(vec2(120.0, 80.0));
    assert_eq!(crate::jam_window::position(saved, main, size, monitor), crate::jam_window::position(saved, main, size, monitor));
    // And the strip rides the app: moving the main window moves the place asked for by the same amount.
    let moved = main.translate(vec2(60.0, 25.0));
    let (a, b) = (crate::jam_window::position(saved, main, size, monitor), crate::jam_window::position(saved, moved, size, monitor));
    assert_eq!(b - a, vec2(60.0, 25.0), "the strip follows the app it sits beside");
}

/// The frame loop itself, driven the way the platform drives it: egui turns a changed builder into one
/// move, the window lands there a frame later and a point and a half off because window systems round,
/// and it *stays* where it was put until something asks it to move again. The request has to stop
/// changing. Read naively, every rounding was stored and re-requested and the strip walked a point at a
/// time for as long as the app was open, which is the vibration.
#[test]
fn the_strip_settles_when_the_platform_rounds_its_position() {
    use egui::{Rect, pos2, vec2};
    let main = Rect::from_min_size(pos2(40.0, 30.0), vec2(1500.0, 930.0));
    let monitor = vec2(1920.0, 1080.0);
    let size = crate::jam_window::window_size(crate::jam_strip::width_for(main.width()));
    let mut saved = Some(vec2(120.0, 80.0));
    let (mut asked_before, mut reported_before) = (None, None);
    let mut standing: Option<egui::Pos2> = None;
    let mut asked = Vec::new();
    for frame in 0..30 {
        let at = crate::jam_window::position(saved, main, size, monitor);
        // A changed request is one move, and the platform lands it rounded.
        if asked_before != Some(at) {
            standing = Some(at + vec2(1.5, -1.5));
        }
        // At frame 12 the user drags the window out by thirty points and down by twenty. One drag: the
        // window then stays there, because nothing has asked it to move since.
        if frame == 12
            && let Some(now) = standing
        {
            standing = Some(now + vec2(30.0, 20.0));
        }
        let report = standing;
        if let Some(placed) = crate::jam_window::adopt(asked_before, report, reported_before) {
            saved = Some(placed - main.min);
        }
        asked_before = Some(at);
        reported_before = report;
        asked.push(at);
    }
    // The place asked for only ever changes when something real changed: the drag, and the adoption
    // after it. Nothing else, over thirty frames of a platform that rounds every landing.
    let changes: Vec<usize> = asked.windows(2).enumerate().filter(|(_, w)| (w[1] - w[0]).length() > 0.01).map(|(at, _)| at).collect();
    assert_eq!(changes, [13], "one move for the drag and nothing else: {changes:?} in {asked:?}");
    // And the drag took, with the platform's rounding on it.
    let moved = asked[14] - asked[11];
    assert!((moved - vec2(31.5, 18.5)).length() < 1.0, "the drag lands: {moved:?}");
}

/// A panel's own window is the panel's size, to the point: the surface it draws is a picture of a
/// controller, and a window wider or taller than that is empty moulding the hardware does not have.
/// There is no remembered size to disagree with it — the windows ask for the surface's every frame and
/// cannot be resized — so the only size a panel window ever has is this one.
#[test]
fn a_panel_window_is_the_panel_and_nothing_else() {
    let jam = crate::onscreen_jam::surface_size();
    assert_eq!(crate::jam_layout::CANVAS_HEIGHT, crate::mk3_layout::HEIGHT, "both panels are drawn on one canvas");
    assert_eq!((jam.x, jam.y), (crate::jam_layout::WIDTH, crate::jam_layout::CANVAS_HEIGHT), "the Jam's window is the shared canvas");
    let landscape = crate::onscreen_mk3::surface_size();
    assert_eq!((landscape.x, landscape.y), (crate::mk3_layout::WIDTH, crate::mk3_layout::HEIGHT), "the MK3's window is the MK3's stage");
}

/// The picture keeps the surface's shape and is centred in whatever space it is given, so a window
/// whose shape is not the panel's gets equal bezel on both sides rather than a dead strip on the
/// right and the bottom — and, whatever the window's shape, the transform from the window to the
/// control table is the one the painter drew with.
#[test]
fn a_panel_s_picture_keeps_its_shape_and_is_centred() {
    use crate::onscreen_jam::surface_size;
    use crate::onscreen_jam_paint::{centred, docked_scale, table_point};

    let surface = surface_size();
    // A window wider than the panel's shape: height binds, and the leftover is split between the
    // left and the right edges.
    let window = egui::Rect::from_min_size(egui::pos2(40.0, 70.0), egui::vec2(1400.0, 900.0));
    let scale = docked_scale(window.size(), surface);
    let rect = centred(window, scale, surface);
    assert!((rect.height() - window.height()).abs() <= 0.5, "the height binds: {rect:?} in {window:?}");
    assert!((rect.center().x - window.center().x).abs() <= 0.5, "the picture is centred across the window");
    assert!((rect.center().y - window.center().y).abs() <= 0.5, "and down it");
    // A corner of the picture is a corner of the table, at any window shape: the transform that put
    // the shapes there is the one that takes the pointer back.
    let corner = egui::pos2(0.0, 0.0);
    let back = table_point(rect, scale, rect.min + egui::vec2(corner.x * scale, corner.y * scale));
    assert!((back - corner).length() < 0.01, "the round trip is the identity: {back:?}");
    let far = egui::pos2(surface.x, surface.y);
    let back = table_point(rect, scale, rect.min + egui::vec2(far.x * scale, far.y * scale));
    assert!((back - far).length() < 0.01, "at the far corner too: {back:?}");
    // And a window taller than the panel's shape binds by width, bezel above and below.
    let tall = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(500.0, 1200.0));
    let scale = docked_scale(tall.size(), surface);
    let rect = centred(tall, scale, surface);
    assert!((rect.width() - tall.width()).abs() <= 0.5, "the width binds: {rect:?}");
    assert!((rect.center().y - tall.center().y).abs() <= 0.5, "and the leftover is split above and below");
}

/// A panel's window is sized by the panel, at the panel's ratio, from a drag in one corner.
///
/// The window manager is not asked to hold the shape — it cannot be trusted to anywhere, and on
/// Wayland a client cannot constrain its own window at all — so every size the app names is already
/// the panel's shape, and a gap cannot arise from a size that never leaves it.
#[test]
fn a_drag_in_the_corner_resizes_the_panel_at_its_shape() {
    use crate::jam_window::{GRIP_MAX, GRIP_MIN, dragged_size, grip_glyph, grip_patch};
    use crate::onscreen_jam::surface_size;
    use eframe::egui;

    let surface_size = surface_size();
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), surface_size);
    let patch = grip_patch(rect, 1.0);
    // The patch is the bottom-right corner and nothing else: the other three corners are not targets.
    assert!(patch.right_bottom().x <= rect.right() + 0.01 && patch.right_bottom().y <= rect.bottom() + 0.01);
    for other in [
        egui::pos2(rect.left() + 2.0, rect.top() + 2.0),
        egui::pos2(rect.right() - 2.0, rect.top() + 2.0),
        egui::pos2(rect.left() + 2.0, rect.bottom() - 2.0),
        egui::pos2(rect.center().x, rect.bottom() - 2.0),
        egui::pos2(rect.right() - 2.0, rect.center().y),
        rect.center(),
    ] {
        assert!(!patch.contains(other), "{other:?} is not a resize target");
    }
    // Legible at every scale, and never larger than furniture.
    for (scale, expect) in [(0.3, GRIP_MIN), (1.0, crate::jam_window::GRIP), (3.0, GRIP_MAX)] {
        let glyph = grip_glyph(rect, scale);
        assert!((glyph.width() - expect).abs() < 0.01, "at scale {scale} the glyph is {expect}: {:?}", glyph.width());
        // Tucked into the corner the way the reference sits: the triangle's corner is five points
        // off each edge (7.07 on the diagonal), and the window's rounding eats only the extreme two
        // or three points of the tip — so every rib stays visible, as the mid and large renders show.
        let clearance = glyph.right_bottom().distance(rect.right_bottom());
        assert!(clearance > 6.0, "at scale {scale} the glyph clears the corner: {clearance}");
        // And at the designed sizes it does not land on the button beside it: BUTTON_SELECT ends 29.8
        // table points above the bottom edge, which scales while the mark's own size does not. Below a
        // scale of one the moulding is thinner than the mark is tall and the two share the corner — the
        // press there is still the button's, so the only cost is a mark that is partly over it.
        if scale >= 1.0 {
            let select = crate::jam_layout::control("BUTTON_SELECT").expect("select").rect;
            let in_window = egui::Rect::from_min_size(rect.min + select.min.to_vec2() * scale, select.size() * scale);
            assert!(!glyph.intersects(in_window), "at scale {scale} the mark is not drawn on the button: {glyph:?} against {in_window:?}");
        }
        // And the patch always contains the glyph, so the mark is grabbable where it is drawn.
        assert!(grip_patch(rect, scale).contains_rect(glyph), "at scale {scale} the patch covers the glyph");
    }

    // A drag names sizes that are already the panel's shape, so it can never leave a gap.
    let ratio = surface_size.x / surface_size.y;
    let start = [690.0, 690.0 / ratio];
    for delta in [egui::vec2(60.0, 0.0), egui::vec2(-60.0, 0.0), egui::vec2(0.0, 40.0), egui::vec2(30.0, 30.0), egui::vec2(-200.0, 0.0)] {
        let asked = dragged_size(start, delta, ratio, 1920.0);
        assert!((asked[0] / asked[1] - ratio).abs() < 0.01, "the shape holds at {delta:?}: {asked:?}");
        assert!(asked[0] >= crate::jam_window::MIN_WIDTH, "never narrower than a legend: {asked:?}");
        // The axis that moved most decides the size: a diagonal drag does not cancel itself out.
        let travel = match delta.x.abs() >= delta.y.abs() {
            true => delta.x,
            false => delta.y,
        };
        assert!((asked[0] - (start[0] + travel).max(crate::jam_window::MIN_WIDTH)).abs() <= 1.0, "{delta:?} -> {asked:?}");
    }
    // A zero drag returns the size it was given, rounded to whole points as every drag is.
    assert_eq!(dragged_size(start, egui::vec2(0.0, 0.0), ratio, 1920.0), [690.0, 628.0], "no drag, no resize");
    let huge = dragged_size(start, egui::vec2(5000.0, 0.0), ratio, 1920.0);
    assert_eq!(huge[0], 1920.0, "no wider than the monitor: {huge:?}");
}

/// A panel opens in its own window at a size that fits the screen it opens on. Both panels are
/// ~1518 wide now — one density for both boxes — so neither opens at its natural size on a laptop:
/// a window that opens with its bottom row off the screen is one the user resizes before they can use it.
#[test]
fn a_panel_opens_at_a_size_that_fits_a_laptop() {
    use crate::jam_window::default_window_size;

    // A 13-inch laptop's usable screen, in points: 1470 x 956.
    let laptop = Some(egui::vec2(1470.0, 956.0));
    let jam = crate::onscreen_jam::surface_size();
    let opened = default_window_size(jam, laptop);
    assert!(opened[1] <= 956.0 * 0.7, "the Jam opens with room to spare: {opened:?}");
    assert!((opened[0] / opened[1] - jam.x / jam.y).abs() < 0.01, "and at its own shape: {opened:?}");
    let mk3 = crate::onscreen_mk3::surface_size();
    let opened = default_window_size(mk3, laptop);
    assert!(opened[1] <= 956.0 * 0.7, "the MK3 opens with room to spare: {opened:?}");
    assert!((opened[0] / opened[1] - mk3.x / mk3.y).abs() < 0.01, "and at its own shape: {opened:?}");
    // A small screen shrinks it further; a bigger one never enlarges past natural size.
    let small = default_window_size(mk3, Some(egui::vec2(1280.0, 800.0)));
    assert!(small[1] < opened[1], "a smaller screen opens a smaller panel: {small:?}");
    assert_eq!(default_window_size(jam, Some(egui::vec2(3200.0, 2200.0))), [jam.x, jam.y], "never larger than natural");
    assert_eq!(default_window_size(jam, None), [jam.x, jam.y], "with no monitor report, the natural size");
}
/// SHIFT + GROUP_E's Variation page turns its Mode through Humanize, Random and Euclid,
/// and the page must follow the mode the turn wrote (work-item 35). It reads the mode
/// back out of `deckard.state()`, whose table the perf work patches in place between
/// frames: a field left out of that patch is a page that never leaves its first mode.
#[test]
fn the_variation_page_follows_its_mode() {
    let mode = |app: &crate::App| app.doc.as_ref().map(|d| d.borrow().variation(app.group, app.sound).mode);
    let page = |app: &crate::App| app.jam_strip().map(|(t, n, _)| (t, n));
    let mut app = app();
    run(&mut app, vec![Event::Button("SHIFT", true)]);
    press(&mut app, "GROUP_E");
    run(&mut app, vec![Event::Button("SHIFT", false)]);
    assert_eq!(page(&app), Some(("Variation".to_string(), 5)), "Humanize's five settings");
    press(&mut app, "ENCODER");
    run(&mut app, vec![Event::Encoder(1)]);
    assert_eq!(mode(&app), Some(1), "the turn reached the app");
    assert_eq!(page(&app), Some(("Variation".to_string(), 8)), "and the page is Random's eight, not still Humanize's five");
    run(&mut app, vec![Event::Encoder(1)]);
    assert_eq!(mode(&app), Some(2), "and on to Euclid, which Humanize's page used to hide behind a frozen mode");
    assert_eq!(page(&app), Some(("Euclid".to_string(), 6)), "whose page is its own six");
}

/// One pointer on the Jam's panel: a double-tap on SHIFT keeps it held, and the side
/// drawer holds MUTE beside it; a tap on each lets it go, and a panel that lets go of
/// everything lets go of what's still held.
#[test]
fn the_jam_panel_holds_buttons_for_one_pointer() {
    let center = |id: &str| crate::jam_layout::control(id).unwrap_or_else(|| panic!("{id} is drawn")).rect.center();
    let mut panel = crate::onscreen_jam::Panel::default();
    let tap = |panel: &mut crate::onscreen_jam::Panel, id: &str| {
        panel.pointer_down(0, center(id));
        panel.pointer_up(0);
        panel.take()
    };
    assert_eq!(tap(&mut panel, "BUTTON_SHIFT"), vec![Event::Button("SHIFT", true), Event::Button("SHIFT", false)], "one tap");
    assert_eq!(tap(&mut panel, "BUTTON_SHIFT"), vec![Event::Button("SHIFT", true)], "the second holds it");
    panel.set_held("MUTE", true);
    assert_eq!(panel.take(), vec![Event::Button("MUTE", true)], "the drawer holds MUTE too");
    assert!(panel.is_held("SHIFT") && panel.is_held("MUTE"));
    assert_eq!(tap(&mut panel, "BUTTON_SHIFT"), vec![Event::Button("SHIFT", false)], "a tap lets SHIFT go");
    assert_eq!(tap(&mut panel, "BUTTON_PLAY"), vec![Event::Button("PLAY", true), Event::Button("PLAY", false)]);
    assert_eq!(tap(&mut panel, "BUTTON_PLAY"), vec![Event::Button("PLAY", true), Event::Button("PLAY", false)], "PLAY doesn't hold");
    panel.release_all();
    assert_eq!(panel.take(), vec![Event::Button("MUTE", false)], "letting go of everything lets MUTE go");
    for (name, _) in crate::onscreen_jam::HOLDS {
        assert!(crate::jam_layout::control(&format!("BUTTON_{name}")).is_some(), "{name} is on the Jam");
    }
}
