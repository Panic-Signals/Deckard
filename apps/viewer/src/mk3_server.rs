//! The browser client's server: one more sink in the seam, enabled only when
//! `--serve` is set. A thread owns the listener and every socket: non-blocking
//! accepts, polled reads, closed or errored sockets removed. Frames travel out
//! as binary WebSocket messages, pointer and wheel contact comes back as JSON
//! and decodes through that client's own [`Panel`](crate::onscreen_mk3::Panel):
//! one panel per client, so two clients never share gesture state, and a
//! closed socket releases what it held into the server's event queue.
//!
//! Wire output (app → client), binary:
//! `[u32 LE count][u8 kind=1][PNG bytes]` for a screen frame,
//! `[u32 LE count][u8 kind=2][JSON lights]` for a light change. The count is
//! always `Mk3Out`'s screen counter, so a client tells a repeated frame from
//! a new one. Wire input (client → app), JSON, one message per client event:
//! `{"type":"down"|"up"|"move","finger":N,"x":F,"y":F,"p":F?}` and
//! `{"type":"wheel","steps":N}`. Unknown types are ignored, never a disconnect.
//!
//! `show` runs on the frame thread: it copies the screens only when the change
//! counter moved, and the PNG encoding happens on the server thread. The
//! outbox is bounded (`sync_channel(4)`): when it is full the frame is
//! dropped — a slow client is a dropped frame, never a stalled app.
//!
//! The same listener also serves the page itself over plain HTTP, told apart
//! from a client by peeking for the upgrade headers (the peek consumes
//! nothing, so the handshake replays nothing): `GET /` the page,
//! `GET /mk3.css` and `GET /mk3.js` its assets (embedded with `include_str!`,
//! the way the surface ships its Lua), `GET /layout.json` the geometry table,
//! `GET /ws` the upgrade. Anything else is 404. With pairing on, the upgrade
//! carries `?t=<token>` and anything without it gets a 403 and a closed
//! connection, never a hanging one.

use crate::Mk3Out;
use crate::mk3_sink::Mk3Sink;
use crate::onscreen_mk3::Panel;
use crate::serve_pairing::Session;
use deckard_mk3::Event;
mod display;

use deckard_mk3::leds::Leds;
use std::collections::HashMap;
use std::io;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// The screens' size, as [`Mk3Out`] documents: one 960 × 272 RGBA image.
const SCREEN_W: u32 = 960;
/// The screens' height, as [`Mk3Out`] documents.
const SCREEN_H: u32 = 272;
/// A screen frame's kind byte on the wire.
const KIND_SCREEN: u8 = 1;
/// A light change's kind byte on the wire.
const KIND_LIGHTS: u8 = 2;
const KIND_DISPLAY: u8 = 3;
/// Frames the server thread may lag behind by before `show` drops instead of
/// waiting: a slow client is a dropped frame, not a stalled app.
const OUTBOX_CAP: usize = 4;
/// How long a connect may take to finish its handshake before it is dropped.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a peer that guessed wrong three times waits before its next try is checked:
/// the slow is a delay, never a lock — the right code still verifies afterwards.
const SLOW_RETRY: Duration = Duration::from_secs(1);
/// Handshakes in flight past which a new connect is dropped instead of spawning:
/// each holds a short-lived thread, so a scan of the LAN port must not grow them
/// without bound.
const MAX_PENDING_HANDSHAKES: usize = 32;
/// How long a socket may sit idle before the thread pings it, so a vanished
/// client is noticed instead of held onto.
const PING_IDLE: Duration = Duration::from_secs(20);
/// The poll cadence: accepts, the outbox and every socket, then a breath so
/// the thread never spins hot. Input latency stays under one frame either way.
const POLL_PAUSE: Duration = Duration::from_millis(5);
/// The page the tablet touches, embedded the way the surface ships its Lua:
/// no filesystem reads at runtime, so the binary serves the whole client.
const INDEX_HTML: &str = include_str!("../assets/mk3/index.html");
/// The page's stylesheet: dark chrome only, no rectangles (see `mk3.css`).
const MK3_CSS: &str = include_str!("../assets/mk3/mk3.css");
/// The page's script: every control comes from `/layout.json` (see `mk3.js`).
const MK3_JS: &str = include_str!("../assets/mk3/mk3.js");
/// The combined page and its script and sheet: both panels in two frames.
const BOTH_HTML: &str = include_str!("../assets/both/both.html");
const BOTH_CSS: &str = include_str!("../assets/both/both.css");
const BOTH_JS: &str = include_str!("../assets/both/both.js");
/// The page's touch policy — the double tap refused, the first touch asking for the screen — and
/// the manifest that makes an installed launch chrome-free: one gesture is the most a browser
/// allows, and the manifest is what a home-screen shortcut reads (see `touch.js`).
const TOUCH_JS: &str = include_str!("../assets/touch.js");
const MANIFEST: &str = include_str!("../assets/manifest.webmanifest");
/// The panel's label face: the same Roboto Bold the painter draws caps in
/// (`deckard-mk3`), so the page sets type in it instead of the browser default.
/// Apache 2.0 (see `crates/surface/fonts/LICENSE-Roboto.txt`).
const PANEL_FONT: &[u8] = include_bytes!("../../../crates/surface/fonts/Roboto-Bold.ttf");

/// One frame's worth of work for the server thread: the LEDs when they
/// changed, the screens when the counter moved, the turns still showing, and
/// the screen counter the light message carries even when the screens did not move.
struct ToServer {
    leds: Option<Leds>,
    screens: Option<(u64, crate::mk3_io::ScreenFrame)>,
    turns: Vec<crate::TurnWire>,
    count: u64,
}

/// The browser client's server: a sink that is enabled only when `serve` is
/// set. `show` never blocks; the thread encodes and broadcasts. Pairing rides
/// on the upgrade's `?t=` query (see [`Server::start_paired`]); the bind rule
/// is structural — a non-loopback listen needs the token, so switching the
/// token off forces loopback.
pub struct Server {
    tx: SyncSender<ToServer>,
    inbox: Arc<Mutex<Vec<Event>>>,
    last_leds: Option<Leds>,
    last_screen: Option<u64>,
    pending_screen: Option<(u64, crate::mk3_io::ScreenFrame)>,
    /// The view's secrets: the token and code upgrades check, burned on stop. Shared with
    /// the handshake threads, so a burn lands on every live socket.
    session: Arc<Mutex<Session>>,
    /// How many browsers are on it right now: what the tablet view's live count reads.
    clients: Arc<AtomicUsize>,
    /// What the listener bound: loopback without a token, all interfaces with one.
    addr: SocketAddr,
}

/// Bind, waiting out a port that a stopping view has not released yet.
///
/// `stop` only signals the serving thread: the listener lives on that thread, so it closes a few
/// milliseconds later. Binding the tablet's fixed port immediately after a stop would otherwise
/// fail with `AddrInUse` and the view would fall back to an ephemeral port — the one thing a saved
/// tablet address cannot survive.
fn bind_soon(addr: &str, port: Option<u16>) -> io::Result<TcpListener> {
    let Some(port) = port else {
        // A free port cannot collide: the system picks one that is not in use.
        return TcpListener::bind((addr, 0));
    };
    let mut last = None;
    for _ in 0..20 {
        match TcpListener::bind((addr, port)) {
            Ok(listener) => return Ok(listener),
            Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap_or_else(|| io::Error::new(io::ErrorKind::AddrInUse, format!("port {port} is in use"))))
}

impl Server {
    /// Bind loopback, no pairing token: the offline and test path. Upgrades need
    /// no `?t=`, and the server never listens beyond this machine.
    pub fn start(port: Option<u16>) -> io::Result<(Server, u16)> {
        Self::start_on("127.0.0.1", port, None)
    }

    /// Bind all interfaces with a fresh pairing token: the tablet-on-the-LAN
    /// path. Upgrades carry `?t=<token>`; anything else gets a 403 and a close.
    pub fn start_paired(port: Option<u16>) -> io::Result<(Server, u16)> {
        Self::start_session("0.0.0.0", port, Session::start())
    }

    /// Bind `addr`, requiring `token` for every non-loopback listen: a tokenless
    /// LAN bind is an error, never "LAN and open". There is no other shape to
    /// ask for, so switching the token off forces loopback structurally.
    pub fn start_on(addr: &str, port: Option<u16>, token: Option<String>) -> io::Result<(Server, u16)> {
        let session = match token {
            Some(token) => Session::with_token(token),
            None => Session::open(),
        };
        Self::start_session(addr, port, session)
    }

    /// Bind `addr` for one session: a tokenless (unpaired) session is a loopback-only listen,
    /// never "LAN and open" — there is no other shape to ask for, so switching pairing off
    /// forces loopback structurally.
    fn start_session(addr: &str, port: Option<u16>, session: Session) -> io::Result<(Server, u16)> {
        let ip: IpAddr =
            addr.parse().map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, format!("a bad bind address {addr}: {e}")))?;
        if session.paired_token().is_none() && !ip.is_loopback() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a pairing token is required to serve beyond loopback"));
        }
        let listener = bind_soon(addr, port)?;
        listener.set_nonblocking(true)?;
        let local = listener.local_addr()?;
        let bound = local.port();
        let (tx, rx) = sync_channel::<ToServer>(OUTBOX_CAP);
        let inbox: Arc<Mutex<Vec<Event>>> = Arc::default();
        let serving = Arc::clone(&inbox);
        let session = Arc::new(Mutex::new(session));
        let thread_session = Arc::clone(&session);
        let clients: Arc<AtomicUsize> = Arc::default();
        let watching = Arc::clone(&clients);
        std::thread::Builder::new().name("mk3-server".into()).spawn(move || run(listener, rx, serving, thread_session, watching))?;
        Ok((Server { tx, inbox, last_leds: None, last_screen: None, pending_screen: None, session, addr: local, clients }, bound))
    }

    /// The pairing token upgrades must carry, if pairing is on. Owned: the live session
    /// sits behind the handshake threads' lock, so the server hands out a copy.
    pub fn token(&self) -> Option<String> {
        self.session.lock().ok().and_then(|s| s.paired_token().map(str::to_string))
    }

    /// The six-digit code a codeless tablet types, if pairing is on. Display form
    /// (`"482 916"`): the wire ignores the space, so a typed code carries none.
    pub fn code(&self) -> Option<String> {
        self.session.lock().ok().and_then(|s| s.paired_code())
    }

    /// The linked code the app set for the combined tablet, if pairing is on.
    /// Display form like `code`: upgrades this server's sockets until cleared
    /// or burned.
    pub fn linked_code(&self) -> Option<String> {
        self.session.lock().ok().and_then(|s| s.linked_code_string())
    }

    /// Link this panel under the combined code.
    pub fn set_linked(&self, code: [u8; 6]) {
        if let Ok(mut session) = self.session.lock() {
            session.set_linked(code);
        }
    }

    /// Clear the linked code: the combined credential dies, the panel's own
    /// secrets are untouched.
    pub fn clear_linked(&self) {
        if let Ok(mut session) = self.session.lock() {
            session.clear_linked();
        }
    }

    /// Stop the view: the token and the code die, and every later upgrade is refused.
    /// The run loop drops the sockets still open within a poll, releases and all.
    pub fn burn(&self) {
        if let Ok(mut session) = self.session.lock() {
            session.burn();
        }
    }

    /// How many browsers are on the page right now: what the tablet view's live count reads.
    /// The server thread stores it every poll; the app only reads.
    pub fn connected_count(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }
    /// What the listener bound.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }
}

impl Mk3Sink for Server {
    /// Queue what changed for the server thread — the screens only when the
    /// counter moved, the LEDs only when they moved, the turns whenever any are
    /// showing — and return at once in every case, including a full channel:
    /// `try_send` drops instead of waiting.
    fn show(&mut self, out: &Mk3Out) {
        if let Some((n, _)) = &out.screens
            && Some(*n) != self.last_screen
        {
            self.pending_screen = out.screens.clone();
        }
        let leds_moved = Some(&out.leds) != self.last_leds.as_ref();
        if self.pending_screen.is_none() && !leds_moved && out.turns.is_empty() {
            return;
        }
        let count = self.pending_screen.as_ref().map(|(n, _)| *n).or(self.last_screen);
        let msg = ToServer {
            leds: leds_moved.then(|| out.leds.clone()),
            screens: self.pending_screen.clone(),
            turns: out.turns.clone(),
            count: count.unwrap_or(0),
        };
        if self.tx.try_send(msg).is_ok() {
            self.pending_screen = None;
            self.last_screen = count;
            if leds_moved {
                self.last_leds = Some(out.leds.clone());
            }
        }
    }

    /// Input the server thread decoded since the last frame.
    fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.inbox.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// Whether any control's colour LED is flashing now, as
    /// [`Host`](crate::onscreen_mk3::Host) reports it: the app repaints on the
    /// [`crate::mk3_lights`] cadence while one is, so the page never animates
    /// but never freezes on a flash either.
    fn wants_frames(&self) -> bool {
        let Some(leds) = &self.last_leds else { return false };
        crate::mk3_layout::controls().iter().any(|c| {
            let Some(name) = crate::mk3_layout::led(c.id) else { return false };
            let Some(byte) = leds.get(&name) else { return false };
            deckard_mk3::leds::is_colour(&name) && matches!(byte >> 2, 1..=17) && byte & 1 != 0
        })
    }
}

/// One browser client: its stable id (the key to its panel), the socket, and
/// when it last spoke, so idle ones get a ping. Each client keeps its own
/// panel entry, already tracked separately from the token check above.
struct Client {
    id: usize,
    ws: tungstenite::WebSocket<TcpStream>,
    active: Instant,
    /// The turns already on this tablet's rims, by control: a frame goes out only
    /// when the set changes, so a held turn does not spam the socket.
    turns: Vec<(&'static str, i8, u32, u32)>,
}

/// The server thread: accept, upgrade, register the retained frame, then loop
/// over accepts, the outbox and every socket. Nothing here touches the app
/// state: frames arrive through `rx`, input leaves through `inbox`. The token
/// is the pairing secret every upgrade must carry, if pairing is on.
fn run(
    listener: TcpListener,
    rx: Receiver<ToServer>,
    inbox: Arc<Mutex<Vec<Event>>>,
    session: Arc<Mutex<Session>>,
    watching: Arc<AtomicUsize>,
) {
    let mut panels: HashMap<usize, Panel> = HashMap::new();
    let mut next_id: usize = 0;
    let mut clients: Vec<Client> = Vec::new();
    // The latest of each kind, framed and ready: a client joining between
    // redraws gets the current picture at once, never a blank page.
    let mut screen: Option<(u64, Vec<u8>)> = None;
    let mut lights: Option<(u64, Vec<u8>)> = None;
    let mut display: Option<(u64, Vec<u8>)> = None;
    let mut previous_display = Vec::new();
    // Handshakes in flight: each new connect is classified on its own thread, so a
    // silent socket never holds the loop; an established socket comes back over
    // `ready` and joins non-blockingly with the retained frame.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Option<tungstenite::WebSocket<TcpStream>>>();
    let mut pending: usize = 0;
    loop {
        accept_all(&listener, &ready_tx, &mut pending, &session);
        while let Ok(done) = ready_rx.try_recv() {
            pending = pending.saturating_sub(1);
            if let Some(ws) = done {
                admit(ws, &mut clients, &mut panels, &mut next_id, [&display, &screen, &lights]);
            }
        }
        // A busy display may produce continuously. Take at most one queue's worth
        // per poll, and only paint the newest screen. Socket accepts and input
        // must still run even when the UI refills the outbox as we drain it.
        let mut dropped = false;
        let mut screen_update = None;
        let mut led_update = None;
        let mut turns = Vec::new();
        let mut count = 0;
        for _ in 0..OUTBOX_CAP {
            match rx.try_recv() {
                Ok(msg) => {
                    screen_update = msg.screens.or(screen_update);
                    led_update = msg.leds.or(led_update);
                    turns = msg.turns;
                    count = msg.count;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    dropped = true;
                    break;
                }
            }
        }
        if let Some((n, picture)) = screen_update {
            let description = match &picture {
                crate::mk3_io::ScreenFrame::Picture(picture) => Some(display::Display::from_ops(&picture.ops)),
                crate::mk3_io::ScreenFrame::Pixels(_) if display.is_some() => Some(display::Display::default()),
                crate::mk3_io::ScreenFrame::Pixels(_) => None,
            };
            if let Some(description) = description
                && let Ok(json) = serde_json::to_vec(&description.json())
                && json != previous_display
            {
                let framed = frame(n, KIND_DISPLAY, &json);
                broadcast(&mut clients, &mut panels, &inbox, &framed);
                display = Some((n, framed));
                previous_display = json;
            }
            if let Some(png) = encode_png(&picture.into_pixels()) {
                let framed = frame(n, KIND_SCREEN, &png);
                broadcast(&mut clients, &mut panels, &inbox, &framed);
                screen = Some((n, framed));
            }
        }
        let now = Instant::now();
        if let Some(leds) = &led_update {
            // Keep a full snapshot for new clients, including an empty one when all LEDs are off.
            let framed = frame(count, KIND_LIGHTS, &lights_json(Some(leds), &[], now));
            broadcast(&mut clients, &mut panels, &inbox, &framed);
            lights = Some((count, framed));
        }
        if !turns.is_empty() {
            let framed = frame(count, KIND_LIGHTS, &lights_json(None, &turns, now));
            broadcast(&mut clients, &mut panels, &inbox, &framed);
        }
        poll_clients(&mut clients, &mut panels, &inbox);
        // Each tablet's own drags light its own rims: a frame goes out only when
        // the showing set changes, so a held turn neither spams the socket nor
        // freezes mid-gesture. The retained frame above covers only the LEDs.
        {
            let now = Instant::now();
            let count = lights.as_ref().map(|(n, _)| *n).unwrap_or(0);
            let mut dead = Vec::new();
            for (i, client) in clients.iter_mut().enumerate() {
                let showing: Vec<crate::TurnWire> = panels.get(&client.id).map(|panel| panel.fresh_turns(now)).unwrap_or_default();
                let key: Vec<(&'static str, i8, u32, u32)> =
                    showing.iter().map(|t| (t.id, t.dir, t.phase.to_bits(), t.speed.to_bits())).collect();
                if key != client.turns {
                    let json = lights_json(None, &showing, now);
                    if push(&mut client.ws, &frame(count, KIND_LIGHTS, &json)) {
                        client.turns = key;
                    } else {
                        dead.push(i);
                    }
                }
            }
            for i in dead.into_iter().rev() {
                remove_client(&mut clients, &mut panels, &inbox, i);
            }
        }
        // A burned session ends the view completely: later upgrades are refused by the
        // handshake, and the sockets still open drop here — through the same removal
        // as a dead client, so nothing stays held. A poisoned lock keeps serving.
        // A burned session ends its sockets; a dropped server ends the thread. The two are not the
        // same thing: `burn` kills the secrets while the owner may still be alive (its port keeps
        // answering 403), and only the app dropping the server frees the listener. That return is
        // what releases the tablet's port — without it the thread outlived every stop and held it
        // for the rest of the session, so a restart could never take it back.
        if dropped || session.lock().map(|s| s.is_burned()).unwrap_or(false) {
            for i in (0..clients.len()).rev() {
                remove_client(&mut clients, &mut panels, &inbox, i);
            }
        }
        if dropped {
            return;
        }
        // What the tablet view's live count reads: a browser on the page is a client,
        // a listener nobody joined is not.
        watching.store(clients.len(), Ordering::Relaxed);
        std::thread::sleep(POLL_PAUSE);
    }
}

/// Take every pending connect without blocking the loop: each new socket is
/// classified and handshook on its own short-lived thread (a silent connect or a
/// trickling head holds only its thread, up to `HANDSHAKE_TIMEOUT`), and an
/// established socket comes back over `ready` for the loop to admit. Past
/// `MAX_PENDING_HANDSHAKES` in flight, a new connect is dropped instead of
/// spawning: the loop never waits, whatever the LAN sends it.
fn accept_all(
    listener: &TcpListener,
    ready: &std::sync::mpsc::Sender<Option<tungstenite::WebSocket<TcpStream>>>,
    pending: &mut usize,
    session: &Arc<Mutex<Session>>,
) {
    loop {
        let stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
            Err(_) => return,
        };
        if *pending >= MAX_PENDING_HANDSHAKES {
            continue;
        }
        *pending += 1;
        let (tx, ses) = (ready.clone(), Arc::clone(session));
        if std::thread::Builder::new()
            .name("mk3-handshake".into())
            .spawn(move || {
                let _ = tx.send(handshake(stream, &ses));
            })
            .is_err()
        {
            *pending = pending.saturating_sub(1);
        }
    }
}

/// One connect's handshake, on its own thread: peek, classify (a page fetch vs.
/// an upgrade), serve or refuse HTTP directly, or complete the WebSocket upgrade.
/// `None` is a served page, a refused token, a timeout or a failed upgrade — in
/// every case the loop never waited for it.
fn handshake(stream: TcpStream, session: &Arc<Mutex<Session>>) -> Option<tungstenite::WebSocket<TcpStream>> {
    // Peek before touching: a browser page fetch is plain HTTP, a client
    // is a WebSocket upgrade, and the peek consumes nothing, so the
    // upgrade path hands the stream to tungstenite exactly as before.
    let head = peek_request(&stream)?;
    let wants_ws = is_upgrade(&head) && matches!(request_path(&head), Some("/") | Some("/ws"));
    if !wants_ws {
        serve_http(stream);
        return None;
    }
    // Pairing: the token rides the upgrade's `?t=` query. A refused client
    // gets a closed connection, not a hanging one.
    // Pairing: the token or the session code rides the upgrade's `?t=` query. A refused
    // client gets a closed connection, not a hanging one; a wrong guess slows its peer,
    // never the code.
    let peer = stream.peer_addr().map(|a| a.to_string()).unwrap_or_default();
    let got = request_target(&head).and_then(query_token);
    let slowed = session.lock().map(|s| !s.may_try(&peer)).unwrap_or(true);
    if slowed {
        std::thread::sleep(SLOW_RETRY);
    }
    let mut secrets = match session.lock() {
        Ok(secrets) => secrets,
        // Poisoned: fail closed, like a refused token.
        Err(_) => return None,
    };
    match got {
        Some(got) if secrets.accepts(got) => {}
        // No query at all: only an unpaired (loopback) session admits without one.
        None if !secrets.is_paired() => {}
        _ => {
            secrets.note_wrong(&peer);
            refuse_http(stream);
            return None;
        }
    }
    // The handshake runs blocking (with a timeout); the polls stay non-blocking.
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok();
    tungstenite::accept(stream).ok()
}

/// Admit an established socket, non-blockingly, with the retained frame first so
/// a client joining between redraws paints at once. A slow join is a dropped
/// retained frame, never a stall.
fn admit(
    ws: tungstenite::WebSocket<TcpStream>,
    clients: &mut Vec<Client>,
    panels: &mut HashMap<usize, Panel>,
    next_id: &mut usize,
    retained: [&Option<(u64, Vec<u8>)>; 3],
) {
    let mut client = Client { id: *next_id, ws, active: Instant::now(), turns: Vec::new() };
    client.ws.get_mut().set_read_timeout(None).ok();
    if client.ws.get_mut().set_nonblocking(true).is_err() {
        return;
    }
    if retained.into_iter().filter_map(Option::as_ref).all(|(_, framed)| push(&mut client.ws, framed)) {
        let id = client.id;
        clients.push(client);
        panels.insert(id, Panel::default());
        *next_id += 1;
    }
}

/// Peek at a fresh connect without consuming a byte: `Some` carries the full
/// HTTP head the client already sent, `None` when nothing arrived before the
/// handshake timeout or the socket is already gone. The stream stays
/// untouched, so the upgrade path replays nothing.
fn peek_request(stream: &TcpStream) -> Option<Vec<u8>> {
    let start = Instant::now();
    let mut buf = vec![0u8; 8192];
    loop {
        match stream.peek(&mut buf) {
            Ok(n) => {
                if n > 0 && (buf[..n].windows(4).any(|w| w == b"\r\n\r\n") || n == buf.len()) {
                    return Some(buf[..n].to_vec());
                }
                if n == 0 || start.elapsed() > HANDSHAKE_TIMEOUT {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                if start.elapsed() > HANDSHAKE_TIMEOUT {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
}

/// Whether the peeked head carries a WebSocket upgrade: the page's plain
/// fetches never do, so this tells `GET /` the page apart from `GET /` the
/// socket. Case-insensitive; tungstenite validates for real on the upgrade path.
fn is_upgrade(head: &[u8]) -> bool {
    let lower = head.to_ascii_lowercase();
    lower.windows(7).any(|w| w == b"upgrade") && lower.windows(9).any(|w| w == b"websocket")
}

/// The request target of the peeked head's request line (`/mk3.js?x=1` reads
/// as `/mk3.js`): `None` when the head is not a `GET` request line at all,
/// which answers the same as an unknown path — 404.
fn request_path(head: &[u8]) -> Option<&str> {
    let line = head.split(|b| *b == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let mut parts = line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    Some(target.split('?').next().unwrap_or(target))
}

/// The request target with its query kept (`/ws?t=abc` whole): the upgrade's
/// pairing token rides there. `None` when the head is not a `GET` line at all.
fn request_target(head: &[u8]) -> Option<&str> {
    let line = head.split(|b| *b == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let mut parts = line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    parts.next()
}

/// The `t` query of a request target (`/ws?t=abc` reads `abc`): `None` when
/// absent or empty.
fn query_token(target: &str) -> Option<&str> {
    target.split_once('?')?.1.split('&').find_map(|p| p.strip_prefix("t=").filter(|v| !v.is_empty()))
}

/// Refuse an upgrade without the pairing token: 403, then close. Never a hang.
/// The token itself never appears in the answer.
fn refuse_http(stream: TcpStream) {
    let mut stream = stream;
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok();
    // The peek consumed nothing, so drain the head before answering: unread
    // bytes on a closing socket risk a RST.
    let mut seen = Vec::new();
    let mut chunk = [0u8; 1024];
    while !seen.windows(4).any(|w| w == b"\r\n\r\n") && seen.len() <= 16384 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => seen.extend_from_slice(&chunk[..n]),
            Err(_) => return,
        }
    }
    let body = b"pairing token required";
    let head = format!(
        "HTTP/1.1 403 Forbidden\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}
/// Answer one plain-HTTP fetch and close: the page, its assets and faces, the
/// geometry table, and 404 for everything else — including `GET /ws` without
/// upgrade headers, which is a fetch, not a socket.
fn serve_http(stream: TcpStream) {
    let mut stream = stream;
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok();
    // The peek consumed nothing, so drain the head this side already saw,
    // then answer and close: unread bytes on a closing socket risk a RST.
    let mut seen = Vec::new();
    let mut chunk = [0u8; 1024];
    while !seen.windows(4).any(|w| w == b"\r\n\r\n") && seen.len() <= 16384 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => seen.extend_from_slice(&chunk[..n]),
            Err(_) => return,
        }
    }
    let (status, mime, body): (&str, &str, Vec<u8>) = match request_path(&seen) {
        Some("/") => ("200 OK", "text/html; charset=utf-8", INDEX_HTML.as_bytes().to_vec()),
        Some("/mk3.css") => ("200 OK", "text/css; charset=utf-8", MK3_CSS.as_bytes().to_vec()),
        Some("/mk3.js") => ("200 OK", "application/javascript; charset=utf-8", MK3_JS.as_bytes().to_vec()),
        Some("/logo") => ("200 OK", "font/ttf", crate::layout::logo_font()),
        Some("/panel-font") => ("200 OK", "font/ttf", PANEL_FONT.to_vec()),
        Some("/layout.json") => ("200 OK", "application/json; charset=utf-8", crate::mk3_layout::as_json().to_string().into_bytes()),
        Some("/both") => ("200 OK", "text/html; charset=utf-8", BOTH_HTML.replace("{{OWN}}", "mk3").into_bytes()),
        Some("/both.css") => ("200 OK", "text/css; charset=utf-8", BOTH_CSS.as_bytes().to_vec()),
        Some("/both.js") => ("200 OK", "application/javascript; charset=utf-8", BOTH_JS.as_bytes().to_vec()),
        Some("/controller-access.js") => {
            ("200 OK", "application/javascript; charset=utf-8", include_bytes!("../assets/controller-access.js").to_vec())
        }
        Some("/controller-access.css") => ("200 OK", "text/css; charset=utf-8", include_bytes!("../assets/controller-access.css").to_vec()),
        Some("/touch.js") => ("200 OK", "application/javascript; charset=utf-8", TOUCH_JS.as_bytes().to_vec()),
        Some("/manifest.webmanifest") => ("200 OK", "application/manifest+json", MANIFEST.as_bytes().to_vec()),
        path => match path.and_then(crate::web_icon::png) {
            Some(png) => ("200 OK", "image/png", png),
            None => ("404 Not Found", "text/plain; charset=utf-8", b"not found".to_vec()),
        },
    };
    // `no-store`: the tablet holds these sheets across reloads, and a stale one looks exactly like a
    // bug in the page, so every asset is re-fetched instead of revalidated.
    let head = format!(
        "HTTP/1.1 {status}\r\ncontent-type: {mime}\r\ncache-control: no-store\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(&body);
    let _ = stream.flush();
}

/// Read every socket dry: JSON input decodes through that client's own panel
/// into the inbox, a closed or errored socket releases what it held and is
/// removed. Unknown or malformed input is ignored, never a disconnect.
fn poll_clients(clients: &mut Vec<Client>, panels: &mut HashMap<usize, Panel>, inbox: &Arc<Mutex<Vec<Event>>>) {
    let mut dead = Vec::new();
    for (i, client) in clients.iter_mut().enumerate() {
        let mut gone = false;
        loop {
            match client.ws.read() {
                Ok(tungstenite::Message::Text(text)) => {
                    client.active = Instant::now();
                    let panel = panels.entry(client.id).or_default();
                    decode_input(&text, panel);
                    let ev = panel.take();
                    if !ev.is_empty() {
                        inbox.lock().unwrap_or_else(|e| e.into_inner()).extend(ev);
                    }
                }
                Ok(tungstenite::Message::Binary(_)) => {
                    client.active = Instant::now();
                }
                // A live-but-idle client answers pings with pongs: either proves it is
                // still there, so neither restarts the idle clock.
                Ok(tungstenite::Message::Pong(_)) | Ok(tungstenite::Message::Ping(_)) => {
                    client.active = Instant::now();
                }
                Ok(tungstenite::Message::Close(_)) => {
                    client.ws.close(None).ok();
                    gone = true;
                    break;
                }
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(tungstenite::Error::ConnectionClosed) | Err(tungstenite::Error::AlreadyClosed) => {
                    gone = true;
                    break;
                }
                Err(_) => {
                    gone = true;
                    break;
                }
            }
        }
        if !gone && client.active.elapsed() > PING_IDLE {
            // A vanished client is noticed on the next poll; a full socket
            // buffer is a dropped ping, never a stall.
            match client.ws.send(tungstenite::Message::Ping(vec![].into())) {
                Ok(()) => client.active = Instant::now(),
                Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(_) => gone = true,
            }
        }
        if gone {
            dead.push(i);
        }
    }
    for i in dead.into_iter().rev() {
        remove_client(clients, panels, inbox, i);
    }
}

/// Drop a dead client: release everything it still held into the server's
/// queue — a disconnect must never leave a note or a light stuck — then forget
/// the socket and its panel. The queue is the server's, so the releases survive
/// the client's own removal, ordered after that client's earlier input (which
/// was already queued): arrivals stay in arrival order.
fn remove_client(clients: &mut Vec<Client>, panels: &mut HashMap<usize, Panel>, inbox: &Arc<Mutex<Vec<Event>>>, index: usize) {
    let client = clients.swap_remove(index);
    if let Some(mut panel) = panels.remove(&client.id) {
        panel.release_all();
        let ev = panel.take();
        if !ev.is_empty() {
            inbox.lock().unwrap_or_else(|e| e.into_inner()).extend(ev);
        }
    }
}

/// One client event: `down`/`up`/`move` at table coordinates with optional
/// pressure, or a wheel tick. Anything else is ignored.
fn decode_input(text: &str, panel: &mut Panel) {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else { return };
    let kind = v.get("type").and_then(|t| t.as_str()).unwrap_or("");
    match kind {
        "down" | "move" => {
            let (Some(finger), Some(x), Some(y)) =
                (v.get("finger").and_then(|n| n.as_u64()), v.get("x").and_then(|n| n.as_f64()), v.get("y").and_then(|n| n.as_f64()))
            else {
                return;
            };
            let p = v.get("p").and_then(|n| n.as_f64()).map(|f| f as f32);
            let at = eframe::egui::pos2(x as f32, y as f32);
            if kind == "down" {
                panel.pointer_down(finger as usize, at, p);
            } else {
                panel.pointer_move(finger as usize, at);
            }
        }
        "up" => {
            if let Some(finger) = v.get("finger").and_then(|n| n.as_u64()) {
                panel.pointer_up(finger as usize);
            }
        }
        "turn" => {
            if let (Some(id), Some(steps)) = (v.get("id").and_then(|n| n.as_str()), v.get("steps").and_then(|n| n.as_i64())) {
                panel.turn_browser_encoder(id, steps.clamp(-32, 32) as i32);
            }
        }
        "wheel" => {
            if let Some(steps) = v.get("steps").and_then(|n| n.as_i64()) {
                // A hostile `steps` (2**40 from the network) would wrap the cast into
                // a spurious turn: clamp to a sane range first.
                panel.wheel(steps.clamp(-32, 32) as i32);
            }
        }
        _ => {}
    }
}

/// The lights the page paints, from [`crate::mk3_lights::color`] — never the
/// raw bytes, so the page agrees with every other painter: one object mapping
/// each lit control's id to its `[r, g, b]`, off controls absent; plus `"turns"`,
/// the turns still showing (id to `{dir, phase, speed, age_ms}`), so the page
/// paints the rims from the same gesture. Either half may travel alone.
fn lights_json(leds: Option<&Leds>, turns: &[crate::TurnWire], now: Instant) -> Vec<u8> {
    let mut map = serde_json::Map::new();
    if let Some(leds) = leds {
        for c in crate::mk3_layout::controls() {
            if let Some([r, g, b]) = crate::mk3_lights::color(leds, c.id, now) {
                map.insert(c.id.to_string(), serde_json::json!([r, g, b]));
            }
        }
    }
    // The touch strip is 25 LEDs of its own rather than one control, so the page gets
    // them under `strip:01`..`strip:25`: same function, same colours as the panel.
    if let Some(leds) = leds {
        for i in 0..crate::mk3_lights::STRIP_SEGMENTS {
            if let Some([r, g, b]) = crate::mk3_lights::strip_segment(leds, i, now) {
                map.insert(format!("strip:{:02}", i + 1), serde_json::json!([r, g, b]));
            }
        }
    }
    // A turn-only update has a turns field even when the last trail expires.
    if leds.is_none() || !turns.is_empty() {
        let mut wire = serde_json::Map::new();
        for t in turns {
            wire.insert(
                t.id.to_string(),
                serde_json::json!({
                    "dir": t.dir, "phase": t.phase, "speed": t.speed, "age_ms": t.age_ms,
                }),
            );
        }
        map.insert("turns".to_string(), serde_json::Value::Object(wire));
    }
    serde_json::Value::Object(map).to_string().into_bytes()
}

/// The screens as PNG bytes: the 960 × 272 RGBA image [`Mk3Out`] carries.
/// `None` when the pixels are not what they claim to be — a corrupt frame
/// never reaches the wire.
fn encode_png(px: &[[u8; 4]]) -> Option<Vec<u8>> {
    if px.len() != SCREEN_W as usize * SCREEN_H as usize {
        return None;
    }
    let mut buf = Vec::new();
    let mut enc = png::Encoder::new(&mut buf, SCREEN_W, SCREEN_H);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let mut w = enc.write_header().ok()?;
    let flat: Vec<u8> = px.iter().flatten().copied().collect();
    w.write_image_data(&flat).ok()?;
    drop(w);
    Some(buf)
}

/// One wire message: the screen counter (a repeated frame reads the same),
/// the kind, then the payload.
fn frame(count: u64, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut framed = Vec::with_capacity(5 + payload.len());
    framed.extend_from_slice(&(count as u32).to_le_bytes());
    framed.push(kind);
    framed.extend_from_slice(payload);
    framed
}

/// Send one message to every client; a closed or errored socket is removed,
/// never treated as an app error.
fn broadcast(clients: &mut Vec<Client>, panels: &mut HashMap<usize, Panel>, inbox: &Arc<Mutex<Vec<Event>>>, bytes: &[u8]) {
    let mut dead = Vec::new();
    for (i, client) in clients.iter_mut().enumerate() {
        if !push(&mut client.ws, bytes) {
            dead.push(i);
        }
    }
    for i in dead.into_iter().rev() {
        remove_client(clients, panels, inbox, i);
    }
}

/// Send one message, flushing at once. A slow client is a dropped frame
/// (`false` only when the socket itself is gone): the thread never blocks on
/// a client that stopped reading.
fn push(ws: &mut tungstenite::WebSocket<TcpStream>, bytes: &[u8]) -> bool {
    match ws.send(tungstenite::Message::Binary(bytes.to_vec().into())) {
        Ok(()) => true,
        Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => true,
        Err(_) => false,
    }
}
