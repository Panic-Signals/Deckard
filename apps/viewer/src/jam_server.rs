//! The Jam's browser client: a WebSocket server that serves the page, the geometry table and the
//! light frames, and turns the page's pointer contact into the same [`deckard_jam::Event`]s the
//! hardware decoder emits — through the panel below, so the wire's vocabulary is the device's.
//!
//! Wire output (app → page), binary: `[u32 LE seq][u8 kind=2][JSON lights]`. The Jam draws no
//! screens, so there is no screen kind here: the `seq` only tells a repeated frame from a new one.
//! Wire input (page → app), JSON, the same messages the MK3 page sends: one per client event —
//! `{"type":"down"|"up"|"move","finger":N,"x":F,"y":F}` and `{"type":"wheel","steps":N}`, in table
//! coordinates, plus an optional `"p"` the Jam ignores (the panel has no velocity pads). Unknown
//! types are ignored, never a disconnect.
//!
//! Lights are resolved by [`crate::jam_lights`] *before* they reach the wire, so the page paints a
//! colour and a drive and never re-decodes a byte: one object mapping each control's id to its
//! light, `[r, g, b, drive]` for a cap and eleven such entries (or `null`) for a strip. A cap that
//! is dark is absent, so the page's `.lit` class means what it says.
//!
//! One [`Panel`] per client: two clients never share gesture state, and a closed socket releases
//! what it held into the server's event queue, so a disconnect never leaves a button pressed.
//! `show` runs on the frame thread and never blocks: the outbox is bounded, and a full outbox is a
//! dropped frame, never a stalled app.
//!
//! The same listener serves the page over plain HTTP, told apart from a client by peeking for the
//! upgrade headers (the peek consumes nothing, so the handshake replays nothing): `GET /` the page,
//! `GET /jam.css` and `GET /jam.js` its assets (embedded with `include_str!`, so the binary serves
//! the whole client), `GET /layout.json` the geometry table, `GET /ws` the upgrade. Anything else
//! is 404. With pairing on, the upgrade carries `?t=<token>` and anything without it gets a 403 and
//! a closed connection, never a hanging one.

use crate::jam_layout::Kind;
use crate::jam_lights::Light;
use crate::onscreen_jam::Panel;
use crate::serve_pairing::Session;
use deckard_jam::Event;
use deckard_jam::deckard::leds::Leds;
use std::collections::HashMap;
use std::io;
use std::io::{Read as _, Write as _};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::time::{Duration, Instant};

/// A light frame's kind byte on the wire: the Jam's only frame kind.
const KIND_LIGHTS: u8 = 2;
/// Frames the server thread may lag behind by before `show` drops instead of waiting: a slow
/// client is a dropped frame, not a stalled app.
const OUTBOX_CAP: usize = 4;
/// How long a connect may take to finish its handshake before it is dropped.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a peer that guessed wrong three times waits before its next try is checked:
/// the slow is a delay, never a lock — the right code still verifies afterwards.
const SLOW_RETRY: Duration = Duration::from_secs(1);
/// Handshakes in flight past which a new connect is dropped instead of spawning: each holds a
/// short-lived thread, so a scan of the LAN port must not grow them without bound.
const MAX_PENDING_HANDSHAKES: usize = 32;
/// How long a socket may sit idle before the thread pings it, so a vanished client is noticed
/// instead of held onto.
const PING_IDLE: Duration = Duration::from_secs(20);
/// The poll cadence: accepts, the outbox and every socket, then a breath so the thread never
/// spins hot. Input latency stays under one frame either way.
const POLL_PAUSE: Duration = Duration::from_millis(5);

/// The page a phone or tablet touches, embedded the way the surface ships its Lua: no filesystem
/// reads at runtime, so the binary serves the whole client.
const INDEX_HTML: &str = include_str!("../assets/jam/index.html");
/// The page's stylesheet: the panel's material only, no rectangles (see `jam.css`).
const JAM_CSS: &str = include_str!("../assets/jam/jam.css");
/// The page's script: every control comes from `/layout.json` (see `jam.js`).
const JAM_JS: &str = include_str!("../assets/jam/jam.js");
/// The combined page and its script and sheet: both panels in two frames.
const BOTH_HTML: &str = include_str!("../assets/both/both.html");
const BOTH_CSS: &str = include_str!("../assets/both/both.css");
const BOTH_JS: &str = include_str!("../assets/both/both.js");
/// The page's touch policy — the double tap refused, the first touch asking for the screen — and
/// the manifest that makes an installed launch chrome-free: one gesture is the most a browser
/// allows, and the manifest is what a home-screen shortcut reads (see `touch.js`).
const TOUCH_JS: &str = include_str!("../assets/touch.js");
const MANIFEST: &str = include_str!("../assets/manifest.webmanifest");

/// One frame's worth of work for the server thread: the lights and the encoder's turn to send,
/// and the sequence number the frame carries so a repeated frame reads the same.
struct ToServer {
    leds: Leds,
    /// The encoder's turn while it is showing: the page paints the rim from the same gesture,
    /// and a turn-only frame never touches the caps.
    turns: Vec<crate::TurnWire>,
    seq: u32,
}

/// The browser client's server. `show` never blocks; the thread broadcasts. Pairing rides on the
/// upgrade's `?t=` query (see [`Server::start_paired`]); the bind rule is structural — a
/// non-loopback listen needs the token, so switching the token off forces loopback.
pub struct Server {
    tx: SyncSender<ToServer>,
    inbox: Arc<Mutex<Vec<Event>>>,
    last_leds: Option<Leds>,
    /// The frame sequence: one per frame that goes on the wire.
    seq: u32,
    /// The view's secrets: the token and code upgrades check, burned on stop. Shared with
    /// the handshake threads, so a burn lands on every live socket.
    session: Arc<Mutex<Session>>,
    /// What the listener bound: loopback without a token, all interfaces with one. The app knows
    /// its port from `start`, so the address itself is read by [`Server::local_addr`]'s tests,
    /// which pin the bind rule (pairing off forces loopback).
    #[cfg_attr(not(test), allow(dead_code))]
    addr: SocketAddr,
    /// How many browsers are on it right now: the page is a client while one is, and the app's
    /// surface times its scripts' lifetime by that (see `App::jam_surface_live`).
    clients: Arc<AtomicUsize>,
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
    /// Bind loopback, no pairing token: the offline and test path. Upgrades need no `?t=`, and the
    /// server never listens beyond this machine.
    pub fn start(port: Option<u16>) -> io::Result<(Server, u16)> {
        Self::start_on("127.0.0.1", port, None)
    }

    /// Bind all interfaces with a fresh pairing token: the tablet-on-the-LAN path. Upgrades carry
    /// `?t=<token>`; anything else gets a 403 and a close.
    pub fn start_paired(port: Option<u16>) -> io::Result<(Server, u16)> {
        Self::start_session("0.0.0.0", port, Session::start())
    }

    /// Bind `addr`, requiring `token` for every non-loopback listen: a tokenless LAN bind is an
    /// error, never "LAN and open". There is no other shape to ask for, so switching the token off
    /// forces loopback structurally.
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
        std::thread::Builder::new().name("jam-server".into()).spawn(move || run(listener, rx, serving, thread_session, watching))?;
        Ok((Server { tx, inbox, last_leds: None, seq: 0, session, addr: local, clients }, bound))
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

    /// Whether any browser is on the page right now. The page is a client of the Jam surface
    /// while one is — the panel's own rule (a panel that is open, not one that exists) — so a
    /// listener nobody has joined opens no scripts and ticks no frame.
    pub fn connected(&self) -> bool {
        self.clients.load(Ordering::Relaxed) > 0
    }
    /// How many browsers are on the page right now: what the tablet view's live count reads.
    /// The server thread stores it every poll; the app only reads.
    pub fn connected_count(&self) -> usize {
        self.clients.load(Ordering::Relaxed)
    }

    /// What the listener bound: the tests read it to pin the bind rule, the same way the MK3's
    /// server is pinned (`switching the token off forces loopback`).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Queue this frame's lights for the server thread, and return at once in every case,
    /// including a full channel. A frame that changes nothing sends nothing: the page is already
    /// showing it — but a turn still showing always goes out, so the rim follows the hand.
    pub fn show(&mut self, leds: &Leds, turns: Vec<crate::TurnWire>) {
        let leds_moved = self.last_leds.as_ref() != Some(leds);
        if !leds_moved && turns.is_empty() {
            return;
        }
        if leds_moved {
            self.last_leds = Some(leds.clone());
        }
        self.seq = self.seq.wrapping_add(1);
        let _ = self.tx.try_send(ToServer { leds: leds.clone(), turns, seq: self.seq });
    }

    /// The page's input since the last call: the same events the hardware decoder emits, so they
    /// reach the app through the same dispatch a device's do (the panel below is the decoder).
    pub fn events(&mut self) -> Vec<Event> {
        std::mem::take(&mut *self.inbox.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// One browser client: its stable id (the key to its panel), the socket, when it last spoke
/// so idle ones get a ping, and the turns already on its rim — a frame goes out only when the
/// showing set changes, so a held turn neither spams the socket nor freezes mid-gesture.
struct Client {
    id: usize,
    ws: tungstenite::WebSocket<TcpStream>,
    active: Instant,
    turns: Vec<(&'static str, i8, u32, u32)>,
}
/// The server thread: accept, upgrade, register the retained frame, then loop over accepts, the
/// outbox and every socket. Nothing here touches the app state: frames arrive through `rx`, input
/// leaves through `inbox`, and `watching` is the one thing the app reads back — whether any browser
/// is on the page (see [`Server::connected`]).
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
    // The latest lights, framed and ready: a client joining between frames paints at once, never a
    // blank panel.
    let mut lights: Option<(u32, Vec<u8>)> = None;
    // Handshakes in flight: each new connect is classified on its own thread, so a silent socket
    // never holds the loop; an established socket comes back over `ready`.
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Option<tungstenite::WebSocket<TcpStream>>>();
    let mut pending: usize = 0;
    loop {
        accept_all(&listener, &ready_tx, &mut pending, &session);
        while let Ok(done) = ready_rx.try_recv() {
            pending = pending.saturating_sub(1);
            if let Some(ws) = done {
                admit(ws, &mut clients, &mut panels, &mut next_id, &lights);
            }
        }
        // Drain the outbox: resolve and frame off the frame thread, retain, broadcast.
        let mut dropped = false;
        loop {
            match rx.try_recv() {
                Ok(msg) => {
                    let json = lights_json(Some(&msg.leds), &msg.turns);
                    let framed = frame(msg.seq, KIND_LIGHTS, &json);
                    broadcast(&mut clients, &mut panels, &inbox, &framed);
                    lights = Some((msg.seq, framed));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    dropped = true;
                    break;
                }
            }
        }
        poll_clients(&mut clients, &mut panels, &inbox);
        // Each tablet's own drags light its own encoder rim: a frame goes out only when
        // the showing set changes, so a held turn neither spams the socket nor freezes
        // mid-gesture. Joins see the shared trail through the retained frame.
        {
            let now = Instant::now();
            let seq = lights.as_ref().map(|(n, _)| *n).unwrap_or(0);
            let mut dead = Vec::new();
            for (i, client) in clients.iter_mut().enumerate() {
                let showing: Vec<crate::TurnWire> = panels.get(&client.id).map(|panel| panel.fresh_turns(now)).unwrap_or_default();
                let key: Vec<(&'static str, i8, u32, u32)> =
                    showing.iter().map(|t| (t.id, t.dir, t.phase.to_bits(), t.speed.to_bits())).collect();
                if key != client.turns {
                    let json = lights_json(None, &showing);
                    if push(&mut client.ws, &frame(seq, KIND_LIGHTS, &json)) {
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
        // What the app's surface times the scripts' lifetime by: a browser on the page is a
        // client, a listener nobody joined is not.
        watching.store(clients.len(), Ordering::Relaxed);
        std::thread::sleep(POLL_PAUSE);
    }
}

/// Take every pending connect without blocking the loop: each new socket is classified and
/// handshook on its own short-lived thread (a silent connect or a trickling head holds only its
/// thread, up to [`HANDSHAKE_TIMEOUT`]), and an established socket comes back over `ready` for the
/// loop to admit. Past [`MAX_PENDING_HANDSHAKES`] in flight, a new connect is dropped instead of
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
            .name("jam-handshake".into())
            .spawn(move || {
                let _ = tx.send(handshake(stream, &ses));
            })
            .is_err()
        {
            *pending = pending.saturating_sub(1);
        }
    }
}

/// One connect's handshake, on its own thread: peek, classify (a page fetch vs. an upgrade), serve
/// or refuse HTTP directly, or complete the WebSocket upgrade. `None` is a served page, a refused
/// token, a timeout or a failed upgrade — in every case the loop never waited for it.
fn handshake(stream: TcpStream, session: &Arc<Mutex<Session>>) -> Option<tungstenite::WebSocket<TcpStream>> {
    // Peek before touching: a page fetch is plain HTTP, a client is an upgrade, and the peek
    // consumes nothing, so the upgrade path hands the stream to tungstenite exactly as it arrived.
    let head = peek_request(&stream)?;
    let wants_ws = is_upgrade(&head) && matches!(request_path(&head), Some("/") | Some("/ws"));
    if !wants_ws {
        serve_http(stream);
        return None;
    }
    // Pairing: the token rides the upgrade's `?t=` query. A refused client gets a closed
    // connection, not a hanging one.
    // Pairing: the token or the session code rides the upgrade's `?t=` query. A refused
    // client gets a closed connection, never a hanging one; a wrong guess slows its peer,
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

/// Admit an established socket, non-blockingly, with the retained lights first so a client joining
/// between frames paints at once. A slow join is a dropped retained frame, never a stall.
fn admit(
    ws: tungstenite::WebSocket<TcpStream>,
    clients: &mut Vec<Client>,
    panels: &mut HashMap<usize, Panel>,
    next_id: &mut usize,
    lights: &Option<(u32, Vec<u8>)>,
) {
    let mut client = Client { id: *next_id, ws, active: Instant::now(), turns: Vec::new() };
    client.ws.get_mut().set_read_timeout(None).ok();
    if client.ws.get_mut().set_nonblocking(true).is_err() {
        return;
    }
    let mut alive = true;
    if let Some((_, framed)) = lights {
        alive &= push(&mut client.ws, framed);
    }
    if alive {
        let id = client.id;
        clients.push(client);
        panels.insert(id, Panel::default());
        *next_id += 1;
    }
}

/// Peek at a fresh connect without consuming a byte: `Some` carries the HTTP head the client
/// already sent, `None` when nothing arrived before the handshake timeout or the socket is already
/// gone. The stream stays untouched, so the upgrade path replays nothing.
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

/// Whether the peeked head carries a WebSocket upgrade: the page's plain fetches never do, so this
/// tells `GET /` the page apart from `GET /` the socket. Case-insensitive; tungstenite validates
/// for real on the upgrade path.
fn is_upgrade(head: &[u8]) -> bool {
    let lower = head.to_ascii_lowercase();
    lower.windows(7).any(|w| w == b"upgrade") && lower.windows(9).any(|w| w == b"websocket")
}

/// The request target of the peeked head's request line (`/jam.js?x=1` reads `/jam.js`): `None`
/// when the head is not a `GET` request line at all, which answers the same as an unknown path.
fn request_path(head: &[u8]) -> Option<&str> {
    let target = request_target(head)?;
    Some(target.split('?').next().unwrap_or(target))
}

/// The request target with its query kept (`/ws?t=abc` whole): the upgrade's pairing token rides
/// there. `None` when the head is not a `GET` line at all.
fn request_target(head: &[u8]) -> Option<&str> {
    let line = head.split(|b| *b == b'\n').next()?;
    let line = std::str::from_utf8(line).ok()?;
    let mut parts = line.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    parts.next()
}

/// The `t` query of a request target (`/ws?t=abc` reads `abc`): `None` when absent or empty.
fn query_token(target: &str) -> Option<&str> {
    target.split_once('?')?.1.split('&').find_map(|p| p.strip_prefix("t=").filter(|v| !v.is_empty()))
}

/// Refuse an upgrade without the pairing token: 403, then close. Never a hang, and the token never
/// appears in the answer.
fn refuse_http(stream: TcpStream) {
    let mut stream = stream;
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok();
    // The peek consumed nothing, so drain the head before answering: unread bytes on a closing
    // socket risk a RST.
    drain_head(&mut stream);
    let body = b"pairing token required";
    let head = format!(
        "HTTP/1.1 403 Forbidden\r\ncontent-type: text/plain; charset=utf-8\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

/// Read and discard a request's head, up to its blank line.
fn drain_head(stream: &mut TcpStream) {
    let mut seen = Vec::new();
    let mut chunk = [0u8; 1024];
    while !seen.windows(4).any(|w| w == b"\r\n\r\n") && seen.len() <= 16384 {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => seen.extend_from_slice(&chunk[..n]),
            Err(_) => return,
        }
    }
}

/// Answer one plain-HTTP fetch and close: the page, its two assets, the geometry table, and 404 for
/// everything else — including `GET /ws` without upgrade headers, which is a fetch, not a socket.
fn serve_http(stream: TcpStream) {
    let mut stream = stream;
    stream.set_nonblocking(false).ok();
    stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT)).ok();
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
        Some("/jam.css") => ("200 OK", "text/css; charset=utf-8", JAM_CSS.as_bytes().to_vec()),
        Some("/jam.js") => ("200 OK", "application/javascript; charset=utf-8", JAM_JS.as_bytes().to_vec()),
        Some("/layout.json") => ("200 OK", "application/json; charset=utf-8", crate::jam_layout::as_json().to_string().into_bytes()),
        Some("/both") => ("200 OK", "text/html; charset=utf-8", BOTH_HTML.replace("{{OWN}}", "jam").into_bytes()),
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

/// Read every socket dry: JSON input decodes through that client's own panel into the inbox, a
/// closed or errored socket releases what it held and is removed. Unknown or malformed input is
/// ignored, never a disconnect.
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
                // A live-but-idle client answers pings with pongs: either proves it is still
                // there, so neither restarts the idle clock.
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
            // A vanished client is noticed on the next poll; a full socket buffer is a dropped
            // ping, never a stall.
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

/// Drop a dead client: release everything it still held into the server's queue — a disconnect must
/// never leave a button held or a strip mid-touch — then forget the socket and its panel. The queue
/// is the server's, so the releases survive the client's own removal, ordered after that client's
/// earlier input, which was already queued: arrivals stay in arrival order.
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

/// One client event: `down`/`move` at table coordinates, `up`, or a wheel tick. The optional `p`
/// the MK3 page sends is accepted and ignored — the Jam's panel reads no pressure. Anything else is
/// ignored.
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
            let at = eframe::egui::pos2(x as f32, y as f32);
            if kind == "down" {
                panel.pointer_down(finger as usize, at);
            } else {
                panel.pointer_move(finger as usize, at);
            }
        }
        "up" => {
            if let Some(finger) = v.get("finger").and_then(|n| n.as_u64()) {
                panel.pointer_up(finger as usize);
            }
        }
        "wheel" => {
            if let Some(steps) = v.get("steps").and_then(|n| n.as_i64()) {
                // A hostile `steps` (2**40 from the network) would wrap the cast into a spurious
                // turn: clamp to a sane range first.
                panel.wheel(steps.clamp(-32, 32) as i32);
            }
        }
        _ => {}
    }
}

/// One control's light on the wire: `[r, g, b, drive]`.
fn light_json(light: Light) -> serde_json::Value {
    serde_json::json!([light.rgb[0], light.rgb[1], light.rgb[2], light.drive])
}

/// The lights the page paints, from [`crate::jam_lights`] — never a raw byte, so the page agrees
/// with the on-screen panel: one object mapping each control's id to its light, `[r, g, b, drive]`
/// for a cap (absent when dark) and eleven entries, `null` where a segment is dark, for a strip —
/// plus `"turns"`, the encoder's turn while it is showing (id to `{dir, phase, speed, age_ms}`),
/// so the page paints the rim from the same gesture. Either half may travel alone.
fn lights_json(leds: Option<&Leds>, turns: &[crate::TurnWire]) -> Vec<u8> {
    let mut map = serde_json::Map::new();
    if let Some(leds) = leds {
        for control in crate::jam_layout::controls() {
            if control.kind == Kind::Strip {
                let row = crate::jam_lights::strip(leds, control.id).unwrap_or([None; deckard_jam::deckard::leds::SEGMENTS]);
                let row: Vec<serde_json::Value> = row.iter().map(|seg| seg.map_or(serde_json::Value::Null, light_json)).collect();
                map.insert(control.id.to_string(), serde_json::Value::Array(row));
            } else if let Some(light) = crate::jam_lights::control(leds, control.id) {
                map.insert(control.id.to_string(), light_json(light));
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

/// One wire message: the frame's sequence number, the kind, then the payload.
fn frame(seq: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut framed = Vec::with_capacity(5 + payload.len());
    framed.extend_from_slice(&seq.to_le_bytes());
    framed.push(kind);
    framed.extend_from_slice(payload);
    framed
}

/// Send one message to every client; a closed or errored socket is removed, never treated as an app
/// error.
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

/// Send one message, flushing at once. A slow client is a dropped frame (`true` for a full socket
/// buffer, `false` only when the socket itself is gone): the thread never blocks on a client that
/// stopped reading.
fn push(ws: &mut tungstenite::WebSocket<TcpStream>, bytes: &[u8]) -> bool {
    match ws.send(tungstenite::Message::Binary(bytes.to_vec().into())) {
        Ok(()) => true,
        Err(tungstenite::Error::Io(e)) if e.kind() == io::ErrorKind::WouldBlock => true,
        Err(_) => false,
    }
}
