//! Tests for the tablet view's session state machine: starting serves, stopping burns.
//! Plan Task 3: written first, watched fail, then implemented.

use crate::tablet_view::View;

#[test]
fn stopping_the_view_burns_its_secrets() {
    // start view -> session live; stop view -> old token AND old code refused.
    // Through the real Jam server on an ephemeral port: no window, real sockets.
    let mut view = View::<crate::jam_server::Server>::closed();
    assert!(!view.is_live(), "a fresh view serves nothing");
    let port = view.start().expect("the view starts on an ephemeral port");
    assert!(view.is_live(), "starting serves");
    let token = view.token().expect("a live view shows its token");
    let code = view.code().expect("a live view shows its code");
    assert_eq!(view.connected_count(), 0, "no tablets yet");
    // The token upgrades while live.
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={token}")).is_ok(), "the live token upgrades");
    view.stop();
    assert!(!view.is_live(), "stopping unserves");
    assert!(view.token().is_none() && view.code().is_none(), "a stopped view shows nothing");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={token}")).is_err(), "the old token is refused after the stop");
    // A typed code carries no space: the laptop's grouping is display only.
    let typed: String = code.replace(' ', "");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={typed}")).is_err(), "the old code is refused after the stop");
}
