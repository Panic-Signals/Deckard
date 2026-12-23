//! The Jam page's server, with no browser: the page and the geometry table it reads, the input its
//! gestures become, and the light frames it paints — all over the same sockets a tablet would use.

use crate::jam_lights;
use crate::jam_server::Server;
use deckard_jam::deckard::leds::{Leds, palette};
use deckard_jam::{Event, Touch};
use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::time::{Duration, Instant};
use tungstenite::Message;

type Ws = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

/// How long a test waits for the server thread: it polls every few milliseconds, so this is a
/// generous ceiling rather than a sleep.
const WAIT: Duration = Duration::from_secs(3);

/// A test client: reads time out instead of hanging the suite.
fn connect(port: u16) -> Ws {
    let (mut ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/")).expect("the test client connects");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_millis(250))).expect("a read timeout");
    }
    ws
}

/// One plain-HTTP fetch: the status line's code and the body.
fn fetch(port: u16, path: &str) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("the page connects");
    stream.set_read_timeout(Some(WAIT)).ok();
    let request = format!("GET {path} HTTP/1.1\r\nhost: 127.0.0.1\r\nconnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).expect("the fetch sends");
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).ok();
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").map(|at| at + 4).unwrap_or(raw.len());
    let head = String::from_utf8_lossy(&raw[..split.min(raw.len())]).to_string();
    let code = head.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, raw.get(split..).unwrap_or(&[]).to_vec())
}

/// One light frame off the wire: its sequence number, its kind, and its JSON payload.
fn read_frame(ws: &mut Ws, wait: Duration) -> Option<(u32, u8, Vec<u8>)> {
    let end = Instant::now() + wait;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        match ws.read() {
            Ok(Message::Binary(bytes)) => {
                if bytes.len() < 5 {
                    return None;
                }
                let seq = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
                return Some((seq, bytes[4], bytes[5..].to_vec()));
            }
            Ok(_) => continue,
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => {
                continue;
            }
            Err(_) => return None,
        }
    }
}

/// The lights the page would paint, from a light frame's payload.
fn lights_of(payload: &[u8]) -> serde_json::Value {
    serde_json::from_slice(payload).expect("a light frame is JSON")
}

/// The server's events until `pred` holds, across polls: the server thread queues them as they
/// arrive, so a test waits for the one it wants instead of sleeping.
fn drain_until(server: &mut Server, pred: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    let end = Instant::now() + WAIT;
    let mut acc = Vec::new();
    loop {
        acc.extend(server.events());
        if pred(&acc) || Instant::now() > end {
            return acc;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The middle of the named control, in table units: what a page press sends.
fn centre(id: &str) -> (f64, f64) {
    let rect = crate::jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect;
    (f64::from(rect.center().x), f64::from(rect.center().y))
}

fn down(ws: &mut Ws, finger: u32, id: &str) {
    let (x, y) = centre(id);
    let msg = serde_json::json!({"type":"down","finger":finger,"x":x,"y":y}).to_string();
    ws.send(Message::from(msg)).expect("the down sends");
}

#[test]
fn the_page_serves_the_same_table_the_painter_reads() {
    let (server, port) = Server::start(None).expect("the server binds");
    let (code, body) = fetch(port, "/layout.json");
    assert_eq!(code, 200, "the table is served");
    // Byte for byte what the table serialises: the page and the painter read one table, not two
    // renderings of it (an f32 round-trip through `Value` would compare digits, not the table).
    assert_eq!(
        String::from_utf8(body.clone()).expect("the table is UTF-8"),
        crate::jam_layout::as_json().to_string(),
        "the page gets the table itself"
    );
    let served: serde_json::Value = serde_json::from_slice(&body).expect("the table is JSON");
    let controls = served["controls"].as_array().expect("controls is a list");
    assert_eq!(controls.len(), 124, "every control the panel draws");
    let by_id = |id: &str| controls.iter().find(|c| c["id"] == id).cloned().unwrap_or_else(|| panic!("{id} is served"));
    assert_eq!(by_id("BUTTON_E3")["kind"], "pad", "a matrix cell is a pad");
    assert_eq!(by_id("BUTTON_E3")["cap"], "rgb", "and carries the dark cap");
    assert_eq!(by_id("strip_c")["kind"], "strip", "a strip is a strip");
    assert_eq!(by_id("BUTTON_WHEEL")["kind"], "knob", "the encoder draws as a knob");
    assert_eq!(by_id("BUTTON_PLAY")["cap"], "silicon", "a plain button carries the silicon cap");
    assert_eq!(served["width"], crate::jam_layout::WIDTH, "the page learns the panel's width");
    assert_eq!(served["height"], crate::jam_layout::HEIGHT);
    drop(server);
}

#[test]
fn the_page_itself_and_its_assets_are_served() {
    let (server, port) = Server::start(None).expect("the server binds");
    let (code, body) = fetch(port, "/");
    assert_eq!(code, 200);
    let page = String::from_utf8_lossy(&body).to_string();
    assert!(page.contains("/jam.js") && page.contains("/jam.css"), "the page loads its own assets: {page}");
    assert_eq!(fetch(port, "/jam.js").0, 200, "the script is served");
    assert_eq!(fetch(port, "/jam.css").0, 200, "the stylesheet is served");
    assert_eq!(fetch(port, "/mk3.js").0, 404, "the MK3 client is not this server's to serve");
    assert_eq!(fetch(port, "/nope").0, 404, "anything else is 404");
    drop(server);
}

/// The served script owns no geometry: every dressing number it draws with arrives in
/// `layout.json`, so the page and the panel cannot drift apart again the way the 2.2-wide
/// bars once drifted from the 3.35-wide ones at the same table scale.
#[test]
fn the_served_script_owns_no_geometry() {
    let script = include_str!("../assets/jam/jam.js");
    for owned in [
        "const SEG_W",
        "const METER_HEIGHT",
        "const METER_GAP",
        "const METER_FOOT",
        "const STRIP_BAR_GAP",
        "const METER_SEGMENTS",
        "const STRIP_SEGMENTS",
    ] {
        assert!(!script.contains(owned), "the page reads {owned} from the table, not its own copy");
    }
    assert!(script.contains("layout.dressing"), "the page reads the table's dressing block");
}

#[test]
fn a_page_press_is_the_press_the_hardware_sends() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    down(&mut ws, 0, "BUTTON_PLAY");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button(_, true))));
    assert_eq!(events, vec![Event::Button("PLAY", true)], "the page's press is the decoder's own event");
    // And it reaches the scripts as the constant a hardware press names.
    // And it names the control's own `NI.HW` constant, which is what the app hands the scripts.
    let named = crate::jam_layout::pressed(crate::jam_layout::Input::Button("PLAY")).map(|c| c.id);
    assert_eq!(named, Some("BUTTON_PLAY"), "the press reaches the scripts as the constant a hardware press names");
    let up = serde_json::json!({"type":"up","finger":0}).to_string();
    ws.send(Message::from(up)).expect("the up sends");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button(_, false))));
    assert_eq!(events, vec![Event::Button("PLAY", false)], "the lift releases the same name");
    drop(server);
}

#[test]
fn a_page_strip_touch_is_its_touch_id() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    down(&mut ws, 3, "strip_c");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Strip { .. })));
    match events.as_slice() {
        [Event::Strip { strip, kind, pos, .. }] => {
            assert_eq!((*strip, *kind), (2, Touch::Down), "strip_c is TouchID 2, touched");
            assert!((pos - 0.5).abs() < 1e-3, "the press landed in the middle: {pos}");
        }
        other => panic!("one touch event, got {other:?}"),
    }
    drop(server);
}

#[test]
fn the_page_wheel_turns_the_encoder_and_a_hostile_count_clamps() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    ws.send(Message::from(serde_json::json!({"type":"wheel","steps":2}).to_string())).expect("the wheel sends");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Encoder(_))));
    assert_eq!(events, vec![Event::Encoder(2)], "a tick is the encoder's own event");
    // 2**40 clicks from the network would wrap the cast: the server clamps it, so every report
    // stays inside the device's own signed 4-bit range.
    ws.send(Message::from(serde_json::json!({"type":"wheel","steps":1099511627776i64}).to_string())).expect("the wheel sends");
    let events = drain_until(&mut server, |ev| ev.iter().filter(|e| matches!(e, Event::Encoder(_))).count() >= 5);
    let clicks: Vec<i32> = events.iter().filter_map(|e| if let Event::Encoder(n) = e { Some(*n) } else { None }).collect();
    assert_eq!(clicks.iter().sum::<i32>(), 32, "the hostile count is clamped, not wrapped: {clicks:?}");
    assert!(clicks.iter().all(|n| (-8..=7).contains(n)), "every report is one the device could send: {clicks:?}");
    drop(server);
}

#[test]
fn lights_are_served_through_jam_lights() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut leds = Leds::default();
    assert!(leds.set("matrix_3_5", palette(6, 1)), "a matrix cell lit green, dim");
    assert!(leds.set("play", deckard_jam::deckard::leds::BRIGHT), "a transport button lit");
    assert!(leds.set_strip_segment(2, 11, palette(4, 3)), "the last segment of strip C");
    let mut ws = connect(port);
    server.show(&leds, Vec::new());
    let (_, kind, payload) = read_frame(&mut ws, WAIT).expect("a light frame arrives");
    assert_eq!(kind, 2, "the Jam's one frame kind is lights");
    let lights = lights_of(&payload);
    // The cell resolves exactly as the on-screen panel resolves it: same colour, same drive.
    let cell = jam_lights::control(&leds, "BUTTON_E3").expect("a lit cell");
    assert_eq!(lights["BUTTON_E3"], serde_json::json!([cell.rgb[0], cell.rgb[1], cell.rgb[2], cell.drive]));
    let green = crate::led_palette::PALETTE[6];
    let shown: [u8; 3] = [
        lights["BUTTON_E3"][0].as_u64().unwrap_or(0) as u8,
        lights["BUTTON_E3"][1].as_u64().unwrap_or(0) as u8,
        lights["BUTTON_E3"][2].as_u64().unwrap_or(0) as u8,
    ];
    assert_eq!(shown, green, "colour 6 is the theme's green, served as RGB");
    let button = jam_lights::control(&leds, "BUTTON_PLAY").expect("a lit button");
    assert_eq!(lights["BUTTON_PLAY"], serde_json::json!([button.rgb[0], button.rgb[1], button.rgb[2], button.drive]));
    // A strip is eleven entries, and the one the script lit carries its light.
    let row = lights["strip_c"].as_array().expect("a strip's row is a list");
    assert_eq!(row.len(), deckard_jam::deckard::leds::SEGMENTS, "eleven segments");
    let top = jam_lights::from_palette(palette(4, 3)).expect("the lit segment resolves");
    // Segment 11 is the row's top entry: a strip's row is served top segment first, as both
    // painters draw it.
    assert_eq!(row[0], serde_json::json!([top.rgb[0], top.rgb[1], top.rgb[2], top.drive]), "the lit segment shows");
    assert_eq!(row[10], serde_json::Value::Null, "a segment no script lit is null");
    drop(server);
}

#[test]
fn a_dark_frame_names_no_caps_and_every_strip_row() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    // The retained frame is what a client joining here paints, and the encoder has no light of its
    // own: nothing may claim one.
    server.show(&Leds::default(), Vec::new());
    let (_, _, payload) = read_frame(&mut ws, WAIT).expect("the first frame arrives");
    let lights = lights_of(&payload);
    assert!(lights.get("BUTTON_PLAY").is_none(), "an unlit cap is absent, so the page's `.lit` means what it says");
    assert!(lights.get("BUTTON_WHEEL").is_none(), "the encoder is stateless: no light, ever");
    assert!(lights.get("BUTTON_E3").is_none(), "an unlit matrix cell is absent too");
    let row = lights["strip_c"].as_array().expect("a strip still carries its row, so the page can clear it");
    assert_eq!(row.len(), deckard_jam::deckard::leds::SEGMENTS);
    assert!(row.iter().all(|seg| seg.is_null()), "and every segment is dark");
    drop(server);
}

#[test]
fn nothing_changed_sends_nothing() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    let mut leds = Leds::default();
    assert!(leds.set("play", deckard_jam::deckard::leds::BRIGHT));
    server.show(&leds, Vec::new());
    let first = read_frame(&mut ws, WAIT).expect("the frame arrives");
    // The same lights again: the page is already showing them, so no second frame goes out.
    server.show(&leds, Vec::new());
    assert!(read_frame(&mut ws, Duration::from_millis(300)).is_none(), "an unchanged frame never reaches the wire");
    // A changed one does, with a new sequence number.
    assert!(leds.set("play", deckard_jam::deckard::leds::DIM));
    server.show(&leds, Vec::new());
    let second = read_frame(&mut ws, WAIT).expect("the changed frame arrives");
    assert_ne!(first.0, second.0, "the sequence number moved: {} then {}", first.0, second.0);
    drop(server);
}
/// A turn frame carries nothing but the turn: the encoder's rim paints from it while every
/// cap keeps whatever the last lights frame said — a turn-only frame never touches the caps.
#[test]
fn a_turn_frame_carries_the_encoders_turn() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    // Settle the LEDs first: the second frame moves nothing but the turn, so only
    // the turn can explain a frame arriving at all.
    let leds = Leds::default();
    server.show(&leds, Vec::new());
    let _ = read_frame(&mut ws, WAIT).expect("the settled lights arrive");
    // The encoder turns: the frame carries the turn and no lights.
    server.show(&leds, vec![crate::TurnWire { id: "BUTTON_WHEEL", dir: 1, phase: 90.0, speed: 400.0, age_ms: 12 }]);
    let (_, kind, payload) = read_frame(&mut ws, WAIT).expect("the turn frame arrives");
    assert_eq!(kind, 2, "turns ride the lights kind");
    let json: serde_json::Value = serde_json::from_slice(&payload).expect("the turn frame is JSON");
    assert!(json.get("BUTTON_WHEEL").is_none(), "a turn-only frame names no cap");
    let turn = &json["turns"]["BUTTON_WHEEL"];
    assert_eq!(turn["dir"], 1, "the wire carries the direction");
    assert_eq!(turn["phase"], 90.0, "the wire carries the angle");
    assert_eq!(turn["speed"], 400.0, "the wire carries the rate");
    assert_eq!(turn["age_ms"], 12, "the wire carries the age");
    drop(server);
}

#[test]
fn browser_turn_expiry_preserves_the_full_led_snapshot() {
    let (mut server, port) = Server::start(Some(0)).expect("the server binds");
    let mut ws = connect(port);
    let mut leds = Leds::default();
    assert!(leds.set("play", deckard_jam::deckard::leds::BRIGHT));
    server.show(&leds, Vec::new());
    let (_, _, lit) = read_frame(&mut ws, WAIT).expect("the full snapshot arrives");
    assert!(lights_of(&lit)["BUTTON_PLAY"].is_array());

    ws.send(Message::from(r#"{"type":"wheel","steps":1}"#)).unwrap();
    let (_, _, turn) = read_frame(&mut ws, WAIT).expect("the browser turn arrives");
    assert_eq!(lights_of(&turn)["turns"]["BUTTON_WHEEL"]["dir"], 1);
    let (_, _, expiry) = read_frame(&mut ws, WAIT).expect("the browser turn expires");
    assert_eq!(lights_of(&expiry), serde_json::json!({"turns": {}}));

    let mut late = connect(port);
    let (_, _, retained) = read_frame(&mut late, WAIT).expect("the retained LEDs arrive");
    assert_eq!(retained, lit);
    server.show(&Leds::default(), Vec::new());
    let (_, _, dark) = read_frame(&mut ws, WAIT).expect("the all-off snapshot arrives");
    let lights = lights_of(&dark);
    assert!(lights.get("BUTTON_PLAY").is_none());
    assert!(lights["strip_a"].as_array().unwrap().iter().all(serde_json::Value::is_null));
}

#[test]
fn closing_the_socket_releases_what_it_held() {
    let (mut server, port) = Server::start(None).expect("the server binds");
    let mut ws = connect(port);
    down(&mut ws, 0, "BUTTON_PLAY");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button(_, true))));
    assert!(events.contains(&Event::Button("PLAY", true)), "the press arrived: {events:?}");
    // A dropped client must never leave a button held: closing the socket releases it.
    ws.close(None).ok();
    drop(ws);
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button("play", false))));
    assert!(events.contains(&Event::Button("PLAY", false)), "the release arrived after the close: {events:?}");
    drop(server);
}

#[test]
fn a_token_is_required_beyond_loopback() {
    // The bind rule is structural: a LAN listen without a token is an error, never "LAN and open".
    let refused = Server::start_on("0.0.0.0", None, None);
    assert!(refused.is_err(), "a tokenless LAN bind is refused");
    // Pairing off binds loopback; on, it binds beyond it — the token is what that listen rides on.
    let (off, _) = Server::start(None).expect("the offline bind");
    assert!(off.local_addr().ip().is_loopback(), "switching the token off forces loopback");
    let (on, _) = Server::start_paired(None).expect("the paired bind");
    assert!(!on.local_addr().ip().is_loopback(), "a paired server binds beyond loopback");
    assert!(on.token().is_some(), "and carries the token it was bound for");
    // With a token, an upgrade that does not carry it is closed, not served.
    let (server, port) = Server::start_on("127.0.0.1", None, Some("secret".to_string())).expect("a paired bind");
    assert_eq!(server.token(), Some("secret".to_string()));
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/")).is_err(), "an unpaired upgrade fails");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t=secret")).is_ok(), "the paired one is admitted");
    drop(server);
}

/// The app with the served page as its only Jam client: no reader thread (`App::jam` stays `None`)
/// and no panel, so the surface's lifetime is the page's alone — what T2 gave the panel, the page
/// asks for by itself.
fn served() -> (crate::App, u16) {
    let mut app = crate::App::default();
    app.new_project();
    // (As the app starts up: a test's default App has neither.)
    (app.grid, app.scale) = (deckard_model::PPQ / 4, (60, 0, 0));
    let (server, port) = Server::start(None).expect("the server binds");
    app.jam_serve = Some((port, None));
    app.jam_server = Some(server);
    (app, port)
}

/// One of the app's own frames: the surface (the page's queue, the device's lifetime, the
/// dispatch, the fan-out) — `jam_sync` is the whole of it, because the surface drains every
/// virtual client itself.
fn tick(app: &mut crate::App) {
    app.jam_sync(&eframe::egui::Context::default(), false);
}

/// `n` of the app's own frames, spaced so the server thread's polls land between them.
fn pump(app: &mut crate::App, n: usize) {
    for _ in 0..n {
        std::thread::sleep(Duration::from_millis(10));
        tick(app);
    }
}

/// The app's frames until `pred` holds, across the server thread's polls.
fn ticks_until(app: &mut crate::App, pred: impl Fn(&crate::App) -> bool) {
    let end = Instant::now() + WAIT;
    loop {
        tick(app);
        if pred(app) || Instant::now() > end {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// The next frame the page receives, with the app's own frames running while it waits: the wire
/// frame a script's light change makes is the *next* frame's, so waiting must not stop the ticks.
fn next_frame(app: &mut crate::App, ws: &mut Ws) -> Option<(u32, u8, Vec<u8>)> {
    let end = Instant::now() + WAIT;
    while Instant::now() < end {
        if let Some(frame) = read_frame(ws, Duration::from_millis(50)) {
            return Some(frame);
        }
        tick(app);
    }
    None
}
/// The page is a client only while a browser has it — the same rule the panel has ("open", not
/// "built"). A server listening with nobody on it asks for nothing: no scripts opened, no frame
/// ticked, and the first browser to join is what starts the surface. The last one to leave closes
/// it, so the scripts' `close` runs and the device is dropped, as the panel's departure does.
#[test]
fn the_page_is_a_client_only_while_a_browser_has_it() {
    let (mut app, port) = served();
    // Serving, and nobody has opened the page: the Jam costs nothing.
    tick(&mut app);
    assert!(!app.jam_surface_live(), "no browser has joined the page");
    assert!(app.jam_device.is_none(), "so the scripts are not opened and no frame is ticked");
    // A browser joins, and the next frame is what starts the surface and paints the page.
    let ws = connect(port);
    ticks_until(&mut app, |app| app.jam_device.is_some());
    assert!(app.jam_device.is_some(), "the joined page is the surface's client");
    assert_eq!(app.jam_error, None);
    // It leaves: the last client's departure closes the scripts and drops the device.
    let mut ws = ws;
    ws.close(None).ok();
    drop(ws);
    ticks_until(&mut app, |app| app.jam_device.is_none());
    assert!(app.jam_device.is_none(), "the last page's departure drops the device");
    assert!(!app.jam_surface_live(), "and the surface is off again: no client, no cost");
}

/// The page is the surface's client on its own: with no reader thread and no panel, the scripts run,
/// the page's press reaches them, and the frame the scripts light comes back to the page.
#[test]
fn the_page_lights_from_the_scripts_with_no_reader_and_no_panel() {
    let (mut app, port) = served();
    let mut ws = connect(port);
    // The join is the server thread's: the frame after it is the one that starts the surface.
    ticks_until(&mut app, |app| app.jam_device.is_some());
    assert!(app.jam.is_none(), "no reader thread in the path");
    assert!(app.jam_panel.is_none(), "and no panel");
    assert!(app.jam_device.is_some(), "the page's own client rule opened the Jam's scripts");
    assert_eq!(app.jam_error, None);
    // The frame the page joins into: dark on the group the press below lights.
    let (_, kind, payload) = next_frame(&mut app, &mut ws).expect("the page's first frame");
    assert_eq!(kind, 2, "the page's one frame kind is lights");
    assert!(lights_of(&payload).get("BUTTON_GROUP_B").is_none(), "group B is dark until a script lights it");
    // The page's own press on the group bank's B: the scripts focus group B, and light it.
    down(&mut ws, 0, "BUTTON_GROUP_B");
    ticks_until(&mut app, |app| app.group == 1);
    assert_eq!(app.group, 1, "the page's press reached the scripts: the focused group is B's");
    // And the changed frame reached the page — no reader, no panel, no device on a cable.
    let (_, _, payload) = next_frame(&mut app, &mut ws).expect("the changed frame reaches the page");
    let lit = &lights_of(&payload)["BUTTON_GROUP_B"];
    assert!(lit.is_array(), "the frame the scripts light is the page's: {lit}");
    assert!(lit[3].as_f64().unwrap_or(0.0) > 0.0, "at the level the script asked for: {lit}");
    let up = serde_json::json!({"type":"up","finger":0}).to_string();
    ws.send(Message::from(up)).expect("the up sends");
}

/// A held MUTE and the group bank's B is maschine_jam's own project edit, and it comes off the
/// page's socket: the served page is a writer into the project, not a light show beside it.
#[test]
fn a_page_press_changes_the_project_with_no_reader_and_no_panel() {
    let (mut app, port) = served();
    let mut ws = connect(port);
    ticks_until(&mut app, |app| app.jam_device.is_some());
    assert!(app.jam_device.is_some(), "the page is the surface's client");
    let revision = |app: &crate::App| app.doc.as_ref().expect("a project").borrow().revision();
    let muted = |app: &crate::App| app.doc.as_ref().expect("a project").borrow().project().groups[0].muted;
    assert!(!muted(&app), "group A plays in a fresh project");
    let (opened, heard) = (revision(&app), muted(&app));
    // MUTE held by one finger, the group bank's A pressed by another — the mode's own edit,
    // drained by the frames between them.
    down(&mut ws, 0, "BUTTON_MUTE");
    pump(&mut app, 3);
    down(&mut ws, 1, "BUTTON_GROUP_A");
    ticks_until(&mut app, |app| revision(app) != opened);
    assert!(muted(&app), "the page's MUTE + A muted group A: was {heard}, now {}", muted(&app));
    assert_ne!(revision(&app), opened, "and the project took the edit");
    assert_eq!(app.jam_error, None);
    for finger in 0..2 {
        let up = serde_json::json!({"type":"up","finger":finger}).to_string();
        ws.send(Message::from(up)).expect("the up sends");
    }
}

/// A test client carrying the pairing secret in the upgrade.
fn paired_connect(port: u16, secret: &str) -> Ws {
    let (mut ws, _) = tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={secret}")).expect("the paired client connects");
    if let tungstenite::stream::MaybeTlsStream::Plain(s) = ws.get_mut() {
        s.set_read_timeout(Some(Duration::from_millis(250))).expect("a read timeout");
    }
    ws
}

#[test]
fn the_page_draws_the_shared_canvas_and_stretches_nothing() {
    // One canvas for both panels: the Jam's stage sits in the MK3's taller box, so the
    // page has no vertical match factor to apply — the spare height is moulding.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, js) = fetch(port, "/jam.js");
    assert_eq!(status, 200, "GET /jam.js is 200");
    let js = String::from_utf8_lossy(&js).into_owned();
    assert!(!js.contains("scaleY"), "the page stretches nothing");
    assert!(js.contains("canvas"), "it sizes the box to the canvas");
    drop(_server);
}

#[test]
fn the_combined_page_matches_the_panels_size() {
    // The panels share a canvas, so neither frame carries a match factor: two frames,
    // one box shape, nothing to distort.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, body) = fetch(port, "/both.js");
    assert_eq!(status, 200, "GET /both.js is 200");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(!body.contains("vscale"), "no match factor: the canvases are one shape");
    drop(_server);
}

#[test]
fn the_table_carries_the_type_sizes_and_subs() {
    // The sheet sets no type of its own: the label base is the painter's, in surface
    // units, and every shift function rides its control — the page only scales.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, body) = fetch(port, "/layout.json");
    assert_eq!(status, 200, "GET /layout.json is 200");
    let table: serde_json::Value = serde_json::from_slice(&body).expect("the table parses");
    let size = table["dressing"]["labelSize"].as_f64().expect("dressing names its label size");
    assert!((size - crate::jam_layout::LABEL_SIZE as f64).abs() < 1e-6, "the label size is the painter's: {size}");
    assert!(
        (table["dressing"]["subSize"].as_f64().expect("dressing names its sub size") - crate::jam_layout::SUB_SIZE as f64).abs() < 1e-6,
        "the sub size rides the table too"
    );
    let subs = table["controls"]
        .as_array()
        .expect("controls is an array")
        .iter()
        .filter(|c| c["sub"].as_str().is_some_and(|s| !s.is_empty()))
        .count();
    assert!(subs > 0, "controls carry their shift functions");
    drop(_server);
}

#[test]
fn the_labels_scale_like_the_silkscreen() {
    // No fixed type anywhere: every label reads the table's base size and shrinks
    // to its cap, corner numbers sit in the pad's corner, and shift functions
    // ride above their caps — like the on-screen panel.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, css) = fetch(port, "/jam.css");
    assert_eq!(status, 200, "GET /jam.css is 200");
    let css = String::from_utf8_lossy(&css).into_owned();
    assert!(!css.contains("calc(6 * var(--u))"), "no fixed label size in the sheet");
    for class in [".label", ".corner", ".sub"] {
        assert!(css.contains(class), "the sheet styles {class}");
    }
    let (status, js) = fetch(port, "/jam.js");
    assert_eq!(status, 200, "GET /jam.js is 200");
    let js = String::from_utf8_lossy(&js).into_owned();
    assert!(js.contains("fitLabels"), "labels are fitted after the build");
    drop(_server);
}

#[test]

fn the_lit_cap_matches_the_onscreen_mix() {
    // Unlit the LED owns nothing; lit, the cap mixes its moulding toward the
    // LED's full hue by the drive — computed in the page, like lit_cap, never
    // desaturated toward grey.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, js) = fetch(port, "/jam.js");
    assert_eq!(status, 200, "GET /jam.js is 200");
    let js = String::from_utf8_lossy(&js).into_owned();
    assert!(js.contains("hueAtFull"), "the page scales the LED to full hue");
    drop(_server);
}

#[test]

fn the_panel_faces_match_the_onscreen_materials() {
    // No moulded-in-colour exceptions: Play, Rec and In1 are silicon steel like
    // every other cap, so the unlit sheet carries the moulding's own grey and the
    // LED owns the colour only while lit.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, css) = fetch(port, "/jam.css");
    assert_eq!(status, 200, "GET /jam.css is 200");
    let css = String::from_utf8_lossy(&css).into_owned();
    for id in ["BUTTON_PLAY", "BUTTON_RECORD", "BUTTON_IN1"] {
        assert!(!css.contains(id), "no moulded-in colour for {id}");
    }
    assert!(css.contains("#7c7772"), "the sheet carries the silicon moulding grey");
    assert!(!css.contains("kind-knob::after"), "no tick on the endless encoder");
    let (status, js) = fetch(port, "/jam.js");
    assert_eq!(status, 200, "GET /jam.js is 200");
    let js = String::from_utf8_lossy(&js).into_owned();
    assert!(js.contains("dpad-pill"), "the four-way keys get their pill");
    assert!(js.contains("paintKnobFace"), "the encoder gets its machined face");
    let (status, table) = fetch(port, "/layout.json");
    assert_eq!(status, 200, "GET /layout.json is 200");
    assert!(String::from_utf8_lossy(&table).contains("\"knob\""), "the table carries the knob shares");
    drop(_server);
}

#[test]
fn the_page_has_no_rotate_gate() {
    // Portrait is a layout, not an error: no overlay div, no portrait-only rules —
    // the panel sizes to whatever width it gets, upright or turned.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, body) = fetch(port, "/");
    assert_eq!(status, 200, "GET / is 200");
    assert!(!String::from_utf8_lossy(&body).contains("id=\"rotate\""), "no rotate overlay in the page");
    let (status, css) = fetch(port, "/jam.css");
    assert_eq!(status, 200, "GET /jam.css is 200");
    assert!(!String::from_utf8_lossy(&css).contains("#rotate"), "no rotate rules in the sheet");
    assert!(!String::from_utf8_lossy(&css).contains("orientation"), "no portrait-only rules in the sheet");
    drop(_server);
}

#[test]
fn the_combined_page_names_its_panel_and_links_both_frames() {
    // One page, both panels: the shell names the serving panel (the QR's own),
    // pulls its script and sheet, and leaves no placeholder for the tablet.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, body) = fetch(port, "/both");
    assert_eq!(status, 200, "GET /both is 200");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(body.contains("both.js"), "the page pulls its script");
    assert!(body.contains("both.css"), "the page pulls its sheet");
    assert!(body.contains("window.BOTH_OWN=\"jam\""), "the jam server names its panel");
    assert!(!body.contains("{{OWN}}"), "no placeholder leaks to the tablet");
    let (status, css) = fetch(port, "/both.css");
    assert_eq!(status, 200, "GET /both.css is 200");
    assert!(String::from_utf8_lossy(&css).contains("#both"), "the sheet lays the panels out");
    let (status, js) = fetch(port, "/both.js");
    assert_eq!(status, 200, "GET /both.js is 200");
    let js = String::from_utf8_lossy(&js).into_owned();

    assert!(js.contains("frame-jam") && js.contains("frame-mk3") && js.contains("sib"), "the script aims both frames");
    drop(_server);
}

#[test]
fn the_jam_script_scopes_every_lookup_behind_the_host_prefix() {
    // Each panel script scopes its lookups behind the host's prefix —
    // defense-in-depth now that the combined page frames the single pages in
    // separate documents. With no prefix set the lookups stay bare, so the single
    // page works untouched. The IIFE keeps the script's own top-level bindings
    // out of the shared global scope.
    let (_server, port) = Server::start(Some(0)).expect("the server binds");
    let (status, body) = fetch(port, "/jam.js");
    assert_eq!(status, 200, "GET /jam.js is 200");
    let body = String::from_utf8_lossy(&body).into_owned();
    assert!(body.contains("JAM_PREFIX"), "the host hands the script its prefix");
    for id in ["surface", "status", "join", "join-code", "join-form", "join-host", "join-error"] {
        let bare = format!("getElementById(\"{id}\")");
        assert!(!body.contains(&bare), "no bare lookup of {id}");
    }
    let (status, page) = fetch(port, "/");
    assert_eq!(status, 200, "GET / is 200");
    let page = String::from_utf8_lossy(&page).into_owned();
    assert!(page.contains("id=\"surface\""), "the single page keeps its bare ids");
    drop(_server);
}

#[test]
fn the_short_code_upgrades_like_the_token() {
    // A paired bind carries a token and a code; either one upgrades a socket,
    // and a press over either socket is the hardware's press.
    let (mut server, port) = Server::start_paired(None).expect("the paired bind");
    let token = server.token().expect("a paired server has a token").to_string();
    // A typed code carries no space: the laptop's grouping is display only.
    let code: String = server.code().expect("a paired server has a code").replace(' ', "");
    let mut by_token = paired_connect(port, &token);
    down(&mut by_token, 0, "BUTTON_PLAY");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button(_, true))));
    assert_eq!(events, vec![Event::Button("PLAY", true)], "the token's socket presses like the hardware");
    let mut by_code = paired_connect(port, &code);
    down(&mut by_code, 0, "BUTTON_PLAY");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button(_, true))));
    assert_eq!(events, vec![Event::Button("PLAY", true)], "the code's socket presses like the hardware");
    drop(server);
}

#[test]
fn a_linked_code_upgrades_and_burns_with_the_view() {
    // The app links both panels under one code: it upgrades this server's socket
    // while set, and dies with the view like the token and the code.
    let (server, port) = Server::start_paired(None).expect("the paired bind");
    server.set_linked([4, 4, 4, 5, 5, 5]);
    let linked: String = server.linked_code().expect("a linked server shows its linked code").replace(' ', "");
    drop(paired_connect(port, &linked));
    server.burn();
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={linked}")).is_err(), "a burned link is refused");
    drop(server);
}

#[test]
fn a_burned_view_refuses_its_old_token() {
    // Stopping the view kills the URL: the token and the code both get a refusal, not a socket.
    let (server, port) = Server::start_paired(None).expect("the paired bind");
    let token = server.token().expect("a paired server has a token").to_string();
    let code: String = server.code().expect("a paired server has a code").replace(' ', "");
    server.burn();
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={token}")).is_err(), "a burned token is refused");
    assert!(tungstenite::connect(format!("ws://127.0.0.1:{port}/?t={code}")).is_err(), "a burned code is refused");
    drop(server);
}

#[test]
fn stopping_the_view_drops_its_open_sockets() {
    // The view ends completely: a press works while live, then the burn drops the socket —
    // releases and all, not just the URL.
    let (mut server, port) = Server::start_paired(None).expect("the paired bind");
    let token = server.token().expect("a paired server has a token");
    let mut ws = paired_connect(port, &token);
    down(&mut ws, 0, "BUTTON_PLAY");
    let events = drain_until(&mut server, |ev| ev.iter().any(|e| matches!(e, Event::Button(_, true))));
    assert_eq!(events, vec![Event::Button("PLAY", true)], "the live socket presses");
    server.burn();
    // The run loop notices within a poll: a Close, or the EOF behind it. A read timeout
    // just means not yet — the deadline means never.
    let end = std::time::Instant::now() + WAIT;
    loop {
        match ws.read() {
            Ok(tungstenite::Message::Close(_)) => break,
            Err(tungstenite::Error::Io(e)) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(std::time::Instant::now() < end, "the burned view drops its open socket");
            }
            Err(e) => {
                break;
            }
            Ok(m) => {
                assert!(std::time::Instant::now() < end, "the burned view drops its open socket");
                let _ = m;
            }
        }
    }
    drop(server);
}

#[test]
fn the_served_pages_offer_a_join_screen() {
    // A tablet with no camera types the laptop's code: both pages offer a join screen
    // before their first token, and the code never persists past the tab.
    for (name, script) in [("jam", include_str!("../assets/jam/jam.js")), ("mk3", include_str!("../assets/mk3/mk3.js"))] {
        assert!(script.contains("join"), "the {name} page offers a join screen before its first token");
        assert!(script.contains("sessionStorage"), "the {name} page keeps the code for the tab session");
        assert!(!script.contains("localStorage"), "the {name} code never persists past the tab");
    }
}

/// A page is added to the home screen from this port: the icon it names is here.
#[test]
fn the_home_screen_icon_is_served() {
    let (server, port) = Server::start(None).expect("the server binds");
    let (code, body) = fetch(port, "/icon-180.png");
    assert_eq!(code, 200);
    assert!(body.starts_with(b"\x89PNG"), "a PNG");
    assert_eq!(fetch(port, "/icon-64.png").0, 404, "only the sizes the pages name");
    drop(server);
}
