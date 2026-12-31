//! The server sink's contract, with no window: a browser client joins over a
//! WebSocket, receives framed screen and light messages, and its JSON input
//! arrives as MK3 events. Sockets are fine in tests; windows are not.

use crate::Mk3Out;
use crate::mk3_io::PadRoute;
use crate::mk3_server::Server;
use crate::mk3_sink::Mk3Sink;
use deckard_mk3::Event;
use deckard_mk3::leds::Leds;
use deckard_model::pad_touch::PadTouch;
use std::time::{Duration, Instant};
use tungstenite::Message;

const W: usize = 960;
const H: usize = 272;

type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>;

/// A frame the tests hand the server: fixed LEDs, `count` screens of one colour.
fn test_frame(count: u64, px: [u8; 4]) -> Mk3Out {
    frame_with_leds(count, px, Leds { buttons: [0x11; 63], pads: [0x22; 42] })
}

fn frame_with_leds(count: u64, px: [u8; 4], leds: Leds) -> Mk3Out {
    Mk3Out {
        route: PadRoute {
            play: true,
            resume_on: None,
            group: 3,
            keys: None,
            chords: None,
            velocity: None,
            scaling: 0,
            fixed: 100,
            touches: [PadTouch::default(); 16],
            base_keys: [crate::mk3_io::PAD_PITCH; 16],
        },
        leds,
        screens: Some((count, crate::mk3_io::ScreenFrame::Pixels(std::sync::Arc::new(vec![px; W * H])))),
        turns: Vec::new(),
    }
}

fn frame_without_screens(leds: Leds) -> Mk3Out {
    let mut frame = test_frame(0, [0, 0, 0, 255]);
    frame.leds = leds;
    frame.screens = None;
    frame
}

/// Deterministic incompressible pixels: a blocked pipe must fill, so the
/// slow-client test floods with PNGs near 1 MB, not solid colours.
fn noise(seed: u64) -> Vec<[u8; 4]> {
    let mut s = seed.wrapping_mul(0x9e3779b97f4a7c15).wrapping_add(1);
    (0..W * H)
        .map(|_| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            let b = s.to_le_bytes();
            [b[0], b[1], b[2], 255]
        })
        .collect()
}

/// A test client: reads time out instead of hanging the suite.
fn connect(port: u16) -> Ws {
    let (mut ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/")).expect("the test client connects");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_millis(250))).expect("a read timeout");
    }
    ws
}

/// Binary frames until one carries `want`, or `None` after `wait`.
fn read_kind(ws: &mut Ws, want: u8, wait: Duration) -> Option<(u32, Vec<u8>)> {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        match ws.read() {
            Ok(Message::Binary(b)) if b.len() >= 5 && b[4] == want => {
                return Some((u32::from_le_bytes([b[0], b[1], b[2], b[3]]), b[5..].to_vec()));
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    None
}

/// Any binary frame, whatever its kind.
fn read_any(ws: &mut Ws, wait: Duration) -> Option<(u32, u8, Vec<u8>)> {
    let end = Instant::now() + wait;
    while Instant::now() < end {
        match ws.read() {
            Ok(Message::Binary(b)) if b.len() >= 5 => {
                return Some((u32::from_le_bytes([b[0], b[1], b[2], b[3]]), b[4], b[5..].to_vec()));
            }
            Ok(_) => {}
            Err(_) => {}
        }
    }
    None
}

/// The server's queued input until `pred` holds, drained across polls.
fn drain_until(server: &mut Server, wait: Duration, pred: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let end = Instant::now() + wait;
    let mut acc = Vec::new();
    loop {
        acc.extend(server.events());
        if pred(&acc) || Instant::now() >= end {
            return acc;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let r = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    Some((r.info().width, r.info().height))
}

#[test]
fn a_client_receives_the_screen_it_joins_with() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    server.show(&test_frame(7, [7, 8, 9, 255]));
    let mut ws = connect(port);
    let (count, payload) = read_kind(&mut ws, 1, Duration::from_secs(3)).expect("the screen arrives");
    assert_eq!(count, 7, "the frame carries Mk3Out's screen counter");
    assert!(!payload.is_empty(), "a screen frame carries PNG bytes");
    assert_eq!(png_size(&payload), Some((960, 272)), "the bytes decode as the 960 x 272 screens");
}

#[test]
fn a_client_s_input_arrives_as_mk3_events() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let pad = crate::mk3_layout::control("pad1").expect("pad1 is in the table").rect.center();
    let down = serde_json::json!({"type":"down","finger":0,"x":pad.x,"y":pad.y,"p":0.5}).to_string();
    ws.send(Message::from(down)).expect("the down sends");
    let got = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::PadOn(1, _))));
    let velocity = got.iter().find_map(|e| match e {
        Event::PadOn(1, v) => Some(*v),
        _ => None,
    });
    assert!((velocity.unwrap_or(-1.0) - 0.5).abs() < 1e-6, "pressure rides as velocity: {got:?}");
    let mv = serde_json::json!({"type":"move","finger":0,"x":pad.x,"y":pad.y + 60.0}).to_string();
    ws.send(Message::from(mv)).expect("the move sends");
    let got = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::PadPressure(1, _))));
    assert!(got.iter().any(|e| matches!(e, Event::PadPressure(1, _))), "a drag reports pressure: {got:?}");
    let up = serde_json::json!({"type":"up","finger":0}).to_string();
    ws.send(Message::from(up)).expect("the up sends");
    let got = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::PadOff(1))));
    assert!(got.contains(&Event::PadOff(1)), "lifting reports off: {got:?}");
    // Unknown types are ignored, never a disconnect: the socket still serves.
    ws.send(Message::from(r#"{"type":"frobnicate"}"#.to_string())).expect("unknown sends");
    ws.send(Message::from(r#"{"type":"wheel","steps":2}"#.to_string())).expect("wheel sends");
    let got = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::Wheel(2))));
    assert!(got.contains(&Event::Wheel(2)), "unknown input is ignored, the wheel still turns: {got:?}");
}

/// A TCP connect that sends nothing must not stall the loop: another client's
/// input still round-trips well under the handshake timeout. (Before the
/// handshake moved to its own thread, `accept_all` blocked in `peek_request`
/// for the full 5 s on the silent socket first.)
#[test]
fn a_silent_connection_does_not_stall_other_clients() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let silent = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).expect("a raw socket connects");
    silent.set_nonblocking(true).ok();
    std::thread::sleep(Duration::from_millis(200));
    // The upgrade itself must complete while the silent socket idles: the loop
    // never blocks on a handshake it hasn't finished.
    let start = Instant::now();
    let mut ws = connect(port);
    assert!(
        start.elapsed() < Duration::from_secs(4),
        "the upgrade completes in {:?}: well under the 5 s handshake timeout",
        start.elapsed()
    );
    let pad = crate::mk3_layout::control("pad1").expect("pad1 is in the table").rect.center();
    let down = serde_json::json!({"type":"down","finger":0,"x":pad.x,"y":pad.y,"p":0.5}).to_string();
    ws.send(Message::from(down)).expect("the down sends");
    let start = Instant::now();
    let got = drain_until(&mut server, Duration::from_secs(4), |ev| ev.iter().any(|e| matches!(e, Event::PadOn(1, _))));
    let elapsed = start.elapsed();
    assert!(got.iter().any(|e| matches!(e, Event::PadOn(1, _))), "the client's input arrives while the silent socket idles: {got:?}");
    assert!(elapsed < Duration::from_secs(4), "the round trip takes {elapsed:?}: well under the 5 s handshake timeout");
    drop(silent);
}

/// A hostile wheel report clamps instead of wrapping: 2**40 steps is not a turn.
#[test]
fn absurd_wheel_steps_clamp_instead_of_wrapping() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    for (steps, want) in [(1i64 << 40, 32), (-(1i64 << 40), -32), (3, 3)] {
        ws.send(Message::from(serde_json::json!({"type":"wheel","steps":steps}).to_string())).expect("the wheel sends");
        let got = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::Wheel(_))));
        assert!(got.contains(&Event::Wheel(want)), "{steps} steps clamp to {want}: {got:?}");
    }
}

#[test]
fn a_slow_client_is_a_dropped_frame_not_a_stalled_app() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let _slow = connect(port);
    // Stall the consumer with incompressible frames: each is ~900 KB on the
    // wire and slow to encode, so the server thread sits in the encoder while
    // nobody drains the channel. A blocking `show` would pile up behind it;
    // `try_send` drops instead. (48 x ~0.25 s of encode per frame is ~12 s of
    // stall; the burst below must still return at once.)
    let start = Instant::now();
    for n in 0..48u64 {
        let mut frame = test_frame(100 + n, [0, 0, 0, 255]);
        frame.screens = Some((100 + n, crate::mk3_io::ScreenFrame::Pixels(std::sync::Arc::new(noise(n)))));
        server.show(&frame);
    }
    let elapsed = start.elapsed();
    assert!(elapsed < Duration::from_secs(5), "48 shows returned in {elapsed:?}: the channel drops, never blocks");
    // The app is unaffected: the server drains the backlog and serves again.
    // The fresh client first gets whatever the flood left retained, then a
    // live frame: keep showing until a live count arrives.
    let mut fresh = connect(port);
    let end = Instant::now() + Duration::from_secs(120);
    let mut want = 200u64;
    let mut seen = 0u64;
    while Instant::now() < end && seen < 200 {
        server.show(&test_frame(want, [1, 2, 3, 255]));
        if let Some((c, _)) = read_kind(&mut fresh, 1, Duration::from_millis(500)) {
            seen = seen.max(c as u64);
        }
        want += 1;
    }
    assert!(seen >= 200, "a fresh client gets a live frame after the flood");
}

#[test]
fn encoding_happens_off_the_frame_thread() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    // A near-incompressible frame: if `show` encoded, it would sit in the
    // PNG encoder for seconds. It only copies and queues, so it returns fast.
    let mut frame = test_frame(11, [0, 0, 0, 255]);
    frame.screens = Some((11, crate::mk3_io::ScreenFrame::Pixels(std::sync::Arc::new(noise(11)))));
    let start = Instant::now();
    server.show(&frame);
    assert!(start.elapsed() < Duration::from_secs(2), "show copies and queues, it never encodes");
    let mut ws = connect(port);
    let (count, payload) = read_kind(&mut ws, 1, Duration::from_secs(30)).expect("the encoded frame arrives");
    assert_eq!(count, 11, "the slow frame still arrives whole");
    assert_eq!(png_size(&payload), Some((960, 272)), "the bytes decode as the 960 x 272 screens");
}
#[test]
fn two_clients_receive_the_same_frame() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut first = connect(port);
    let mut second = connect(port);
    server.show(&test_frame(9, [4, 5, 6, 255]));
    let (ca, pa) = read_kind(&mut first, 1, Duration::from_secs(3)).expect("the first client reads");
    let (cb, pb) = read_kind(&mut second, 1, Duration::from_secs(3)).expect("the second client reads");
    assert_eq!((ca, cb), (9, 9), "both carry the screen counter");
    assert_eq!(pa, pb, "both carry the same bytes");
}

#[test]
fn unchanged_frames_send_nothing_new() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let leds = Leds { buttons: [0x11; 63], pads: [0x22; 42] };
    server.show(&frame_with_leds(7, [1, 2, 3, 255], leds.clone()));
    let (count, _) = read_kind(&mut ws, 1, Duration::from_secs(3)).expect("the screen arrives");
    assert_eq!(count, 7, "the frame carries Mk3Out's screen counter");
    read_kind(&mut ws, 2, Duration::from_secs(3)).expect("the first lights arrive");
    // The same LEDs with no screens is nothing new: the wire stays silent.
    server.show(&frame_without_screens(leds.clone()));
    assert!(read_any(&mut ws, Duration::from_millis(400)).is_none(), "an unchanged frame sends nothing");
    // A light change with no screens still goes out, under the screen counter.
    let mut lit = leds.clone();
    lit.buttons[0] = 0x80;
    server.show(&frame_without_screens(lit));
    let (count, payload) = read_kind(&mut ws, 2, Duration::from_secs(3)).expect("the light change arrives");
    assert_eq!(count, 7, "lights carry the screen counter");
    let json: serde_json::Value = serde_json::from_slice(&payload).expect("lights are JSON");
    assert!(json.is_object(), "lights are one object: {json}");
}

#[test]
fn closing_a_socket_mid_pad_releases_the_pad() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let pad = crate::mk3_layout::control("pad3").expect("pad3 is in the table").rect.center();
    let down = serde_json::json!({"type":"down","finger":0,"x":pad.x,"y":pad.y,"p":0.7}).to_string();
    ws.send(Message::from(down)).expect("the down sends");
    let mut all = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::PadOn(3, _))));
    assert!(all.iter().any(|e| matches!(e, Event::PadOn(3, _))), "the press arrives first: {all:?}");
    ws.close(None).ok();
    drop(ws);
    all.extend(drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::PadOff(3)))));
    let on = all.iter().position(|e| matches!(e, Event::PadOn(3, _)));
    let off = all.iter().position(|e| matches!(e, Event::PadOff(3)));
    assert!(matches!((on, off), (Some(a), Some(b)) if a < b), "PadOff(3) follows the PadOn in events(): {all:?}");
}

#[test]
fn two_clients_press_the_same_pad_once_each() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut first = connect(port);
    let mut second = connect(port);
    let pad = crate::mk3_layout::control("pad1").expect("pad1 is in the table").rect.center();
    let down = serde_json::json!({"type":"down","finger":0,"x":pad.x,"y":pad.y,"p":0.5}).to_string();
    first.send(Message::from(down.clone())).expect("the first down sends");
    second.send(Message::from(down)).expect("the second down sends");
    let got = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().filter(|e| matches!(e, Event::PadOn(1, _))).count() >= 2);
    let ons = got.iter().filter(|e| matches!(e, Event::PadOn(1, _))).count();
    let offs = got.iter().filter(|e| matches!(e, Event::PadOff(1))).count();
    assert_eq!(ons, 2, "one press per client, merged un-deduped: {got:?}");
    assert_eq!(offs, 0, "nobody lifted, so nothing releases: {got:?}");
}

#[test]
fn closing_a_socket_mid_button_releases_the_button() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let ws = connect(port);
    let btn = crate::mk3_layout::control("BUTTON_GROUP_A").expect("BUTTON_GROUP_A is in the table").rect.center();
    let down = serde_json::json!({"type":"down","finger":0,"x":btn.x,"y":btn.y}).to_string();
    let mut ws = ws;
    ws.send(Message::from(down)).expect("the down sends");
    let mut all =
        drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::Button("BUTTON_GROUP_A", true))));
    assert!(all.contains(&Event::Button("BUTTON_GROUP_A", true)), "the press arrives first: {all:?}");
    // Abrupt drop, no close handshake: the error path must release too.
    drop(ws);
    all.extend(drain_until(&mut server, Duration::from_secs(3), |ev| {
        ev.iter().any(|e| matches!(e, Event::Button("BUTTON_GROUP_A", false)))
    }));
    assert!(all.contains(&Event::Button("BUTTON_GROUP_A", false)), "the held button releases into events(): {all:?}");
}

#[test]
fn closing_a_socket_mid_strip_touch_releases_the_finger() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let strip = crate::mk3_layout::control("strip").expect("strip is in the table").rect.center();
    let down = serde_json::json!({"type":"down","finger":0,"x":strip.x,"y":strip.y}).to_string();
    ws.send(Message::from(down)).expect("the down sends");
    let mut all = drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::Touch(0, 0, _))));
    assert!(all.iter().any(|e| matches!(e, Event::Touch(0, 0, _))), "the touch arrives first: {all:?}");
    ws.close(None).ok();
    drop(ws);
    all.extend(drain_until(&mut server, Duration::from_secs(3), |ev| ev.iter().any(|e| matches!(e, Event::Touch(0, 2, _)))));
    assert!(all.iter().any(|e| matches!(e, Event::Touch(0, 2, _))), "the held strip finger releases into events(): {all:?}");
}

/// A plain HTTP GET over a raw socket: the same bytes curl sends. The server
/// answers and closes, so reads run to EOF instead of hanging the suite.
fn http_get(port: u16, path: &str) -> (String, Vec<u8>) {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).expect("the page fetch connects");
    s.set_read_timeout(Some(Duration::from_secs(3))).expect("a read timeout");
    write!(s, "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n").expect("the GET sends");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).expect("the response reads");
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("a header/body split");
    (String::from_utf8_lossy(&raw[..split]).into_owned(), raw[split + 4..].to_vec())
}

#[test]
fn the_page_and_its_assets_are_served() {
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/");
    assert!(head.starts_with("HTTP/1.1 200"), "GET / is 200: {head}");
    assert!(head.contains("text/html"), "the page is HTML: {head}");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(body.contains("mk3.js"), "the page pulls its script: {body}");
    assert!(!body.contains("screen_left"), "the page shell carries no geometry, it fetches the table: {body}");
    let (head, _) = http_get(port, "/mk3.css");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.css is 200: {head}");
    assert!(head.contains("text/css"), "the stylesheet is CSS: {head}");
    let (head, body) = http_get(port, "/mk3.js");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.js is 200: {head}");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(body.contains("layout.json"), "the script builds from the table it fetches: {body}");
    let (head, body) = http_get(port, "/layout.json");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /layout.json is 200: {head}");
    assert!(head.contains("application/json"), "the table is JSON: {head}");
    let table: serde_json::Value = serde_json::from_slice(&body).expect("the table parses");
    let pads = table["controls"].as_array().expect("controls is an array").iter().filter(|c| c["kind"] == "pad").count();
    assert_eq!(pads, 16, "the table carries 16 pads");
    let (head, _) = http_get(port, "/nope");
    assert!(head.starts_with("HTTP/1.1 404"), "anything else is 404: {head}");
}

/// A raw upgrade over a plain socket: the same bytes a browser sends. The server
/// answers and closes, so reads run to EOF instead of hanging the suite.
fn raw_upgrade(port: u16, target: &str) -> String {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).expect("the upgrade connects");
    s.set_read_timeout(Some(Duration::from_secs(3))).expect("a read timeout");
    write!(
        s,
        "GET {target} HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    )
    .expect("the handshake sends");
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).expect("the refusal reads to EOF");
    String::from_utf8_lossy(&raw).into_owned()
}

/// A test client with the pairing token in the upgrade, or without it.
fn connect_with(port: u16, query: &str) -> Ws {
    let (mut ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/{query}")).expect("the test client connects");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_millis(250))).expect("a read timeout");
    }
    ws
}

#[test]
fn a_client_without_the_token_is_refused() {
    let (mut server, port) = Server::start_paired(Some(0)).expect("the paired server binds");
    let token = server.token().expect("a paired server has a token").to_string();
    server.show(&test_frame(21, [1, 2, 3, 255]));
    // No token: 403, then EOF — a closed connection, not a hanging one.
    let refused = raw_upgrade(port, "/ws");
    assert!(refused.starts_with("HTTP/1.1 403"), "an upgrade without the token is refused: {refused}");
    // A wrong token fares no better.
    let refused = raw_upgrade(port, "/ws?t=wrong");
    assert!(refused.starts_with("HTTP/1.1 403"), "an upgrade with the wrong token is refused: {refused}");
    // The token in the upgrade: the frame arrives.
    let mut ws = connect_with(port, &format!("ws?t={token}"));
    let (count, _) = read_kind(&mut ws, 1, Duration::from_secs(3)).expect("the paired client reads");
    assert_eq!(count, 21, "the frame carries the screen counter");
}

#[test]
fn the_token_can_be_switched_off() {
    // Token off: the server binds loopback, and a bare upgrade is accepted.
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    assert!(server.token().is_none(), "no token when pairing is off");
    assert!(server.local_addr().ip().is_loopback(), "switching the token off forces loopback");
    server.show(&test_frame(22, [4, 5, 6, 255]));
    let mut ws = connect(port);
    let (count, _) = read_kind(&mut ws, 1, Duration::from_secs(3)).expect("the unpaired client reads");
    assert_eq!(count, 22, "the frame carries the screen counter");
    // The invariant's backstop: a tokenless non-loopback bind is refused, never
    // "LAN and open".
    let err = match Server::start_on("0.0.0.0", Some(0), None) {
        Ok(_) => panic!("a tokenless LAN bind is refused"),
        Err(e) => e,
    };
    assert!(err.to_string().contains("token"), "the refusal names the token: {err}");
    // ...while a token earns the LAN bind the tablet needs.
    let (paired, _) = Server::start_paired(Some(0)).expect("the paired server binds");
    assert!(!paired.local_addr().ip().is_loopback(), "a paired server binds beyond loopback");
}

#[test]
fn a_script_error_does_not_break_the_panel_or_the_page() {
    // A surface whose scripts break on reload: the error is reported, but the
    // last working scripts stay loaded (deckard-surface's own contract).
    let tmp = tempfile::tempdir().expect("a scratch user dir");
    std::fs::create_dir_all(tmp.path().join("pages")).expect("pages/");
    let mut app = crate::App::default();
    app.new_project();
    app.surface = deckard_surface::Surface::with_user_dir(Some(tmp.path().to_path_buf()));
    assert_eq!(app.surface.error(), None, "the shipped scripts load");
    std::fs::write(tmp.path().join("global.lua"), "return { this is not lua").expect("the breaking edit");
    assert!(!app.surface.reload(), "the broken scripts do not load");
    let error = app.surface.error().expect("the error is reported");
    // The frame still builds from the last working scripts: lights and screens.
    let mut requests = Vec::new();
    let out = app.mk3_events(Vec::new(), &mut requests);
    assert!(out.screens.is_some(), "screens still deliver with a script error");
    // ...and the error reaches the status line, without panic.
    assert!(app.status.contains("controller script"), "the error reaches the status: {}", app.status);
    assert!(app.status.contains(&error), "the status names the error: {}", app.status);
    // The panel and the page still get the frame: through the sinks, the same
    // fan-out `mk3_sync` runs every frame.
    let mut sinks = crate::mk3_sink::Sinks::new();
    sinks.set_panel_open(true);
    let (server, port) = Server::start(Some(0)).expect("the server binds");
    sinks.add(server);
    sinks.show(&out);
    let mut ws = connect(port);
    let (count, _) = read_kind(&mut ws, 1, Duration::from_secs(3)).expect("the page still gets its frame");
    assert_eq!(count, out.screens.as_ref().map(|(n, _)| *n as u32).unwrap_or(0), "the frame carries the counter");
    let (_, lights) = read_kind(&mut ws, 2, Duration::from_secs(3)).expect("lights still deliver with a script error");
    let json: serde_json::Value = serde_json::from_slice(&lights).expect("lights are JSON");
    assert!(json.is_object(), "lights are one object: {json}");
    assert!(sinks.panel_open(), "the panel stays open");
}

#[test]
fn the_table_carries_the_type_sizes_and_subs() {
    // The sheet sets no type of its own: the label base is the painter's, in surface
    // units, and every second function rides its control — the page only scales.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/layout.json");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /layout.json is 200: {head}");
    let table: serde_json::Value = serde_json::from_slice(&body).expect("the table parses");
    let size = table["style"]["labelSize"].as_f64().expect("style names its label size");
    assert!((size - crate::mk3_layout::LABEL_SIZE as f64).abs() < 1e-6, "the label size is the painter's: {size}");
    let subs = table["controls"]
        .as_array()
        .expect("controls is an array")
        .iter()
        .filter(|c| c["sub"].as_str().is_some_and(|s| !s.is_empty()))
        .count();
    assert!(subs > 0, "controls carry their second functions");
    drop(_server);
}

#[test]
fn browser_turn_expiry_sends_no_led_snapshot() {
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    ws.send(Message::from(r#"{"type":"turn","id":"knob3","steps":1}"#)).unwrap();
    let wait = Duration::from_secs(3);
    let (_, turn) = read_kind(&mut ws, 2, wait).expect("the browser turn arrives");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&turn).unwrap()["turns"]["knob3"]["dir"], 1);
    let (_, expiry) = read_kind(&mut ws, 2, wait).expect("the browser turn expires");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&expiry).unwrap(), serde_json::json!({"turns": {}}));
}

#[test]
fn reconnect_gets_the_latest_led_snapshot_after_a_shared_turn() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let wait = Duration::from_secs(3);
    let lit_leds = Leds { buttons: [0x11; 63], pads: [0x22; 42] };
    server.show(&frame_without_screens(lit_leds.clone()));
    let (_, lit) = read_kind(&mut ws, 2, wait).expect("the full snapshot arrives");
    assert!(serde_json::from_slice::<serde_json::Value>(&lit).unwrap()["BUTTON_PAD_MODE"].is_array());

    let mut out = frame_without_screens(lit_leds);
    out.turns = vec![crate::TurnWire { id: "knob3", dir: 1, phase: 90.0, speed: 400.0, age_ms: 12 }];
    server.show(&out);
    let (_, turn) = read_kind(&mut ws, 2, wait).expect("the shared turn arrives");
    assert!(serde_json::from_slice::<serde_json::Value>(&turn).unwrap()["turns"]["knob3"].is_object());
    drop(ws);

    let mut ws = connect(port);
    let (_, retained) = read_kind(&mut ws, 2, wait).expect("the reconnect gets the LED snapshot");
    assert_eq!(retained, lit);

    // From lit to all off with another turn in the very same app update.
    out.leds = Leds { buttons: [0; 63], pads: [0; 42] };
    server.show(&out);
    let (_, dark) = read_kind(&mut ws, 2, wait).expect("the all-off LED snapshot arrives");
    assert_eq!(serde_json::from_slice::<serde_json::Value>(&dark).unwrap(), serde_json::json!({}));
    let (_, turn) = read_kind(&mut ws, 2, wait).expect("the simultaneous turn arrives");
    assert!(serde_json::from_slice::<serde_json::Value>(&turn).unwrap()["turns"]["knob3"].is_object());
    let mut late = connect(port);
    let (_, retained) = read_kind(&mut late, 2, wait).expect("a late client gets the all-off LED snapshot");
    assert_eq!(retained, dark);
}

#[test]
fn the_legends_take_the_cap_ink() {
    // A dark button's legend is backlit: dim grey with nothing behind it, brighter
    // as the LED rises — so the print must inherit the cap's ink instead of
    // carrying a fixed dark colour.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, css) = http_get(port, "/mk3.css");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.css is 200: {head}");
    assert!(String::from_utf8_lossy(&css).contains("color: inherit"), "legends inherit the cap ink");
    drop(_server);
}

#[test]

fn the_labels_scale_like_the_silkscreen() {
    // No fixed type anywhere: every label reads the table's base size and shrinks
    // to its cap, pads print in their corner, and second functions ride under the
    // first — like the on-screen panel.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, css) = http_get(port, "/mk3.css");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.css is 200: {head}");
    let css = String::from_utf8_lossy(&css).into_owned();
    assert!(!css.contains("font-size: .82cqw"), "no fixed label size in the sheet");
    for class in [".label", ".corner", ".sub"] {
        assert!(css.contains(class), "the sheet styles {class}");
    }
    let (head, js) = http_get(port, "/mk3.js");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.js is 200: {head}");
    let js = String::from_utf8_lossy(&js).into_owned();
    assert!(js.contains("fitLabels"), "labels are fitted after the build");
    drop(_server);
}

#[test]

fn the_page_has_no_rotate_gate() {
    // Portrait is a layout, not an error: no overlay div, no portrait-only rules —
    // the panel sizes to whatever width it gets, upright or turned.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/");
    assert!(head.starts_with("HTTP/1.1 200"), "GET / is 200: {head}");
    assert!(!String::from_utf8_lossy(&body).contains("id=\"rotate\""), "no rotate overlay in the page");
    let (head, css) = http_get(port, "/mk3.css");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.css is 200: {head}");
    assert!(!String::from_utf8_lossy(&css).contains("#rotate"), "no rotate rules in the sheet");
    assert!(!String::from_utf8_lossy(&css).contains("orientation"), "no portrait-only rules in the sheet");
    drop(_server);
}

#[test]
fn the_combined_page_names_its_panel_and_links_both_frames() {
    // One page, both panels: the shell names the serving panel (the QR's own),
    // pulls its script and sheet, and leaves no placeholder for the tablet.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/both");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /both is 200: {head}");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(body.contains("both.js"), "the page pulls its script");
    assert!(body.contains("both.css"), "the page pulls its sheet");
    assert!(body.contains("window.BOTH_OWN=\"mk3\""), "the mk3 server names its panel");
    assert!(!body.contains("{{OWN}}"), "no placeholder leaks to the tablet");
    let (head, css) = http_get(port, "/both.css");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /both.css is 200: {head}");
    assert!(String::from_utf8_lossy(&css).contains("#both"), "the sheet lays the panels out");
    let (head, js) = http_get(port, "/both.js");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /both.js is 200: {head}");
    let js = String::from_utf8_lossy(&js).into_owned();
    assert!(js.contains("frame-jam") && js.contains("frame-mk3") && js.contains("sib"), "the script aims both frames");
    drop(_server);
}

#[test]
fn the_mk3_script_scopes_every_lookup_behind_the_host_prefix() {
    // The combined page loads this script beside the Jam one: every DOM lookup
    // Each panel script scopes its lookups behind the host's prefix —
    // defense-in-depth now that the combined page frames the single pages in
    // separate documents. With no prefix set the lookups stay bare, so the single
    // page works untouched. The IIFE keeps the script's own top-level bindings
    // out of the shared global scope.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/mk3.js");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /mk3.js is 200: {head}");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(body.contains("MK3_PREFIX"), "the host hands the script its prefix");
    for id in ["surface", "status", "join", "join-code", "join-form", "join-host", "join-error", "deckard-logo"] {
        let bare = format!("getElementById(\"{id}\")");
        assert!(!body.contains(&bare), "no bare lookup of {id}");
    }
    let (head, page) = http_get(port, "/");
    assert!(head.starts_with("HTTP/1.1 200"), "GET / is 200: {head}");
    let page = String::from_utf8_lossy(&page).into_owned();
    assert!(page.contains("id=\"surface\""), "the single page keeps its bare ids");
    drop(_server);
}

#[test]
fn the_short_code_upgrades_like_the_token() {
    // A paired bind carries a token and a code; either one upgrades a socket,
    // and the frame arrives over either.
    let (mut server, port) = Server::start_paired(Some(0)).expect("the paired server binds");
    // A typed code carries no space: the laptop's grouping is display only.
    let code: String = server.code().expect("a paired server has a code").replace(' ', "");
    server.show(&test_frame(21, [1, 2, 3, 255]));
    let mut ws = connect_with(port, &format!("ws?t={code}"));
    let (count, _) = read_kind(&mut ws, 1, Duration::from_secs(3)).expect("the code's client reads");
    assert_eq!(count, 21, "the frame carries the screen counter");
}

#[test]
fn a_linked_code_upgrades_and_burns_with_the_view() {
    // The app links both panels under one code: it upgrades this server's socket
    // while set, and dies with the view like the token and the code.
    let (server, port) = Server::start_paired(Some(0)).expect("the paired server binds");
    server.set_linked([4, 4, 4, 5, 5, 5]);
    let linked: String = server.linked_code().expect("a linked server shows its linked code").replace(' ', "");
    drop(connect_with(port, &format!("ws?t={linked}")));
    server.burn();
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/ws?t={linked}")).is_err(), "a burned link is refused");
    drop(server);
}

#[test]
fn a_burned_view_refuses_its_old_token() {
    // Stopping the view kills the URL: the token is refused, and strangers still get a 403.
    let (server, port) = Server::start_paired(Some(0)).expect("the paired server binds");
    let token = server.token().expect("a paired server has a token").to_string();
    server.burn();
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/ws?t={token}")).is_err(), "a burned token is refused");
    let refused = raw_upgrade(port, "/ws?t=wrong");
    assert!(refused.starts_with("HTTP/1.1 403"), "a burned view still refuses strangers: {refused}");
    drop(server);
}

#[test]
fn stopping_the_view_drops_its_open_sockets() {
    // The view ends completely: the upgrade opens while live, then the burn drops it.
    let (server, port) = Server::start_paired(Some(0)).expect("the paired server binds");
    let token = server.token().expect("a paired server has a token");
    let mut ws = connect_with(port, &format!("ws?t={token}"));
    server.burn();
    // The run loop notices within a poll: a Close, or the EOF behind it. A read timeout
    // just means not yet — the deadline means never.
    let end = Instant::now() + Duration::from_secs(3);
    loop {
        match ws.read() {
            Ok(tungstenite::Message::Close(_)) => break,
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < end, "the burned view drops its open socket");
            }
            Err(_) => break,
            Ok(_) => {
                assert!(Instant::now() < end, "the burned view drops its open socket");
            }
        }
    }
    drop(server);
}

#[test]
fn the_table_serves_the_painters_style() {
    let table = crate::mk3_layout::as_json();
    let style = table.get("style").expect("the table serves a style block");
    for finish in ["silicon", "rgb", "bare"] {
        assert!(style["finishes"].get(finish).is_some(), "the table names the {finish} finish");
    }
    assert!(style.get("ink").is_some(), "the table names the silkscreen inks");
    assert!(style.get("trail").is_some(), "the table names the turn-trail geometry");
}

#[test]
fn the_served_page_reads_style_from_the_table() {
    let script = include_str!("../assets/mk3/mk3.js");
    assert!(script.contains("table.style"), "the page styles each control from the table");
}

#[test]
fn the_served_page_signs_deckards_name() {
    let html = include_str!("../assets/mk3/index.html");
    assert!(html.contains("deckard-logo"), "the page carries the DECKARD block");
    assert!(!html.contains("MASCHINE"), "the fork's mark is gone");
}

/// The tablet page is a controller, so it must not zoom under a double tap and must not carry
/// browser chrome where the browser lets it say so. Both are one line away from silently returning
/// (a dropped meta, a dropped `touch-action`), and neither shows up until someone touches a tablet.
#[test]
fn the_served_pages_refuse_zoom_and_ask_for_the_screen() {
    for html in
        [include_str!("../assets/mk3/index.html"), include_str!("../assets/jam/index.html"), include_str!("../assets/both/both.html")]
    {
        assert!(html.contains("/touch.js"), "the page refuses the double tap and asks for the screen");
        assert!(html.contains("/manifest.webmanifest"), "the page can be installed without chrome");
        assert!(html.contains("apple-mobile-web-app-capable"), "iOS launches it without chrome");
    }
    // A zoom that gets in anyway can't be pinched out: the page moves to what is visible.
    let touch = include_str!("../assets/touch.js");
    assert!(touch.contains("view.offsetLeft") && touch.contains("view.offsetTop"), "the page follows a zoomed view");
    assert!(!include_str!("../assets/both/both.css").contains("100vh"), "the frames size to the page, which follows");
    for css in [include_str!("../assets/mk3/mk3.css"), include_str!("../assets/jam/jam.css"), include_str!("../assets/both/both.css")] {
        // Scoped to the `html, body` rule: a bare `contains("touch-action: none")` was already
        // satisfied by `#surface`, so it would have stayed green with the stage back on the
        // half-honoured `manipulation` — the exact regression this pins.
        let stage = css.split("html, body {").nth(1).expect("the stage rule");
        let stage = &stage[..stage.find('}').expect("a closed rule")];
        assert!(stage.contains("touch-action: none"), "the stage refuses the gestures with the panel: {stage}");
        assert!(!css.contains("touch-action: manipulation"), "nothing falls back to the half-honoured value");
        assert!(css.contains("-webkit-touch-callout: none"), "a long press opens no iOS callout");
    }
}

/// The wheel's four dots are centred on their ring, as the panel's `from_center_size` places them.
/// `left`/`top` address the top-left corner, so a rule without the translate lands every dot half
/// its own size down-right — which reads as a ring that is not centred on the wheel.
#[test]
fn the_page_centres_the_wheels_dots_like_the_panel() {
    let css = include_str!("../assets/mk3/mk3.css");
    let rule = css.split(".mk3-jdot {").nth(1).expect("the wheel's dot rule");
    let rule = &rule[..rule.find('}').expect("a closed rule")];
    assert!(rule.contains("translate(-50%, -50%)"), "the dot's centre sits on the ring, not its corner: {rule}");
}

#[test]
fn the_served_page_paints_the_wheel_like_the_panel() {
    let script = include_str!("../assets/mk3/mk3.js");
    for owned in ["paintWheelDots", "paintKnobFace", "paintTrail", "turnTrail", "style.trail"] {
        assert!(script.contains(owned), "the page mirrors the wheel paint by name");
    }
}

#[test]
fn a_turn_reaches_the_wire() {
    let (mut server, port) = Server::start_paired(Some(0)).expect("the paired server binds");
    let token = server.token().expect("a paired server has a token").to_string();
    let mut ws = connect_with(port, &format!("ws?t={token}"));
    // Settle the LEDs first: the second frame moves nothing but the turn, so only
    // the turn can explain a frame arriving at all.
    let leds = Leds { buttons: [0; 63], pads: [0; 42] };
    server.show(&frame_without_screens(leds.clone()));
    let _ = read_kind(&mut ws, 2, Duration::from_secs(3)).expect("the settled lights arrive");
    let mut frame = frame_without_screens(leds);
    frame.turns = vec![crate::TurnWire { id: "knob3", dir: 1, phase: 90.0, speed: 400.0, age_ms: 12 }];
    server.show(&frame);
    let (_, payload) = read_kind(&mut ws, 2, Duration::from_secs(3)).expect("the turn frame arrives");
    let json: serde_json::Value = serde_json::from_slice(&payload).expect("the lights are JSON");
    let turn = &json["turns"]["knob3"];
    assert_eq!(turn["dir"], 1, "the wire carries the direction");
    assert_eq!(turn["phase"], 90.0, "the wire carries the angle");
    assert_eq!(turn["speed"], 400.0, "the wire carries the speed");
    assert_eq!(turn["age_ms"], 12, "the wire carries the age");
    drop(server);
}

#[test]
fn every_lit_id_reaches_the_page() {
    let script = include_str!("../assets/mk3/mk3.js");
    assert!(script.contains("BUTTON_WHEEL_UP"), "the wheel-button LEDs map to elements");
}

#[test]
fn the_panel_faces_are_served() {
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/logo");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /logo is 200: {head}");
    assert!(head.contains("font/ttf"), "the logo is a font: {head}");
    assert_eq!(body, crate::layout::logo_font(), "the served logo is the app's, override included");
    let (head, body) = http_get(port, "/panel-font");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /panel-font is 200: {head}");
    assert!(head.contains("font/ttf"), "the panel face is a font: {head}");
    assert_eq!(body, include_bytes!("../../../crates/surface/fonts/Roboto-Bold.ttf"), "the served panel face is the painter's Roboto Bold");
}

/// A page is added to the home screen from this port: the icon it names is here.
#[test]
fn the_home_screen_icon_is_served() {
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (head, body) = http_get(port, "/icon-180.png");
    assert!(head.starts_with("HTTP/1.1 200"), "GET /icon-180.png is 200: {head}");
    assert!(head.contains("image/png"), "the icon is a PNG: {head}");
    assert!(body.starts_with(b"\x89PNG"), "a PNG");
    let (head, _) = http_get(port, "/icon-64.png");
    assert!(head.starts_with("HTTP/1.1 404"), "only the sizes the pages name: {head}");
}

#[test]
fn browser_gets_current_load_state_and_focused_preset() {
    use deckard_surface::{Surface, View};
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let mut surface = Surface::new();
    let mut view = View::default();
    view.browser.kind = 6;
    surface.event(&Event::Button("BUTTON_BROWSE", true), &view, Instant::now());
    let mut out = test_frame(0, [0, 0, 0, 255]);
    for (busy, ready) in [(false, false), (true, false), (false, true)] {
        view.browser.busy = busy;
        if busy || ready {
            view.browser.results = vec![("Bright & Wide".into(), false)];
        }
        let (count, picture) = surface.screen_picture(&view).expect("the browser picture changes");
        out.screens = Some((count, crate::mk3_io::ScreenFrame::Picture(std::sync::Arc::new(picture))));
        server.show(&out);
        let (_, payload) = read_kind(&mut ws, 3, Duration::from_secs(3)).expect("screen semantics arrive with the picture");
        let text: serde_json::Value = serde_json::from_slice(&payload).unwrap();
        assert_eq!(text["buttons"][7]["title"], "LOAD");
        assert_eq!(text["buttons"][7]["disabled"], !ready);
        if ready {
            assert_eq!(text["result"], "Bright & Wide");
        }
    }
    let mut late = connect(port);
    let (_, payload) = read_kind(&mut late, 3, Duration::from_secs(3)).expect("late join gets the current semantics");
    let text: serde_json::Value = serde_json::from_slice(&payload).unwrap();
    assert_eq!(text["result"], "Bright & Wide");

    ws.send(Message::from(r#"{"type":"turn","id":"knob8","steps":-1}"#)).unwrap();
    let got = drain_until(&mut server, Duration::from_secs(2), |events| !events.is_empty());
    assert!(matches!(got.as_slice(), [Event::Knob(7, value)] if *value < 0.0), "{got:?}");
}
