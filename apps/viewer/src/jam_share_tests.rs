//! The Jam's page shared from the controller (SETTINGS ▸ VIRTUAL JAM): real sockets, as a
//! tablet joins it.

use std::time::{Duration, Instant};

use crate::App;

fn app() -> App {
    let mut app = App { settings: crate::settings::Settings::default(), model: "M3".into(), ..Default::default() };
    // (Any free port: the tests run side by side.)
    app.settings.tablet_port = 0;
    app
}

/// On the Maschine+, at an address of its own.
fn unit() -> App {
    let mut app = app();
    app.wifi = crate::wifi::Wifi::with("/nonexistent/nmcli".into());
    app.wifi.set_address("127.0.0.1");
    app
}

#[test]
fn the_code_leads_a_tablet_to_the_maschine() {
    let mut app = unit();
    assert!(!app.jam_share_view().on);
    app.settings.jam_enabled = false;
    app.jam_share_set(true);
    assert!(app.settings.jam_enabled, "a shared Jam that's switched off would stay dark");
    let v = app.jam_share_view();
    assert!(v.on && v.connected == 0 && v.note.is_empty(), "{v:?}");
    // By its number: a computer on the same network may be deckard.local.
    let port = app.tablet_jam.port().unwrap();
    assert_eq!(v.address, format!("127.0.0.1:{port}"));
    let token = app.tablet_jam.token().unwrap();
    let want = crate::tablet_view::qr_rows(&format!("http://127.0.0.1:{port}/?t={token}")).unwrap();
    assert_eq!(*v.qr, want, "the code is the page's address, with its token");
    // Joined with the typed code, as without a camera.
    let (ws, _) = tungstenite::connect(format!("ws://{}/?t={}", v.address, v.code.replace(' ', ""))).unwrap();
    let until = Instant::now() + Duration::from_secs(10);
    while app.jam_share_view().connected == 0 {
        assert!(Instant::now() < until, "not counted");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(app.jam_surface_live(), "the Jam runs for it");
    drop(ws);
    app.jam_share_set(false);
    let off = app.jam_share_view();
    assert!(!off.on && off.qr.is_empty() && off.code.is_empty());
}

/// The address changes (the hotspot goes on): the code follows, the sharing goes on.
#[test]
fn the_code_follows_the_address() {
    let mut app = unit();
    app.jam_share_set(true);
    let before = app.jam_share_view();
    app.wifi.set_address("10.42.0.1");
    let after = app.jam_share_view();
    assert!(after.address.starts_with("10.42.0.1:"), "{after:?}");
    assert_ne!(before.qr, after.qr);
    assert_eq!(before.code, after.code);
    // START again (pressed twice before the display answered): the same session.
    app.jam_share_set(true);
    assert_eq!(app.jam_share_view().code, after.code);
}
