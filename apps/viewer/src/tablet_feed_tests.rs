//! The tablet views' servers are fed, drained, and counted: a page whose server never
//! sees a frame renders perfectly and stays dark — the dark-tablet bug. These tests drive
//! the app's own fan-out (not a hand-fed server) and assert on the wire a tablet would see.
//!
//! Through real servers on ephemeral ports and real sockets: no window, no engine.

use crate::mk3_sink::Mk3Sink;
use std::time::{Duration, Instant};

/// A socket that reads time out instead of hanging the suite.
fn connect(port: u16, token: &str) -> tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>> {
    let (mut ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={token}")).expect("the tablet joins");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_millis(500))).expect("a read timeout");
    }
    ws
}

/// The first binary frame within `wait`, or `None` on a silent socket.
fn first_binary(
    ws: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>,
    wait: Duration,
) -> Option<Vec<u8>> {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        match ws.read() {
            Ok(tungstenite::Message::Binary(b)) => return Some(b.to_vec()),
            Ok(_) => continue,
            Err(_) => continue,
        }
    }
    None
}

/// A tablet on the live MK3 view sees the sync's frame: the app fans every frame out to the
/// view's server, not only to the settings `--serve` one.
#[test]
fn the_mk3_view_server_sees_the_sync_frame() {
    let _hw = crate::mk3_io::Mk3Io::start();
    let mut app = crate::App::default();
    app.new_project();
    app.mk3 = Some(std::sync::Arc::new(crate::mk3_io::Mk3Io::start()));
    app.tablet_mk3.start().expect("the MK3 view serves");
    let port = app.tablet_mk3.port().expect("a live view has a port");
    let token = app.tablet_mk3.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    ws.send(tungstenite::Message::Text(r#"{"type":"wheel","steps":1}"#.into())).expect("the tablet turns the wheel");
    // The server thread polls the socket every few milliseconds; let the turn land
    // in the inbox before the sync drains it, or the drain races the poll.
    std::thread::sleep(Duration::from_millis(500));
    let ctx = eframe::egui::Context::default();
    app.mk3_sync(&ctx, &mut Vec::new(), false);
    assert!(first_binary(&mut ws, Duration::from_secs(3)).is_some(), "the sync's frame reaches the tablet");
    let leftovers = app.tablet_mk3.server_mut().expect("live while fed").events();
    assert!(leftovers.is_empty(), "the sync drained the tablet's turn");
    app.tablet_mk3.stop();
}

/// A tablet on the live Jam view sees the shown frame: `jam_show` fans out to the view's
/// server beside the settings one.
#[test]
fn the_jam_view_server_sees_the_shown_frame() {
    let mut app = crate::App::default();
    app.new_project();
    app.tablet_jam.start().expect("the Jam view serves");
    let port = app.tablet_jam.port().expect("a live view has a port");
    let token = app.tablet_jam.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    let ctx = eframe::egui::Context::default();
    let mut leds = deckard_jam::Leds::default();
    leds.pads[0] = 0x3f;
    app.jam_show(&ctx, &leds, &deckard_surface::device::PadMap::default());
    let frame = first_binary(&mut ws, Duration::from_secs(3)).expect("the shown frame reaches the tablet");
    assert!(frame.len() > 5, "a lit frame carries lights, not an empty hello");
    app.tablet_jam.stop();
}

/// The Jam surface runs for a tablet on the view: `jam_surface_live` counts the view's
/// clients the way it counts the settings server's, so a tablet-only session ticks.
#[test]
fn the_jam_surface_runs_for_a_connected_view_client() {
    let mut app = crate::App::default();
    app.new_project();
    app.tablet_jam.start().expect("the Jam view serves");
    assert!(!app.jam_surface_live(), "a view nobody joined asks for nothing");
    let port = app.tablet_jam.port().expect("a live view has a port");
    let token = app.tablet_jam.token().expect("a live view has a token");
    let _ws = connect(port, &token);
    let end = Instant::now() + Duration::from_secs(5);
    while app.tablet_jam.connected_count() == 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(app.jam_surface_live(), "a joined tablet runs the surface");
    app.tablet_jam.stop();
}

/// The tablet's presses reach the app: the view servers' input drains with the rest of the
/// virtual input, in both directions.
#[test]
fn the_view_servers_input_reaches_the_app() {
    let mut app = crate::App::default();
    app.new_project();
    app.tablet_jam.start().expect("the Jam view serves");
    let port = app.tablet_jam.port().expect("a live view has a port");
    let token = app.tablet_jam.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    ws.send(tungstenite::Message::Text(r#"{"type":"wheel","steps":1}"#.into())).expect("the tablet turns the wheel");
    let end = Instant::now() + Duration::from_secs(5);
    let mut hits = Vec::new();
    while Instant::now() < end && hits.is_empty() {
        std::thread::sleep(Duration::from_millis(20));
        hits = app.jam_take_virtual();
    }
    assert!(!hits.is_empty(), "the tablet's press drains into the app");
    app.tablet_jam.stop();
}
