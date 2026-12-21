use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use super::*;

#[test]
fn defaults_are_only_seeded_once() {
    let dir = tempfile::tempdir().unwrap();
    assert!(seed_settings(dir.path()).unwrap());
    let text = std::fs::read_to_string(dir.path().join("settings.txt")).unwrap();
    assert!(text.contains("buffer_frames = 128") && !text.contains("library_folder") && !text.contains("output_device"));
    std::fs::write(dir.path().join("settings.txt"), "buffer_frames = 256\n").unwrap();
    assert!(!seed_settings(dir.path()).unwrap());
    assert_eq!(std::fs::read_to_string(dir.path().join("settings.txt")).unwrap(), "buffer_frames = 256\n");
}

#[test]
fn seeded_settings_load_as_the_appliance_wants() {
    let dir = tempfile::tempdir().unwrap();
    seed_settings(dir.path()).unwrap();
    let s = crate::settings::Settings::parse(&std::fs::read_to_string(dir.path().join("settings.txt")).unwrap());
    assert_eq!((s.output_device.as_deref(), s.buffer_frames), (None, 128));
    assert!(s.library_folders.is_empty(), "the card's libraries are found as installed ones");
}

fn cards() -> Vec<(String, String, usize)> {
    vec![("Maschine Plus, USB Audio".into(), "Plus".into(), 4), ("UltraLite-mk5, USB Audio".into(), "UltraLitemk5".into(), 22)]
}

#[test]
fn an_external_interface_is_preferred_to_the_built_in_card() {
    assert_eq!(choose_card(&cards(), None).as_deref(), Some("UltraLite-mk5, USB Audio"));
}

#[test]
fn the_built_in_card_is_used_alone() {
    assert_eq!(choose_card(&cards()[..1], None).as_deref(), Some("Maschine Plus, USB Audio"));
}

#[test]
fn a_saved_device_wins_when_connected_and_is_skipped_when_not() {
    assert_eq!(choose_card(&cards(), Some("Plus")).as_deref(), Some("Maschine Plus, USB Audio"));
    assert_eq!(choose_card(&cards(), Some("Gone")).as_deref(), Some("UltraLite-mk5, USB Audio"));
    assert_eq!(choose_card(&[], None), None);
}

/// A video dock's speakers come up beside the interface: the one with more channels
/// is the interface.
#[test]
fn the_external_card_with_the_most_channels_is_chosen() {
    let mut c = cards()[..1].to_vec();
    c.push(("Kensington SD4700P Dual Video D, USB Audio".into(), "D".into(), 2));
    c.push(cards()[1].clone());
    assert_eq!(choose_card(&c, None).as_deref(), Some(MOTU));
    // A saved one still wins.
    assert_eq!(choose_card(&c, Some("D")).as_deref(), Some("Kensington SD4700P Dual Video D, USB Audio"));
}

#[test]
fn the_units_usb_gadget_card_is_not_an_external_interface() {
    let mut c = cards()[..1].to_vec();
    c.push(("USB MASCHINE+, USB MAS+".into(), "MAS".into(), 2));
    assert_eq!(choose_card(&c, None).as_deref(), Some("Maschine Plus, USB Audio"));
}

const PLUS: &str = "Maschine Plus, USB Audio";
const MOTU: &str = "UltraLite-mk5, USB Audio";

#[test]
fn plugging_an_interface_in_switches_to_it() {
    assert_eq!(after_change(&cards()[..1], &cards(), Some(PLUS), None).as_deref(), Some(MOTU));
    // Even over a device chosen in Settings: plugging it in is asking for it.
    assert_eq!(after_change(&cards()[..1], &cards(), Some(PLUS), Some("Plus")).as_deref(), Some(MOTU));
}

#[test]
fn pulling_out_the_interface_in_use_goes_back_to_the_saved_or_built_in_one() {
    assert_eq!(after_change(&cards(), &cards()[..1], Some(MOTU), None).as_deref(), Some(PLUS));
    let mut three = cards();
    three.push(("Scarlett 2i2, USB Audio".into(), "USB".into(), 2));
    let mut left = cards()[..1].to_vec();
    left.push(three[2].clone());
    assert_eq!(after_change(&three, &left, Some(MOTU), Some("USB")).as_deref(), Some("Scarlett 2i2, USB Audio"));
}

#[test]
fn other_changes_leave_the_audio_alone() {
    // Nothing changed.
    assert_eq!(after_change(&cards(), &cards(), Some(MOTU), None), None);
    // An interface that isn't in use went.
    assert_eq!(after_change(&cards(), &cards()[..1], Some(PLUS), Some("Plus")), None);
    // The unit's USB gadget card came: it's no interface.
    let mut gadget = cards()[..1].to_vec();
    gadget.push(("USB MASCHINE+, USB MAS+".into(), "MAS".into(), 2));
    assert_eq!(after_change(&cards()[..1], &gadget, Some(PLUS), None), None);
    // The device in use is named by its ALSA id.
    assert_eq!(after_change(&cards(), &cards(), Some("Plus"), None), None);
}

#[test]
fn the_loop_stops_on_the_stop_flag() {
    let mut app = App::default();
    let ctx = egui::Context::default();
    let stop = AtomicBool::new(true);
    assert!(!step(&mut app, &ctx, &stop));
}

/// The project open now, as a pointer: a new project is another one.
fn doc_id(app: &App) -> usize {
    app.doc.as_ref().map_or(0, |d| std::rc::Rc::as_ptr(d) as usize)
}

/// The controller's FILE commands (NEW, SAVE, LOAD, EXPORT AUDIO) wait in the menu
/// commands, which the window ran: windowless, the loop runs them.
#[test]
fn the_controllers_file_commands_run_without_a_window() {
    let mut h = crate::tests::blank_harness(false);
    let app = h.state_mut();
    let before = doc_id(app);
    app.menu_commands.push(crate::menu::Command::New);
    assert!(step(app, &egui::Context::default(), &AtomicBool::new(false)));
    assert!(app.menu_commands.is_empty());
    assert_ne!(doc_id(app), before, "NEW made a new project");
}

/// The unsaved-changes question is answered on the displays; windowless, the answer is
/// still acted on.
#[test]
fn the_question_is_answered_without_a_window() {
    let mut h = crate::tests::blank_harness(false);
    let app = h.state_mut();
    let before = doc_id(app);
    app.doc.as_ref().unwrap().borrow_mut().mark_unsaved();
    app.confirm = Some(crate::Pending::New);
    app.confirm_choice = Some(1);
    assert!(step(app, &egui::Context::default(), &AtomicBool::new(false)));
    assert!(app.confirm.is_none());
    assert_ne!(doc_id(app), before, "DON'T SAVE: on with NEW");
}

/// The card's libraries are found as installed ones (pictures and previews with them),
/// so those an earlier version listed in the settings leave them; others stay.
#[test]
fn card_libraries_leave_the_settings() {
    let ni = PathBuf::from("/run/media/mmcblk0p1/Native Instruments");
    let listed = vec![ni.join("Deep Matter"), PathBuf::from("/data/My Kits"), ni.join("Aquarius Earth")];
    assert_eq!(crate::appliance::not_on_the_card(std::slice::from_ref(&ni), &listed), [PathBuf::from("/data/My Kits")]);
}

/// A group or sound picked in the browser loads windowless too: the loop takes what the
/// load prepared (the Maschine+ otherwise shows its loading screen for good).
#[test]
fn a_kit_and_a_sound_load_without_a_window() {
    use std::time::{Duration, Instant};
    let (ctx, stop) = (egui::Context::default(), AtomicBool::new(false));
    let (mut app, _dir, item) = crate::preset_load::tests::fixture();
    app.queue_group_load(&item, 0).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.group_load.is_some() {
        assert!(step(&mut app, &ctx, &stop));
        assert!(Instant::now() < deadline, "the kit is still loading: {}", app.status);
    }
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().groups[0].name, item.name);

    let (mut app, _dir, mut item) = crate::preset_load::tests::fixture();
    item.kind = deckard_library::Kind::Sound;
    app.queue_item_load(&item, None).unwrap();
    for _ in 0..4 {
        assert!(step(&mut app, &ctx, &stop));
    }
    assert!(app.item_load.is_none(), "the sound is still loading");
}

/// Switched off or restarted with unsaved changes: nobody was asked about them, so the
/// next start brings them back.
#[test]
fn unsaved_changes_come_back_after_a_power_off() {
    let tmp = tempfile::tempdir().unwrap();
    let app = || App { session_dir: Some(tmp.path().to_path_buf()), ..Default::default() };
    let mut before = app();
    before.new_project();
    before.doc.as_ref().unwrap().borrow_mut().rename(deckard_doc::Target::Project, "Unsaved").unwrap();
    assert!(before.dirty());
    leave(&mut before);

    let mut next = app();
    next.start_project();
    assert_eq!(next.doc.as_ref().unwrap().borrow().project().name, "Unsaved");
    assert!(next.dirty(), "still to be saved");
}

/// NI ACCOUNT's RESTART: the loop ends, systemd starts DECKARD again, and nobody was asked
/// about the unsaved changes: they come back even with AUTO BACKUP off.
#[test]
fn a_restart_asked_for_keeps_unsaved_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let app = || App { session_dir: Some(tmp.path().to_path_buf()), ..Default::default() };
    let mut before = app();
    before.new_project();
    before.settings.auto_backup = false;
    before.doc.as_ref().unwrap().borrow_mut().rename(deckard_doc::Target::Project, "Unsaved").unwrap();
    assert_eq!(exit_code(&before), 0, "switched off, it stays off");
    before.wifi.ni.act(deckard_surface::NiAsk::Restart);
    assert!(!step(&mut before, &egui::Context::default(), &AtomicBool::new(false)));
    assert_ne!(exit_code(&before), 0, "systemd restarts it on a failure only");
    leave(&mut before);

    let mut next = app();
    next.start_project();
    assert_eq!(next.doc.as_ref().unwrap().borrow().project().name, "Unsaved");
}

/// The plug-ins a scan finds are taken up windowless too: the browser offers them.
#[test]
fn scanned_plugins_are_listed_without_a_window() {
    let mut h = crate::tests::blank_harness(false);
    let app = h.state_mut();
    let raum = deckard_plugins::scan::Entry::from_line("VST3\tNative Instruments\tRaum\t0\t/ni/plugins/vst/Raum.vst3\t5653544E").unwrap();
    app.catalog = crate::settings::Catalog::scanned(vec![raum]);
    assert!(step(app, &egui::Context::default(), &AtomicBool::new(false)));
    assert!(!app.catalog.scanning(), "the scan is taken up");
    assert_eq!(app.catalog.entries.len(), 1);
}

/// Recording takes in what the pads played, windowless.
#[test]
fn pads_record_without_a_window() {
    use deckard_engine::Live;
    use std::time::Duration;
    let mut app = App::default();
    app.new_project();
    crate::layout::apply_acts(&mut app, vec![crate::layout::Act::NewPattern(0, 0)]);
    app.set_recording(true, false);
    app.transport_play();
    if !matches!(app.output, Some(Ok(_))) {
        eprintln!("no audio output; skipping");
        return;
    }
    let (ctx, stop) = (egui::Context::default(), AtomicBool::new(false));
    let live = |app: &App, l: Live| {
        if let Some(Ok(out)) = &app.output {
            out.live(l);
        }
    };
    let run = |app: &mut App| (0..8).for_each(|_| assert!(step(app, &ctx, &stop)));
    run(&mut app);
    live(&app, Live::NoteIn { group: 0, sound: 0, pitch: 60, velocity: 100, thru: false });
    std::thread::sleep(Duration::from_millis(100));
    run(&mut app);
    live(&app, Live::NoteRelease { group: 0, sound: 0, pitch: 60 });
    std::thread::sleep(Duration::from_millis(100));
    run(&mut app);
    let notes: usize = app.doc.as_ref().unwrap().borrow().project().groups[0].patterns.iter().map(|p| p.notes.len()).sum();
    app.set_recording(false, false);
    app.stop();
    assert_eq!(notes, 1, "{}", app.status);
}

/// Samples a desktop sent are listed in the browser under your own, by the folder they
/// share: not by the path to it on that computer.
#[test]
fn samples_a_desktop_sent_are_listed() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("Volumes/extended/music");
    for f in ["Waves/saw.wav", "Drums/kick.wav"] {
        std::fs::create_dir_all(music.join(f).parent().unwrap()).unwrap();
        std::fs::write(music.join(f), b"RIFF").unwrap();
    }
    let m = |prefix: &str, to: &std::path::Path| deckard_engine::library::Mirror { prefix: prefix.into(), to: to.into() };
    let roots = crate::appliance::sent_samples(&[m("", dir.path()), m("/run/", &music), m("", &dir.path().join("none"))]);
    assert_eq!(roots.iter().map(|r| r.path.clone()).collect::<Vec<_>>(), [music]);
    assert!(!roots[0].factory);
}
