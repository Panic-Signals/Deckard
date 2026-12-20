//! The Maschine+'s settings from a paired desktop (`/_deckard/settings`): asked for over the
//! network as the sync window does, and done by the app.

use std::time::{Duration, Instant};

use crate::App;
use crate::file_server::FileServer;
use crate::plus::unit;
use crate::ssh::Ssh;
use crate::unit_settings::{Ask, Now};

/// An app serving a card, with SSH to switch and a desktop paired: its address and token.
fn unit(dir: &std::path::Path) -> (App, String, String) {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    app.file_server = FileServer::with(dir.to_path_buf(), vec![0]);
    app.ssh = Ssh::with(crate::ssh_tests::fake(dir), dir.join("ssh-password"));
    let token = {
        let mut s = app.file_server.sync().lock().unwrap();
        let code = s.ask_code(Instant::now()).unwrap();
        s.redeem(&code, "Studio Mac", Instant::now()).unwrap()
    };
    app.file_server.refresh();
    app.sync_tick();
    let address = format!("127.0.0.1:{}", app.file_server.port());
    (app, address, token)
}

/// `ask` sent from the desktop while the app runs.
fn send(app: &mut App, address: &str, token: &str, ask: Ask) -> Result<Now, String> {
    let (address, token) = (address.to_string(), token.to_string());
    let desk = std::thread::spawn(move || unit::change(&address, &token, &ask));
    let until = Instant::now() + Duration::from_secs(20);
    while !desk.is_finished() {
        assert!(Instant::now() < until, "no answer");
        app.ssh.poll();
        app.sync_tick();
        std::thread::sleep(Duration::from_millis(5));
    }
    desk.join().unwrap()
}

#[test]
fn a_paired_desktop_sets_the_passwords_and_switches() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, at, token) = unit(dir.path());
    assert_eq!(unit::look(&at, &token), Ok(Now { ssh_available: true, ..Default::default() }));
    let now =
        send(&mut app, &at, &token, Ask { files: Some(true), files_password: Some("Korg-5678".into()), ..Default::default() }).unwrap();
    assert!(now.files && now.files_password);
    assert!(app.file_server.on() && app.settings.file_server);
    assert_eq!(app.file_server.password(), "Korg-5678");
    // The password alone: it doesn't turn SSH on.
    let now = send(&mut app, &at, &token, Ask { ssh_password: Some("Moog-1234".into()), ..Default::default() }).unwrap();
    assert!(!now.ssh && now.ssh_password, "{now:?}");
    let now = send(&mut app, &at, &token, Ask { ssh: Some(true), ..Default::default() }).unwrap();
    assert!(now.ssh, "{now:?}");
    assert_eq!((app.ssh.on(), app.ssh.password()), (true, "Moog-1234"));
    // On, with a new password: it stays on.
    let now = send(&mut app, &at, &token, Ask { ssh_password: Some("Moog-9999".into()), ..Default::default() }).unwrap();
    assert!(now.ssh);
    assert_eq!(std::fs::read_to_string(dir.path().join("set")).unwrap(), "Moog-9999");
    let now = send(&mut app, &at, &token, Ask { files: Some(false), ssh: Some(false), ..Default::default() }).unwrap();
    assert!(!now.files && !now.ssh);
}

#[test]
fn bad_passwords_and_strangers_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (mut app, at, token) = unit(dir.path());
    assert!(unit::look(&at, "made-up").is_err());
    for bad in ["short", "two\nlines", &"x".repeat(65)] {
        for ask in [
            Ask { files_password: Some(bad.into()), ..Default::default() },
            Ask { ssh: Some(true), ssh_password: Some(bad.into()), ..Default::default() },
        ] {
            assert!(send(&mut app, &at, &token, ask).is_err(), "{bad:?}");
        }
    }
    assert!(send(&mut app, &at, &token, Ask { ssh: Some(true), ..Default::default() }).is_err(), "no password yet");
    assert!(!app.ssh.on() && app.file_server.password().is_empty());
}

/// The passwords themselves don't go over the network to be shown.
#[test]
fn the_passwords_arent_told() {
    let now = Now { files: true, files_password: true, ..Default::default() };
    assert_eq!(Now::from_json(&now.to_json()), Some(now.clone()));
    assert!(now.to_json()["files_password"].is_boolean());
}
