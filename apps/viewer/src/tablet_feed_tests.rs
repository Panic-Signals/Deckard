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
/// A tablet turn lights the rims it travels: the sync's frame carries the turn
/// while it shows, or the tablet's encoders turn in the dark.
#[test]
fn the_mk3_view_server_forwards_turns_to_the_tablet() {
    let _hw = crate::mk3_io::Mk3Io::start();
    let mut app = crate::App::default();
    app.new_project();
    app.mk3 = Some(std::sync::Arc::new(crate::mk3_io::Mk3Io::start()));
    app.tablet_mk3.start().expect("the MK3 view serves");
    let port = app.tablet_mk3.port().expect("a live view has a port");
    let token = app.tablet_mk3.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    // knob1's rect, table units: a finger drags right-up across it, the way a
    // tablet turn works. Moves keep the turn fresh (TURN_SHOW is 320ms) while
    // each sync drains the drag while the server loop snapshots whatever is showing.
    let (cx, cy) = (446.0, 512.0);
    let down = |f: u8, x: f64, y: f64| format!(r#"{{"type":"down","finger":{f},"x":{x},"y":{y}}}"#);
    let moved = |f: u8, x: f64, y: f64| format!(r#"{{"type":"move","finger":{f},"x":{x},"y":{y}}}"#);
    ws.send(tungstenite::Message::Text(down(7, cx, cy).into())).expect("the tablet presses the knob");
    for i in 1..=6 {
        std::thread::sleep(Duration::from_millis(120));
        ws.send(tungstenite::Message::Text(moved(7, cx + i as f64 * 8.0, cy - i as f64 * 8.0).into())).expect("the tablet drags");
        let ctx = eframe::egui::Context::default();
        app.mk3_sync(&ctx, &mut Vec::new(), false);
        if frame_has_turns(&mut ws, Duration::from_millis(250)) {
            ws.send(tungstenite::Message::Text(r#"{"type":"up","finger":7}"#.into())).ok();
            app.tablet_mk3.stop();
            return;
        }
    }
    ws.send(tungstenite::Message::Text(r#"{"type":"up","finger":7}"#.into())).ok();
    app.tablet_mk3.stop();
    panic!("no turn reached the tablet");
}

/// Whether any binary frame within `wait` carries a turn for the page to paint.
fn frame_has_turns(ws: &mut tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<std::net::TcpStream>>, wait: Duration) -> bool {
    let end = std::time::Instant::now() + wait;
    while std::time::Instant::now() < end {
        match first_binary(ws, Duration::from_millis(250)) {
            Some(frame) if String::from_utf8_lossy(&frame).contains("turns") => return true,
            Some(_) => continue,
            None => continue,
        }
    }
    false
}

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

#[test]
fn the_pages_point_hits_the_mk3_panels_pad() {
    // The page sends table-space points; the panel must resolve pad1's centre to an
    // event. A point that decodes to nothing is a dead pad on the tablet.
    let pad1 = crate::mk3_layout::controls().iter().find(|c| c.id == "pad1").expect("pad1 exists");
    let mut panel = crate::onscreen_mk3::Panel::default();
    panel.pointer_down(0, pad1.rect.center(), None);
    assert!(!panel.take().is_empty(), "pad1's centre presses pad1");
}

#[test]
fn the_pages_point_hits_the_jam_panels_pad() {
    // Same joint on the Jam side: the page's point must resolve to a pad event.
    let pad = crate::jam_layout::controls().iter().find(|c| c.id == "BUTTON_A1").expect("A1 exists");
    let mut panel = crate::onscreen_jam::Panel::default();
    panel.pointer_down(0, pad.rect.center());
    assert!(!panel.take().is_empty(), "A1's centre presses A1");
}

#[test]
fn the_tablet_press_comes_back_as_light() {
    // The whole loop a user feels: the page's point goes down the view server's socket,
    // the sync drains and plays it, and the script's LED echo comes back on the same
    // socket. Any dead link — intake, drain, dispatch, feed — leaves GROUP_B dark.
    let _hw = crate::mk3_io::Mk3Io::start();
    let mut app = crate::App::default();
    app.new_project();
    app.mk3 = Some(std::sync::Arc::new(crate::mk3_io::Mk3Io::start()));
    app.tablet_mk3.start().expect("the MK3 view serves");
    let port = app.tablet_mk3.port().expect("a live view has a port");
    let token = app.tablet_mk3.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    let group_b = crate::mk3_layout::controls().iter().find(|c| c.id == "BUTTON_GROUP_B").expect("GROUP_B exists");
    let at = group_b.rect.center();
    ws.send(tungstenite::Message::Text(format!(r#"{{"type":"down","finger":7,"x":{},"y":{}}}"#, at.x, at.y).into()))
        .expect("the tablet presses GROUP_B");
    std::thread::sleep(Duration::from_millis(500));
    let ctx = eframe::egui::Context::default();
    for _ in 0..3 {
        app.mk3_sync(&ctx, &mut Vec::new(), false);
    }
    let end = Instant::now() + Duration::from_secs(5);
    let mut lit = false;
    while Instant::now() < end && !lit {
        match ws.read() {
            Ok(tungstenite::Message::Binary(b)) => {
                if b.len() > 5 && b[4] == 2 {
                    let text = String::from_utf8_lossy(&b[5..]).into_owned();
                    lit = text.contains("BUTTON_GROUP_B");
                }
            }
            Ok(_) => continue,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    assert!(lit, "GROUP_B's press echoes back as light on the tablet");
    app.tablet_mk3.stop();
}

#[test]
fn the_page_tracks_presses_on_encoders_and_strip() {
    // The server already turns knob, jog and strip drags into events; the page used to
    // report none of them — no listeners on those elements, so encoder turns died on
    // the glass. One press idiom, wired into every pressable branch.
    let script = include_str!("../assets/mk3/mk3.js");
    assert!(script.contains("function trackPress(el)"), "one press idiom for every pressable");
    assert!(script.matches("trackPress(el)").count() >= 4, "knobs, jog and strip share it with pads and buttons");
}

#[test]
fn a_killed_page_releases_its_fingers() {
    // A touch that never lifts holds its modifier forever — and a held SELECT
    // silences every pad session-wide, hardware included. Both pages release
    // what they still track on the way out.
    for (name, script) in [("mk3", include_str!("../assets/mk3/mk3.js")), ("jam", include_str!("../assets/jam/jam.js"))] {
        assert!(script.contains("function releaseAllFingers()"), "{name} releases its fingers");
        assert!(script.contains("pagehide"), "{name} releases on pagehide");
        assert!(script.contains("visibilitychange"), "{name} releases when hidden");
    }
}

#[test]
fn the_tablet_pad_hit_reaches_the_voice_decision() {
    // LEDs echo through the scripts; sound needs the virtual hit to survive the
    // voice gate: a stale route, select-mode pads, or an empty group swallows it
    // while the lights still dance. Headless there is no engine, so the sync replays
    // the queued hit through `play_note` — which boots the engine exactly like a
    // device hit does — instead of parking it in `pending` forever.
    let _hw = crate::mk3_io::Mk3Io::start();
    let mut app = crate::App::default();
    app.new_project();
    app.mk3 = Some(std::sync::Arc::new(crate::mk3_io::Mk3Io::start()));
    app.tablet_mk3.start().expect("the MK3 view serves");
    let port = app.tablet_mk3.port().expect("a live view has a port");
    let token = app.tablet_mk3.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    let ctx = eframe::egui::Context::default();
    // Sync once with no press: the hit plays from the last frame's route, and with
    // no frame yet there is nothing to play from — the press would be swallowed.
    app.mk3_sync(&ctx, &mut Vec::new(), false);
    let pad2 = crate::mk3_layout::controls().iter().find(|c| c.id == "pad2").expect("pad2 exists");
    let at = pad2.rect.center();
    ws.send(tungstenite::Message::Text(format!(r#"{{"type":"down","finger":7,"x":{},"y":{}}}"#, at.x, at.y).into()))
        .expect("the tablet hits pad 2");
    std::thread::sleep(Duration::from_millis(500));
    app.mk3_sync(&ctx, &mut Vec::new(), false);
    // The route the hit plays from: select-mode pads never sound, by design.
    let route = app.mk3_sinks.last_route().expect("a frame was shown");
    assert!(route.play, "the last frame's route plays pads");
    // No engine headless, so the hit waits in `pending` — and the sync replays it
    // through `play_note`, which boots the engine exactly like a device hit does.
    // A virtual hit that only queues is a note the tablet loses forever.
    let pending = app.mk3_virtual_pads.pending();
    assert!(pending.is_empty(), "the sync replays virtual hits instead of parking them");
    assert_eq!(app.sound, 1, "pad 2's note runs the voice path");
    app.tablet_mk3.stop();
}

#[test]
fn the_pages_point_moves_the_screen_buttons() {
    // The eight display buttons select the screens' pages: pressing through all of
    // them must move at least one light, or taps above the displays die silently.
    let _hw = crate::mk3_io::Mk3Io::start();
    let mut app = crate::App::default();
    app.new_project();
    app.mk3 = Some(std::sync::Arc::new(crate::mk3_io::Mk3Io::start()));
    app.tablet_mk3.start().expect("the MK3 view serves");
    let port = app.tablet_mk3.port().expect("a live view has a port");
    let token = app.tablet_mk3.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    let ctx = eframe::egui::Context::default();
    app.mk3_sync(&ctx, &mut Vec::new(), false);
    // Drain the settle: the first syncs' full dumps, so only post-press lights count.
    let quiet = Instant::now() + Duration::from_secs(2);
    while Instant::now() < quiet {
        match ws.read() {
            Ok(_) => continue,
            Err(_) => std::thread::sleep(Duration::from_millis(20)),
        }
    }
    let mut moved = false;
    for i in 1..=8u32 {
        let id = format!("BUTTON_SCREEN_{i}");
        let b = crate::mk3_layout::controls().iter().find(|c| c.id == id).expect("screen button exists");
        let at = b.rect.center();
        ws.send(tungstenite::Message::Text(format!(r#"{{"type":"down","finger":{i},"x":{},"y":{}}}"#, at.x, at.y).into()))
            .expect("the tablet taps a screen button");
        std::thread::sleep(Duration::from_millis(200));
        app.mk3_sync(&ctx, &mut Vec::new(), false);
        ws.send(tungstenite::Message::Text(format!(r#"{{"type":"up","finger":{i}}}"#).into())).ok();
        let end = Instant::now() + Duration::from_secs(3);
        while Instant::now() < end && !moved {
            match ws.read() {
                Ok(tungstenite::Message::Binary(b)) if b.len() > 5 && b[4] == 2 => {
                    let text = String::from_utf8_lossy(&b[5..]).into_owned();
                    if text.contains("BUTTON_SCREEN_") {
                        moved = true;
                    }
                }
                Ok(_) => continue,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        if moved {
            break;
        }
    }
    assert!(moved, "a screen button tap moves its light");
    app.tablet_mk3.stop();
}

#[test]
fn the_jam_virtual_hit_boots_the_output_path() {
    // Same engineless window as the MK3's: a tablet pad hit before any note must
    // replay through `play_note` — which opens the output and boots the engine —
    // not vanish into an undrained queue.
    let mut app = crate::App::default();
    app.new_project();
    app.tablet_jam.start().expect("the Jam view serves");
    let port = app.tablet_jam.port().expect("a live view has a port");
    let token = app.tablet_jam.token().expect("a live view has a token");
    let mut ws = connect(port, &token);
    let ctx = eframe::egui::Context::default();
    let end = Instant::now() + Duration::from_secs(5);
    while app.tablet_jam.connected_count() == 0 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    app.jam_sync(&ctx, false);
    // The route a real session builds comes from loaded groups; headless there are
    // none, so retain one note to play — the queue-and-replay mechanism, not the
    // scripts' sound mapping, is what this pins.
    app.jam_virtual.retain(deckard_surface::device::PadMap { pads: vec![vec![(0, 0, 60)]], ..Default::default() });
    let pad = crate::jam_layout::controls().iter().find(|c| c.id == "BUTTON_A1").expect("A1 exists");
    let at = pad.rect.center();
    ws.send(tungstenite::Message::Text(format!(r#"{{"type":"down","finger":7,"x":{},"y":{}}}"#, at.x, at.y).into()))
        .expect("the tablet hits A1");
    std::thread::sleep(Duration::from_millis(500));
    app.jam_sync(&ctx, false);
    assert!(app.output.is_some(), "the virtual hit runs the voice path like a device hit");
    app.tablet_jam.stop();
}

/// The panel is fed with no hardware on the wire. Every real session has a reader thread (boot's
/// Launchpad step starts it), and `connected` is false without a Jam — the branch that used to
/// return before the surface ran, leaving the panel with no frame and painting nothing at all.
/// An empty panel, not a dark one: the painter's first guard is "no lights, draw nothing".
#[test]
fn a_panel_with_no_hardware_is_still_fed() {
    let mut app = crate::App::default();
    let panel = std::sync::Arc::new(std::sync::Mutex::new(crate::onscreen_jam::Host { open: true, ..Default::default() }));
    app.jam_panel = Some(panel.clone());
    // A reader that exists with nothing on the wire: exactly what a Jam-less session looks like.
    // The deterministic kind, not a started one — a real reader connects on its own schedule and
    // opens the hardware, which would make this test depend on a sleep and leave a device behind.
    let jam = crate::jam_io::JamIo::test_reader();
    assert!(!jam.connected(), "the reader has nothing on the wire");
    app.jam = Some(jam);
    assert!(app.jam_surface_live(), "an open panel is a client on its own");
    let ctx = eframe::egui::Context::default();
    app.jam_sync(&ctx, false);
    // The device is still there for the next frame: the branch must run the surface rather than
    // close the device and return, which is what left the panel with no frame to paint.
    assert!(app.jam_device.is_some(), "a client with no wire keeps its device");
    app.jam_sync(&ctx, false);
    let fed = panel.lock().unwrap_or_else(|e| e.into_inner()).frame().is_some();
    assert!(fed, "a panel with no hardware still gets a frame; without one it paints nothing");
}
