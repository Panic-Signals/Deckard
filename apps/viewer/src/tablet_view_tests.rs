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
    let resolved = resolve_port(&browse, "Jam", Some(port), MDNS_WAIT).expect("the live view answers mDNS on its own port");
    assert_eq!(resolved.get_port(), port, "the answer carries the bound port");
    assert!(!resolved.get_addresses().is_empty(), "the answer carries addresses");
    view.stop();
    assert!(withdrawn(&browse, resolved.get_fullname(), MDNS_WAIT), "stopping withdraws the answer");
    daemon.shutdown().ok();
}

#[test]
fn linking_two_live_views_mints_one_code_both_servers_accept() {
    // The combined tablet's one credential: minted once, shown by both views,
    // and admitted over both servers' sockets.
    let mut jam = View::<crate::jam_server::Server>::closed();
    let mut mk3 = View::<crate::mk3_server::Server>::closed();
    let jam_port = jam.start().expect("the jam view starts");
    let mk3_port = mk3.start().expect("the mk3 view starts");
    let mut link = crate::tablet_view::Link::new();
    let linked = link.ensure(&mut jam, &mut mk3).expect("two live views link");
    assert_eq!(jam.linked_code().as_deref(), Some(linked.as_str()), "jam shows the link");
    assert_eq!(mk3.linked_code().as_deref(), Some(linked.as_str()), "mk3 shows the same link");
    let typed: String = linked.replace(' ', "");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{jam_port}/ws?t={typed}")).is_ok(), "the link upgrades jam");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{mk3_port}/ws?t={typed}")).is_ok(), "the link upgrades mk3");
    jam.stop();
    mk3.stop();
}

#[test]
fn stopping_either_view_clears_the_link_on_both() {
    // The link dies with either view: the survivor forgets it, and the old code
    // is refused on the survivor's socket.
    let mut jam = View::<crate::jam_server::Server>::closed();
    let mut mk3 = View::<crate::mk3_server::Server>::closed();
    let mk3_port = mk3.start().expect("the mk3 view starts");
    jam.start().expect("the jam view starts");
    let mut link = crate::tablet_view::Link::new();
    let typed: String = link.ensure(&mut jam, &mut mk3).expect("two live views link").replace(' ', "");
    jam.stop();
    assert!(link.ensure(&mut jam, &mut mk3).is_none(), "a stopped view links nothing");
    assert!(mk3.linked_code().is_none(), "the survivor forgets the link");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{mk3_port}/ws?t={typed}")).is_err(), "the old link is refused on the survivor");
    mk3.stop();
}

#[test]
fn relinking_live_views_keeps_the_code() {
    // Every frame re-asks; minting fresh each time would churn the laptop's
    // display and burn tablets' tokens. Same link while both live.
    let mut jam = View::<crate::jam_server::Server>::closed();
    let mut mk3 = View::<crate::mk3_server::Server>::closed();
    jam.start().expect("the jam view starts");
    mk3.start().expect("the mk3 view starts");
    let mut link = crate::tablet_view::Link::new();
    let first = link.ensure(&mut jam, &mut mk3).expect("two live views link");
    let second = link.ensure(&mut jam, &mut mk3).expect("two live views link");
    assert_eq!(first, second, "no churn while both live");
    jam.stop();
    mk3.stop();
}

#[test]
fn restarting_one_view_keeps_the_run_link() {
    // The run's code outlives a restart: the survivor keeps it, the fresh session
    // takes it, and the tablet's remembered token still upgrades — while each
    // panel's own code rotates, proving the session is new.
    let mut jam = View::<crate::jam_server::Server>::closed();
    let mut mk3 = View::<crate::mk3_server::Server>::closed();
    let mut link = crate::tablet_view::Link::new();
    mk3.start().expect("the mk3 view starts");
    jam.start().expect("the jam view starts");
    let linked = link.ensure(&mut jam, &mut mk3).expect("two live views link");
    let old_panel_code = jam.code().expect("a live view has its own code");
    let mk3_port = mk3.port().expect("the survivor keeps its port");
    jam.stop();
    jam.start().expect("the jam view restarts");
    let again = link.ensure(&mut jam, &mut mk3).expect("two live views link again");
    assert_eq!(again, linked, "the restart reuses the run's code");
    assert_ne!(jam.code().as_deref(), Some(old_panel_code.as_str()), "the session is fresh");
    let typed: String = linked.replace(' ', "");
    let jam_port = jam.port().expect("the restarted view has a port");
    assert!(
        tungstenite::connect(format!("ws://127.0.0.1:{jam_port}/ws?t={typed}")).is_ok(),
        "the remembered token still upgrades the restarted view"
    );
    assert!(
        tungstenite::connect(format!("ws://127.0.0.1:{mk3_port}/ws?t={typed}")).is_ok(),
        "the remembered token still upgrades the survivor"
    );
    jam.stop();
    mk3.stop();
}

#[test]
fn closed_views_link_nothing() {
    // Nothing live, nothing linked — and a lone live view links nothing either.
    let mut jam = View::<crate::jam_server::Server>::closed();
    let mut mk3 = View::<crate::mk3_server::Server>::closed();
    let mut link = crate::tablet_view::Link::new();
    assert!(link.ensure(&mut jam, &mut mk3).is_none(), "two closed views link nothing");
    jam.start().expect("the jam view starts");
    assert!(link.ensure(&mut jam, &mut mk3).is_none(), "a lone view links nothing");
    assert!(jam.linked_code().is_none(), "the lone view shows no link");
    jam.stop();
}

/// The resolved service with this instance name, or `None` on deadline.
fn resolve_named(browse: &mdns_sd::Receiver<mdns_sd::ServiceEvent>, want: &str, wait: Duration) -> Option<Box<mdns_sd::ResolvedService>> {
    resolve_port(browse, want, None, wait)
}

/// The same, but only for the port asked for. Every view advertises the same instance name
/// (`Jam`, `MK3`) and the suite runs its tests in parallel, so a `Jam` answering is not proof that
/// *this* `Jam` answered — without the filter the test compared our bound port with a neighbour's.
fn resolve_port(
    browse: &mdns_sd::Receiver<mdns_sd::ServiceEvent>,
    want: &str,
    port: Option<u16>,
    wait: Duration,
) -> Option<Box<mdns_sd::ResolvedService>> {
    let end = Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        match browse.recv_timeout(left) {
            Ok(mdns_sd::ServiceEvent::ServiceResolved(info))
                if info.get_fullname().contains(want) && port.is_none_or(|port| info.get_port() == port) =>
            {
                return Some(info);
            }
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

#[test]
fn the_qr_maps_modules_row_major_with_a_quiet_zone() {
    // The panel trusts this grid with the join URL: a transposed or unpadded QR does not
    // scan, and no tablet is needed to pin the mapping — the finder squares are fixed.
    let image = crate::tablet_view::qr_image("http://deckard.local:18331/?t=abc").expect("a QR encodes");
    let side = image.size[0];
    assert_eq!(image.size, [side, side], "the grid is square");
    assert_eq!(image.pixels.len(), side * side, "one pixel per module");
    let at = |x: usize, y: usize| image.pixels[y * side + x];
    // The quiet zone's corners are white.
    for (x, y) in [(0, 0), (side - 1, 0), (0, side - 1), (side - 1, side - 1)] {
        assert_eq!(at(x, y), eframe::egui::Color32::WHITE, "quiet corner ({x}, {y}) stays white");
    }
    // The top-left finder, four modules in from each edge: dark rim, white moat, dark heart.
    let q = 4;
    for (mx, my, dark) in [(0, 0, true), (6, 0, true), (0, 6, true), (6, 6, true), (1, 1, false), (2, 2, true)] {
        let want = if dark { eframe::egui::Color32::BLACK } else { eframe::egui::Color32::WHITE };
        assert_eq!(at(q + mx, q + my), want, "finder module ({mx}, {my})");
    }
    // The top-right finder mirrors it across the grid: row-major, not transposed.
    let w = side - 2 * q;
    assert_eq!(at(q + w - 1, q), eframe::egui::Color32::BLACK, "top-right finder rim");
    assert_eq!(at(q + w - 7, q + 6), eframe::egui::Color32::BLACK, "top-right finder far corner");
    // Data modules pin the orientation beyond any symmetry: values recorded from the
    // crate-grounded row-major mapping. A transposed index swaps these pairs.
    let bits: String = [(10, 5), (5, 10), (15, 20), (20, 8), (12, 25)]
        .iter()
        .map(|(mx, my)| if at(q + mx, q + my) == eframe::egui::Color32::BLACK { '1' } else { '0' })
        .collect();
    assert_eq!(bits, "10010", "data modules hold the crate's row-major values");
}

#[test]
fn the_combined_url_carries_the_link_and_the_sibling_port() {
    // The QR the laptop shows: this server's /both, the linked code spaceless
    // (a bare query needs no percent-encoding), and the sibling's port so the
    // page frames the panel it was not served from.
    assert_eq!(
        crate::tablet_view::both_url("deckard.local", 56192, 55912, "085 853"),
        "http://deckard.local:56192/both?t=085853&sib=55912"
    );
}

#[test]
fn the_live_view_lends_its_server_for_feeding() {
    // The app fans frames out to the view's server, so the view lends it while live
    // and nothing after the stop. A view nobody can feed is the dark-tablet bug.
    let mut view = View::<crate::jam_server::Server>::closed();
    assert!(view.server_mut().is_none(), "a closed view lends nothing");
    view.start().expect("the view starts on an ephemeral port");
    assert!(view.server_mut().is_some(), "a live view lends its server");
    view.stop();
    assert!(view.server_mut().is_none(), "a stopped view lends nothing");
}

/// One setting, two servers: the tablet's saved address names a port per panel, so the MK3 takes
/// the one above the Jam. Zero asks the system for free ports, and the top of the range has no
/// port above it — the MK3 must go free rather than wrap to zero and tell nobody.
#[test]
fn the_two_panels_take_the_base_port_and_the_one_above() {
    assert_eq!(crate::tablet_view::tablet_ports(8787), (Some(8787), Some(8788)));
    assert_eq!(crate::tablet_view::tablet_ports(0), (None, None), "zero: free ports for both");
    assert_eq!(
        crate::tablet_view::tablet_ports(u16::MAX),
        (Some(u16::MAX), None),
        "no room above the top: the MK3 goes free instead of wrapping"
    );
}

/// A port somebody else holds is not a reason to refuse to serve: the view still runs, and says
/// which port it fell back to, because the saved tablet address will not reach it.
#[test]
fn a_taken_port_still_serves_and_says_so() {
    let taken = std::net::TcpListener::bind(("0.0.0.0", 0)).expect("a port to hold");
    let port = taken.local_addr().expect("the held port").port();
    let mut view = View::<crate::jam_server::Server>::closed();
    let bound = view.start_at(Some(port)).expect("the view serves anyway");
    assert_ne!(bound, port, "it took a different port");
    let notice = view.notice().expect("the fallback is said, not silent");
    assert!(notice.contains(&port.to_string()), "the notice names the port it could not take: {notice}");
}

/// Stop, then start again on the same fixed port: the restart must take it back.
///
/// The serving thread owns the listener, so `stop` only signals it. Binding the same fixed port
/// immediately afterwards used to lose that race, fall back to an ephemeral port, and tell the
/// user a saved tablet address would not reach it — the very thing the fixed port exists for.
#[test]
fn restarting_the_view_takes_the_same_port_back() {
    let probe = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a free port to name");
    let port = probe.local_addr().expect("the probe's port").port();
    drop(probe);
    let mut view = View::<crate::jam_server::Server>::closed();
    assert_eq!(view.start_at(Some(port)).expect("the first start takes it"), port);
    view.stop();
    let again = view.start_at(Some(port)).expect("the restart serves");
    assert_eq!(again, port, "a stop must not block the port for the next start");
    assert!(view.notice().is_none(), "no fallback was needed: {:?}", view.notice());
}

/// The choice travels as a word in the settings file, so every panel must survive the round trip
/// and an unknown word must fall back rather than invent a fourth option.
#[test]
fn every_panel_round_trips_through_its_key() {
    for panel in crate::tablet_view::Panel::ALL {
        assert_eq!(crate::tablet_view::Panel::from_key(panel.key()), Some(panel), "{panel:?} did not survive");
    }
    assert_eq!(crate::tablet_view::Panel::from_key("MK3"), None, "keys are lowercase");
    assert_eq!(crate::tablet_view::Panel::from_key(""), None, "no word is no choice");
    assert_eq!(crate::tablet_view::Panel::default(), crate::tablet_view::Panel::Jam, "the Jam opens first");
}
