use super::*;
use std::io::Write;
use std::os::unix::fs::symlink;

fn library(dir: &Path) -> PathBuf {
    let prefix = dir.join("prefix");
    fs::create_dir_all(prefix.join("dosdevices")).unwrap();
    fs::create_dir(prefix.join("drive_c")).unwrap();
    fs::create_dir(dir.join("kits")).unwrap();
    symlink("../drive_c", prefix.join("dosdevices/c:")).unwrap();
    symlink("../..", prefix.join("dosdevices/z:")).unwrap();
    symlink("../../kits", prefix.join("dosdevices/k:")).unwrap();
    prefix
}

fn registration(dir: &Path) -> (Entry, PathBuf) {
    let prefix = library(dir);
    let module = prefix.join("drive_c/Installed.vst3");
    fs::write(&module, b"fixture").unwrap();
    let bundle = dir.join("Battery 4.vst3");
    let win = bundle.join("Contents/x86_64-win");
    fs::create_dir_all(&win).unwrap();
    symlink(&module, win.join("Battery 4.vst3")).unwrap();
    let entry = Entry {
        kind: ScanKind::Vst3,
        vendor: "Native Instruments".into(),
        name: "Battery 4".into(),
        cid: "5653544E426134626174746572792034".into(),
        instrument: true,
        location: bundle.to_str().unwrap().into(),
    };
    (entry, prefix)
}

#[test]
fn selects_exact_registered_module_and_wine_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let (entry, prefix) = registration(dir.path());
    let windows = WineModule::resolve(&entry, None, None).unwrap();
    assert_eq!(windows.prefix, prefix.canonicalize().unwrap());
    assert_eq!(windows.module, "C:\\Installed.vst3");
    assert!(WineModule::resolve(&entry, Some(dir.path().into()), None).is_err());
    let mut wrong = entry.clone();
    wrong.cid = "00112233445566778899001122334455".into();
    assert!(factory_entry(&[wrong]).is_err());
    assert!(factory_entry(&[entry.clone(), entry.clone()]).is_err());
    let wrong = Entry { name: "Lookalike".into(), instrument: false, ..entry.clone() };
    assert_eq!(factory_entry(&[wrong, entry.clone()]).unwrap(), &entry);
}

#[test]
fn maps_unicode_and_respects_specific_drives_and_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let prefix = library(dir.path());
    let kit = dir.path().join("kits/Café Kit.nbkt");
    fs::File::create(&kit).unwrap();
    assert_eq!(mapped_path(&prefix, &kit.canonicalize().unwrap()).unwrap(), "K:\\Café Kit.nbkt");
    assert!(mapped_path(&prefix, Path::new("/unmapped.x")).is_err());
    assert!(mapped_path(&prefix, &dir.path().canonicalize().unwrap().join("kits/not:a:file")).is_err());
}

#[test]
fn v3_state_is_bounded_and_only_success_can_commit() {
    let dir = tempfile::tempdir().unwrap();
    let reply = dir.path().join("reply");
    assert!(read_reply(&reply).is_err());
    fs::File::create(&reply).unwrap().set_len(MAX_STATE + 1).unwrap();
    assert!(read_reply(&reply).unwrap_err().contains("too large"));
    fs::File::create(&reply).unwrap().write_all(b"state").unwrap();
    assert_eq!(read_reply(&reply).unwrap(), b"state");

    let mut command = Command::new("sh");
    command.args(["-c", "exit 11"]);
    let cancel = AtomicBool::new(false);
    assert!(run_command(command, &cancel, Duration::from_secs(2)).unwrap_err().contains("rejected"));
}

#[test]
fn waiting_process_obeys_timeout_and_cancellation() {
    let cancel = AtomicBool::new(false);
    let mut wait = Command::new("sleep");
    wait.arg("30");
    let started = Instant::now();
    assert!(run_command(wait, &cancel, Duration::from_millis(40)).unwrap_err().contains("timed out"));
    assert!(started.elapsed() < Duration::from_secs(3));

    let mut wait = Command::new("sleep");
    wait.arg("30");
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(40));
            cancel.store(true, Ordering::Relaxed);
        });
        assert!(run_command(wait, &cancel, Duration::from_secs(3)).unwrap_err().contains("cancelled"));
    });
    let mut valid = Command::new("true");
    valid.stdin(Stdio::null());
    assert!(run_command(valid, &AtomicBool::new(false), Duration::from_secs(2)).is_ok());
}

#[test]
fn a_ready_reply_cannot_retarget_a_replaced_project_or_revised_sound() {
    let mut app = test_app();
    let target = Chain::Sound(0, 0);
    for project_change in [true, false] {
        let mut job = Load::new(&app, target).unwrap();
        let (sender, receiver) = mpsc::sync_channel(1);
        sender.send(Ok(Resolved { id: "fake".into(), name: "fake".into(), chunk: vec![1], pages: Vec::new() })).unwrap();
        job.worker = Some(Worker { result: receiver, cancel: Arc::new(AtomicBool::new(false)), deadline: Instant::now() + DEADLINE });
        if project_change {
            app.doc = test_app().doc;
        } else {
            app.doc.as_ref().unwrap().borrow_mut().rename(Target::Sound(0, 0), "other").unwrap();
        }
        let result = job.poll(&app, target, &Item::default()).unwrap();
        assert!(result.err().unwrap().contains("cancelled"));
        assert!(app.doc.as_ref().unwrap().borrow().chain_slots(target).unwrap().is_empty());
    }
}

#[test]
fn absent_battery_and_occupied_sound_are_rejected() {
    let mut app = test_app();
    let target = Chain::Sound(0, 0);
    let mut empty = Load::new(&app, target).unwrap();
    let result = empty.poll(&app, target, &Item::default()).unwrap();
    assert!(result.err().unwrap().contains("Battery 4 VST3"));
    let doc = app.doc.as_ref().unwrap();
    doc.borrow_mut().add_slot_in(target, 0, &deckard_doc::NewModule::Sampler).unwrap();
    assert!(Load::new(&app, target).err().unwrap().contains("empty Sound"));
    app.doc = None;
    assert!(Load::new(&app, target).is_err());
}

fn test_app() -> App {
    let d = deckard_doc::Document::new_project().unwrap();
    App { doc: Some(Rc::new(std::cell::RefCell::new(d))), ..Default::default() }
}

#[test]
#[cfg(target_arch = "x86_64")]
fn packaged_helper_uses_private_directories_and_returns_only_standard_state() {
    use std::os::unix::fs::PermissionsExt;
    if HELPER.is_empty() {
        assert!(std::env::var_os("GITHUB_ACTIONS").is_none(), "mise must install the helper target in CI");
        return;
    }
    // The creation mask is process-wide. Set it in an isolated test process.
    const CHILD: &str = "DECKARD_TEST_BATTERY_PERMISSIONS_CHILD";
    if std::env::var_os(CHILD).is_none() {
        let output = Command::new("sh")
            .args(["-c", r#"umask 0002; exec "$@""#, "sh"])
            .arg(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "battery_load::tests::packaged_helper_uses_private_directories_and_returns_only_standard_state",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success() && stdout.contains("1 passed"), "{stdout}\n{}", String::from_utf8_lossy(&output.stderr));
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let mapped_root = dir.path().join("mapped");
    fs::create_dir(&mapped_root).unwrap();
    let (entry, prefix) = registration(&mapped_root);
    let kit = mapped_root.join("kits/Café Kit.nbkt");
    fs::write(&kit, b"fixture").unwrap();
    let launcher = dir.path().join("wine-fixture");
    let script = r#"#!/bin/sh
set -eu
[ "$#" = 4 ]
[ "$2" = 'C:\Installed.vst3' ]
[ "$3" = 'K:\Café Kit.nbkt' ]
relative=$(printf '%s' "$1" | cut -c 4- | tr '\\' /)
case "$1" in
    C:*) root="$WINEPREFIX/drive_c" ;;
    Z:*) root=$(cd "$WINEPREFIX/.." && pwd -P) ;;
    *) exit 20 ;;
esac
working_dir=$(dirname "$root/$relative")
mode=$(stat -c '%a' "$working_dir")
printf '%s\n%s\n' "$(dirname "$working_dir")" "$mode" > "$0.mode"
[ "$mode" = 700 ] || exit 21
[ "$(head -c 2 "$root/$relative")" = MZ ]
relative=$(printf '%s' "$4" | cut -c 4- | tr '\\' /)
printf 'known state bytes' > "$root/$relative"
"#;
    fs::write(&launcher, script).unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o700)).unwrap();
    let fallback_root = prefix.join("drive_c");
    let observed_mode = launcher.with_extension("mode");
    for (temp_root, expected_root) in [(mapped_root.as_path(), &mapped_root), (dir.path(), &fallback_root)] {
        let win = WineModule::resolve(&entry, None, None).unwrap();
        let loaded = load_in(&entry, &kit, win, launcher.as_os_str(), temp_root, &AtomicBool::new(false));
        let observation = fs::read_to_string(&observed_mode).unwrap();
        let expected_root = expected_root.canonicalize().unwrap();
        assert_eq!(observation, format!("{}\n700\n", expected_root.display()));
        fs::remove_file(&observed_mode).unwrap();
        let loaded = loaded.unwrap();
        assert_eq!(loaded.id, entry.maschine_id().unwrap());
        assert_eq!(
            deckard_plugins::state::unwrap_chunk(&loaded.chunk, deckard_plugins::state::Format::Vst3).unwrap().component,
            b"known state bytes"
        );
        assert!(
            !fs::read_dir(expected_root).unwrap().any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with("deckard-battery-"))
        );
    }
}

#[test]
fn browser_load_failure_does_not_add_or_rename_a_sound() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("606 Kit.nbkt");
    fs::write(&path, b"fixture").unwrap();
    let mut app = test_app();
    let before = app.doc.as_ref().unwrap().borrow().revision();
    let item = Item { name: "606 Kit".into(), kind: Kind::Instrument, user: false, path, ..Default::default() };
    app.browser.results = deckard_library::BrowserResults { items: vec![item].into(), ..Default::default() }.into();
    app.browse_load_result(0, None, false);
    app.poll_item_load();
    app.poll_item_load();
    assert!(app.status.contains("Battery 4 VST3 is required"));
    assert!(app.item_load.is_none());
    let doc = app.doc.as_ref().unwrap().borrow();
    assert_eq!(doc.revision(), before);
    assert!(doc.chain_slots(Chain::Sound(0, 0)).unwrap().is_empty());
}

#[test]
#[ignore = "requires an installed, licensed Battery 4 and its 606 kit under an isolated Wine prefix"]
fn battery_browser_first_selection_then_failed_load_and_retry() {
    fn wait(app: &mut App) {
        let start = Instant::now();
        while app.item_load.is_some() {
            app.poll_item_load();
            assert!(start.elapsed() < DEADLINE + Duration::from_secs(5), "{}", app.status);
            std::thread::sleep(Duration::from_millis(15));
        }
        println!("Browser result after {:?}: {}", start.elapsed(), app.status);
    }
    let kit = PathBuf::from(std::env::var_os("DECKARD_TEST_BATTERY_KIT").unwrap());
    let bundle = std::env::var("DECKARD_TEST_BATTERY_BUNDLE").unwrap();
    let scratch = PathBuf::from(std::env::var_os("DECKARD_TEST_BATTERY_OUTPUT_DIR").unwrap());
    let broken_path = scratch.join("broken.nbkt");
    fs::write(&broken_path, b"broken header").unwrap();
    let entries = vec![Entry {
        kind: ScanKind::Vst3,
        vendor: "Native Instruments".into(),
        name: "Battery 4".into(),
        instrument: true,
        location: bundle,
        cid: "5653544E426134626174746572792034".into(),
    }];
    let tests = [
        Item { name: "606 Kit".into(), kind: Kind::Instrument, user: false, path: kit, ..Default::default() },
        Item { name: "Broken kit".into(), kind: Kind::Instrument, user: false, path: broken_path, ..Default::default() },
    ];
    let mut app = test_app();
    app.catalog.entries = entries;
    app.browser.results = deckard_library::BrowserResults { items: tests.to_vec().into(), ..Default::default() }.into();
    app.browse_load_result(0, Some((0, 0)), false);
    wait(&mut app);
    assert_eq!(app.status, "606 Kit loaded");
    {
        let doc = app.doc.as_ref().unwrap();
        let mut d = doc.borrow_mut();
        let sound = &d.project().groups[0].sounds[0];
        let saved = sound.plugin.as_ref().expect("Battery installed in the selected Sound");
        assert_eq!(sound.name, "606 Kit");
        println!("Saved {} wrapped VST3 state bytes", saved.chunk.len());
        d.save_as(&scratch.join("Browser-606.mxprj")).unwrap();
    }
    let doc = app.doc.as_ref().unwrap().clone();
    let before = doc.borrow().revision();
    app.browse_load_result(1, Some((0, 1)), false);
    wait(&mut app);
    assert!(app.status.contains("header layout"), "{}", app.status);
    assert_eq!(doc.borrow().revision(), before);
    assert!(doc.borrow().chain_slots(Chain::Sound(0, 1)).unwrap().is_empty());
    app.browse_load_result(0, Some((0, 1)), false);
    wait(&mut app);
    assert_eq!(app.status, "606 Kit loaded");
    assert_eq!(doc.borrow().project().groups[0].sounds[1].name, "606 Kit");
}

#[test]
fn an_expired_browser_request_discards_a_ready_reply() {
    let app = test_app();
    let target = Chain::Sound(0, 0);
    let mut job = Load::new(&app, target).unwrap();
    let (sender, receiver) = mpsc::sync_channel(1);
    sender.send(Ok(Resolved { id: "fake".into(), name: "fake".into(), chunk: vec![1], pages: Vec::new() })).unwrap();
    let cancel = Arc::new(AtomicBool::new(false));
    job.worker = Some(Worker { result: receiver, cancel: cancel.clone(), deadline: Instant::now() });
    let outcome = job.poll(&app, target, &Item::default()).unwrap();
    assert!(outcome.err().unwrap().contains("timed out"));
    drop(job);
    assert!(cancel.load(Ordering::Relaxed));
}
