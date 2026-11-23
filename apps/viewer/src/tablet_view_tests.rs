//! Tests for the tablet view's session state machine: starting serves, stopping burns.
//! Plan Task 3: written first, watched fail, then implemented.

use crate::tablet_view::View;
use std::time::{Duration, Instant};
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

/// How long the test waits for the LAN to answer about our own service: multicast on
/// loopback is quick when it works; the deadline keeps a broken sandbox from hanging the suite.
const MDNS_WAIT: Duration = Duration::from_secs(10);

#[test]
fn mdns_advertises_the_view_while_it_is_live() {
    // Starting a view registers a name a local mDNS query answers; stopping it withdraws
    // the answer. Loopback mDNS in-test; no LAN needed.
    let daemon = mdns_sd::ServiceDaemon::new().expect("mDNS runs on loopback");
    let browse = daemon.browse("_deckard._tcp.local.").expect("the browse starts");
    let mut view = View::<crate::jam_server::Server>::closed();
    let port = view.start().expect("the view starts");
    let resolved = resolve_named(&browse, "Jam", MDNS_WAIT).expect("the live view answers mDNS");
    assert_eq!(resolved.get_port(), port, "the answer carries the bound port");
    assert!(!resolved.get_addresses().is_empty(), "the answer carries addresses");
    view.stop();
    assert!(withdrawn(&browse, resolved.get_fullname(), MDNS_WAIT), "stopping withdraws the answer");
    daemon.shutdown().ok();
}

/// The resolved service with this instance name, or `None` on deadline.
fn resolve_named(browse: &mdns_sd::Receiver<mdns_sd::ServiceEvent>, want: &str, wait: Duration) -> Option<Box<mdns_sd::ResolvedService>> {
    let end = Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        match browse.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(info)) if info.get_fullname().contains(want) => return Some(info),
            Ok(_) => continue,
            Err(_) => return None,
        }
    }
}

/// Whether this fullname's goodbye arrives before the deadline.
fn withdrawn(browse: &mdns_sd::Receiver<mdns_sd::ServiceEvent>, want: &str, wait: Duration) -> bool {
    let end = Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        match browse.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceRemoved(_, gone)) if gone == want => return true,
            Ok(_) => continue,
            Err(_) => return false,
        }
    }
}
