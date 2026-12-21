//! The Maschine JAM over USB (`deckard-jam`): a thread reads the controller. Pads play straight
//! from that thread, as the MK3's do, so a note never waits for a frame; every event also goes
//! to the app, which hands it to the script (`crates/surface/lua/devices/maschine_jam`).
//!
//! Deckard opens the JAM whether or not Maschine is running (docs/superpowers/specs/
//! 2026-11-05-maschine-jam-design.md, "Sharing the JAM"): the HID interface opens shared, so
//! with both running each acts on every press and they overwrite each other's lights.
//! Preferences ▸ MIDI switches it off.

use crate::App;
use deckard_engine::Live;
use deckard_engine::output::Sender;
use deckard_jam::{Event, Jam, Leds, Touch};
use deckard_surface::device::{Device, Out, PadMap, PadNotes};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The script's id: `devices/<id>/`.
pub const DEVICE: &str = "maschine_jam";

/// Full-scale range of a Sampler's normalized `"tune"` parameter (`-1.0..=1.0`), in semitones.
pub(crate) const SAMPLER_TUNE_SEMITONES: f64 = 36.0;

/// How often the lights want redrawing, for what pulses and chases, when nothing else asks.
const FRAME: Duration = Duration::from_millis(16);

#[derive(Default)]
struct Shared {
    /// Preferences' switch (until told, off: the app sets it as it starts).
    enabled: bool,
    connected: bool,
    status: String,
    events: Vec<Event>,
    /// Pad hits that came while no engine played: (group, sound, pitch, velocity).
    pending: Vec<(usize, usize, i64, i64)>,
    output: Option<Sender>,
    route: Option<PadMap>,
    leds: Option<Leds>,
    leds_seq: u64,
    #[cfg(test)]
    leds_applied: Option<(Leds, Instant)>,
    repaint: Option<eframe::egui::Context>,
    /// DECKARD is closing: lights off, then stop.
    closing: bool,
    closed: bool,
}

pub struct JamIo {
    shared: Arc<Mutex<Shared>>,
}

impl JamIo {
    /// Start looking for a JAM (and keep looking: it may be plugged in later).
    pub fn start() -> JamIo {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let s = shared.clone();
        std::thread::Builder::new().name("DECKARD JAM".into()).spawn(move || run(&s)).ok();
        JamIo { shared }
    }

    /// A reader with no thread behind it: the app's "present, nothing on the wire" state. A test
    /// needs that state deterministically — a started reader connects on its own schedule and
    /// touches the hardware, which is a live device in a unit test and a crash when it goes away.
    #[cfg(test)]
    pub(crate) fn test_reader() -> JamIo {
        JamIo { shared: Arc::default() }
    }

    pub fn set_enabled(&self, on: bool) {
        self.shared.lock().unwrap().enabled = on;
    }

    pub fn set_context(&self, ctx: &eframe::egui::Context) {
        let mut s = self.shared.lock().unwrap();
        if s.repaint.is_none() {
            s.repaint = Some(ctx.clone());
        }
    }

    /// The output pads play into.
    pub fn set_output(&self, output: Sender) {
        self.shared.lock().unwrap().output = Some(output);
    }

    pub fn connected(&self) -> bool {
        self.shared.lock().unwrap().connected
    }

    /// What the JAM's thread last said: connected, disconnected, or its script's error.
    pub fn status(&self) -> String {
        self.shared.lock().unwrap().status.clone()
    }

    /// What the controller did since the last call.
    pub fn take_events(&self) -> Vec<Event> {
        std::mem::take(&mut self.shared.lock().unwrap().events)
    }

    /// Pad hits for the app to play itself (no engine was running).
    pub fn take_pending(&self) -> Vec<(usize, usize, i64, i64)> {
        std::mem::take(&mut self.shared.lock().unwrap().pending)
    }

    pub fn set_route(&self, route: PadMap) {
        self.shared.lock().unwrap().route = Some(route);
    }

    /// Light the LEDs so (only what changed is sent).
    pub fn set_leds(&self, leds: Leds) {
        let mut s = self.shared.lock().unwrap();
        s.leds = Some(leds);
        s.leds_seq = s.leds_seq.wrapping_add(1);
    }

    #[cfg(test)]
    pub(crate) fn leds_applied_at(&self, leds: &Leds) -> Option<Instant> {
        self.shared.lock().unwrap().leds_applied.as_ref().filter(|(l, _)| l == leds).map(|(_, t)| *t)
    }

    /// Leave the lights off. Waits (up to a second) for the thread to do it.
    pub fn shut_down(&self) {
        self.shared.lock().unwrap().closing = true;
        let until = Instant::now() + Duration::from_secs(1);
        while Instant::now() < until {
            {
                let s = self.shared.lock().unwrap();
                if s.closed || !s.connected {
                    return;
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// What a pad's hit does: the notes it started, or for no engine, the notes to play later.
fn hit(route: Option<&PadMap>, pad: usize) -> (PadNotes, i64) {
    match route {
        Some(r) => (r.pads.get(pad).cloned().unwrap_or_default(), r.velocity),
        None => (Vec::new(), 100),
    }
}

fn run(shared: &Mutex<Shared>) {
    loop {
        {
            let s = shared.lock().unwrap();
            if s.closing {
                return;
            }
            if !s.enabled {
                drop(s);
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        }
        let mut jam = match Jam::open() {
            Ok(j) => j,
            Err(e) => {
                shared.lock().unwrap().status = e;
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        let _polling = crate::controller_timing::Polling::start();
        {
            let mut s = shared.lock().unwrap();
            s.connected = true;
            s.status = "Maschine JAM connected".into();
        }
        let mut events = Vec::new();
        // What each pad started, so it stops the same notes however the route changed.
        let mut sounding: Vec<PadNotes> = vec![Vec::new(); 64];
        let mut applied_leds_seq = 0u64;
        let dispatch = |shared: &Mutex<Shared>, events: &mut Vec<Event>, sounding: &mut [PadNotes]| {
            if events.is_empty() {
                return;
            }
            let mut s = shared.lock().unwrap();
            let out = s.output.clone().filter(Sender::has_engine);
            let route = s.route.clone();
            for e in events.iter() {
                let Event::Pad { column, row, down } = *e else { continue };
                let pad = usize::from(column) + usize::from(row) * 8;
                if down {
                    let (notes, velocity) = hit(route.as_ref(), pad);
                    match &out {
                        Some(o) => {
                            for &(group, sound, pitch) in &notes {
                                // Held until the pad is let go (Note Repeat and the Arp take held notes).
                                o.live(Live::NoteOn { group, sound, pitch, velocity, length: i64::MAX });
                            }
                            sounding[pad] = notes;
                        }
                        None => s.pending.extend(notes.iter().map(|&(g, n, p)| (g, n, p, velocity))),
                    }
                } else if let Some(o) = &out {
                    for (group, sound, pitch) in std::mem::take(&mut sounding[pad]) {
                        o.live(Live::NoteRelease { group, sound, pitch });
                    }
                }
            }
            s.events.append(events);
            if let Some(ctx) = &s.repaint {
                ctx.request_repaint();
            }
        };
        loop {
            let (closing, enabled) = {
                let s = shared.lock().unwrap();
                (s.closing, s.enabled)
            };
            if closing || !enabled {
                let _ = jam.dark();
                let mut s = shared.lock().unwrap();
                s.closed = closing;
                s.connected = false;
                release(&s, &mut sounding);
                if closing {
                    return;
                }
                break;
            }
            // Poll inputs first (1 ms) and dispatch immediately before any LED writes.
            if let Err(e) = jam.poll(1, &mut events) {
                let mut s = shared.lock().unwrap();
                s.status = format!("Maschine JAM: {e}");
                s.connected = false;
                release(&s, &mut sounding);
                break;
            }
            dispatch(shared, &mut events, &mut sounding);
            let leds = {
                let s = shared.lock().unwrap();
                (s.leds_seq != applied_leds_seq).then(|| (s.leds_seq, s.leds.clone())).and_then(|(seq, l)| l.map(|l| (seq, l)))
            };
            if let Some((seq, l)) = leds {
                if let Err(e) = jam.show_polling(&l, &mut events) {
                    let mut s = shared.lock().unwrap();
                    s.status = format!("Maschine JAM: {e}");
                    s.connected = false;
                    release(&s, &mut sounding);
                    break;
                }
                applied_leds_seq = seq;
                #[cfg(test)]
                {
                    shared.lock().unwrap().leds_applied = Some((l, Instant::now()));
                }
                dispatch(shared, &mut events, &mut sounding);
            }
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// A frame's events with only the last of a finger's run of moves: scripts work from one view
/// a frame, so a strip turning a knob by the difference from its value would count each move
/// from the same place and overshoot.
pub(crate) fn coalesced(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::with_capacity(events.len());
    for e in events {
        if let Event::Strip { strip, finger, kind: Touch::Move, .. } = e
            && let Some(last) =
                out.iter_mut().rev().find(|x| matches!(x, Event::Strip { strip: s, finger: f, .. } if *s == strip && *f == finger))
            && matches!(last, Event::Strip { kind: Touch::Move, .. })
        {
            *last = e;
            continue;
        }
        out.push(e);
    }
    out
}

/// Whatever pads were holding ends: the JAM went, or was switched off.
fn release(s: &Shared, sounding: &mut [PadNotes]) {
    let Some(o) = s.output.as_ref().filter(|o| o.has_engine()) else { return };
    for notes in sounding {
        for (group, sound, pitch) in std::mem::take(notes) {
            o.live(Live::NoteRelease { group, sound, pitch });
        }
    }
}

/// Where a Jam event came from: the hardware's own reader thread, or a virtual surface (the docked
/// panel, its own window, the served page).
///
/// It decides one thing, and only inside the dispatch: who played a pad's sound. The reader thread
/// plays the hardware's as it reads them, so a note never waits a frame; a virtual pad's hit plays
/// on the app thread, from the route the last frame retained.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Origin {
    /// The reader thread read it, and played its pad's sound there already.
    Device,
    /// A virtual surface queued it: its pad's sound plays here, on the app thread.
    Virtual,
}

/// The virtual pads' own bookkeeping, beside the dispatch: what each pad started, so a release
/// stops the notes the press started however the route moved on (the reader thread keeps the same
/// record for the hardware's, in `run`).
#[derive(Default)]
pub(crate) struct VirtualPads {
    /// The route the last frame made: what a virtual pad plays from, one frame stale, as the
    /// hardware thread's is.
    route: Option<PadMap>,
    sounding: Vec<PadNotes>,
    /// Hits that came while no engine ran: replayed once one starts, or a
    /// tablet-only session stays silent until the reader plays first.
    pending: Vec<(usize, usize, i64, i64)>,
}

impl VirtualPads {
    /// Hits that waited for an engine: drained by the sync's replay, oldest first.
    fn take_pending(&mut self) -> Vec<(usize, usize, i64, i64)> {
        std::mem::take(&mut self.pending)
    }

    /// Keep the route a frame just made.
    pub(crate) fn retain(&mut self, route: PadMap) {
        self.route = Some(route);
    }
}

/// The device's frame in the surface's own named model ([`deckard_jam::deckard::leds`]).
///
/// Both models are one wire payload — bank 0x80 the buttons, 0x81 the tops, the matrix and the
/// groups, 0x82 the eight strips' meters — and both put the same LED at the same offset, so this
/// is a copy and not a translation. The surface model's banks differ in length from the wire's;
/// the overlap is what copies, and a name past the wire's payload stays dark.
pub(crate) fn named(frame: &Leds) -> deckard_jam::deckard::leds::Leds {
    fn copy(to: &mut [u8], from: &[u8]) {
        let n = to.len().min(from.len());
        to[..n].copy_from_slice(&from[..n]);
    }
    let mut out = deckard_jam::deckard::leds::Leds::default();
    copy(&mut out.buttons, &frame.buttons);
    copy(&mut out.matrix, &frame.pads);
    copy(&mut out.strips, &frame.strips);
    out
}

impl App {
    /// The JAM's events since the last frame, to its script; its lights and where its pads
    /// play kept current. As `mk3_sync` is, called with the window shown or not (`covered`), so
    /// the lights keep time with it minimized.
    pub(crate) fn jam_sync(&mut self, ctx: &eframe::egui::Context, covered: bool) {
        let Some(j) = &self.jam else {
            // No reader thread at all (started by `main`, never in tests): the panel and the page
            // are the surface's clients on their own, and they get the same two steps.
            self.jam_surface(ctx, Vec::new(), covered);
            return;
        };
        j.set_context(ctx);
        j.set_enabled(self.settings.jam_enabled);
        // (`--jam` runs the script with no Jam on the wire, for the strip's HIL.)
        let connected = j.connected() || self.jam_hil;
        let (events, pending) = (j.take_events(), j.take_pending());
        let now = Instant::now();
        if !connected {
            // A panel or a page is a client on its own: it needs the surface run with no hardware on
            // the wire, or a docked panel takes the painter's "no lights" guard and draws nothing.
            //
            // The device is kept while one is live. Before this the branch closed it and returned, so
            // the panel stayed dark for the rest of the session; calling `jam_surface` behind that
            // close would be worse — `jam_surface` opens a device when there is none, so every frame
            // would build one: a whole Lua state, the API and both device scripts, with the panel's
            // state (an open menu, a held SHIFT) from nothing, sixty times a second. Kept, it opens
            // once, exactly as the reader-less branch above leaves it.
            if self.jam_surface_live() {
                // The wire is gone, so the panel runs on a device of its own: say so once, rather
                // than leaving "connected" standing after an unplug.
                if self.status != "Maschine JAM disconnected" {
                    self.status = "Maschine JAM disconnected".into();
                }
                self.jam_surface(ctx, Vec::new(), covered);
                return;
            }
            if let Some(mut d) = self.jam_device.take() {
                let asked = d.close();
                self.jam_asked(asked);
                self.input_watched = false;
                self.status = "Maschine JAM disconnected".into();
            }
            return;
        }
        if self.jam_device.is_none() {
            let user = crate::menu::settings_dir().map(|d| d.join("controller"));
            let mut d = Device::new(DEVICE, user);
            let view = self.surface_view();
            let asked = d.open(&view, now);
            self.jam_device = Some(d);
            self.jam_asked(asked);
            self.status = "Maschine JAM connected".into();
            if self.jam_hil {
                eprintln!("Maschine JAM: --jam, no hardware");
            } else {
                eprintln!("Maschine JAM connected");
            }
        }
        if !self.jam_hil_presses.is_empty()
            && let Some(mut d) = self.jam_device.take()
        {
            let view = self.surface_view();
            // (Every key goes down before any comes up, so a chord like SHIFT + PAD_MODE
            // is a chord here as it is on the hardware.)
            let mut asked = Vec::new();
            let keys = std::mem::take(&mut self.jam_hil_presses);
            for key in &keys {
                asked.extend(d.button(key, true, &view, now));
            }
            for key in keys.iter().rev() {
                asked.extend(d.button(key, false, &view, now));
            }
            self.jam_device = Some(d);
            self.jam_asked(asked);
        }
        // Pad hits that came while no engine ran (it starts with the first).
        for (group, sound, pitch, velocity) in pending {
            self.play_note(Live::NoteOn { group, sound, pitch, velocity, length: deckard_model::PPQ });
        }
        self.jam_surface(ctx, events, covered);
    }

    /// Whether the Jam *surface* runs: the menu's switch on, and at least one client asking for
    /// it — the hardware reader, the docked panel or its own window, a browser on the served page
    /// (or `--jam`, the strip's HIL, which is a client with no wire).
    ///
    /// A browser on the tablet view's page counts the same way: a tablet-only
    /// session with nobody joined asks for nothing, and a joined one ticks.
    ///
    /// Every term is "a client is on it now", never "one exists": a panel that is built but hidden,
    /// or a server nobody has joined, asks for nothing, so a session that does not use the Jam pays
    /// no Jam tick. It is also why this is not the reader's `connected` alone — a panel with no
    /// hardware in sight is a session the Jam has to run for.
    pub(crate) fn jam_surface_live(&self) -> bool {
        self.settings.jam_enabled
            && (self.jam_hil
                || self.jam_reader_connected()
                || self.jam_panel_open()
                || self.jam_server.as_ref().is_some_and(crate::jam_server::Server::connected)
                || self.tablet_jam.connected_count() > 0)
    }

    /// Whether the hardware JAM's reader thread has one open.
    fn jam_reader_connected(&self) -> bool {
        self.jam.as_ref().is_some_and(JamIo::connected)
    }

    /// One frame of the Jam surface: the lifetime, the dispatch, the frame. Nothing here needs a
    /// reader — or any hardware: a session whose only client is the panel or the page runs exactly
    /// these steps.
    fn jam_surface(&mut self, ctx: &eframe::egui::Context, events: Vec<Event>, covered: bool) {
        // Drained every frame whether the surface runs or not: a press nobody reads still has to
        // leave the panel's queue, and nothing Jam-shaped runs with the menu's switch off.
        let virtual_events = self.jam_take_virtual();
        if !self.jam_surface_live() {
            self.jam_leave();
            return;
        }
        let now = Instant::now();
        if self.jam_device.is_none() {
            let user = crate::menu::settings_dir().map(|d| d.join("controller"));
            self.jam_open(user, now);
        }
        if !self.jam_hil_presses.is_empty()
            && let Some(mut d) = self.jam_device.take()
        {
            let view = self.surface_view();
            // (Every key goes down before any comes up, so a chord like SHIFT + PAD_MODE
            // is a chord here as it is on the hardware.)
            let mut asked = Vec::new();
            let keys = std::mem::take(&mut self.jam_hil_presses);
            for key in &keys {
                asked.extend(d.button(key, true, &view, now));
            }
            for key in keys.iter().rev() {
                asked.extend(d.button(key, false, &view, now));
            }
            self.jam_device = Some(d);
            self.jam_asked(asked);
        }
        // The virtual half plays its pads here, before the dispatch: the reader thread plays the
        // hardware's as it reads them, so this is the same order, and the same one-frame route.
        self.jam_play_virtual(&virtual_events);
        let mut all = events;
        all.extend(virtual_events);
        let (frame, route) = self.jam_events(all, now);
        self.jam_virtual.retain(route.clone());
        self.jam_show(ctx, &frame, &route);
        // (The window may be covered, with no frame to do it.)
        self.input_sync();
        ctx.request_repaint_after(if covered { crate::undrawn(ctx, FRAME) } else { FRAME });
        // Virtual hits that waited out the engineless window: replayed here, or a
        // tablet-only session stays silent until the reader plays first.
        for (group, sound, pitch, velocity) in self.jam_virtual.take_pending() {
            self.play_note(Live::NoteOn { group, sound, pitch, velocity, length: deckard_model::PPQ });
        }
    }

    /// Create and open the Jam's own stack (`maschine_jam` over a [`Device`]): the first live frame
    /// does it, whatever brought the client (a reader, a panel, a page, or `--jam`).
    fn jam_open(&mut self, user: Option<std::path::PathBuf>, now: Instant) {
        let mut d = Device::new(DEVICE, user);
        let view = self.surface_view();
        let asked = d.open(&view, now);
        self.jam_device = Some(d);
        self.jam_asked(asked);
        // A session with no hardware says so once, and only the reader's arrival is a connection.
        if self.jam_hil {
            eprintln!("Maschine JAM: --jam, no hardware");
        } else if self.jam_reader_connected() {
            self.status = "Maschine JAM connected".into();
            eprintln!("Maschine JAM connected");
        }
    }

    /// The last client went: the scripts' `close`, then the device is dropped. The default lifetime
    /// (create/drop): a session with no Jam client pays nothing for the Jam.
    fn jam_leave(&mut self) {
        let Some(mut d) = self.jam_device.take() else { return };
        let asked = d.close();
        self.jam_asked(asked);
        self.input_watched = false;
        if self.jam_reader_connected() {
            self.status = "Maschine JAM disconnected".into();
        }
        drop(d);
    }

    /// The docked panel's and the served page's events since the last frame, drained together.
    pub(crate) fn jam_take_virtual(&mut self) -> Vec<Event> {
        let mut events: Vec<Event> = Vec::new();
        if let Some(panel) = self.jam_panel.as_ref() {
            events.extend(panel.lock().unwrap_or_else(|e| e.into_inner()).events());
        }
        if let Some(server) = self.jam_server.as_mut() {
            events.extend(server.events());
        }
        // The tablet view's own server, beside the settings one: a press on the
        // page reaches the app through the same drain, or the view is display-only.
        if let Some(server) = self.tablet_jam.server_mut() {
            events.extend(server.events());
        }
        events
    }

    /// A virtual pad's hit, played on the app thread from the route the last frame retained: the
    /// reader thread's half of the pad-sound path, for a surface with no reader behind it. Only the
    /// pads play here; every other event is only ever the script's.
    fn jam_play_virtual(&mut self, events: &[Event]) {
        let out = self.output.as_ref().and_then(|o| o.as_ref().ok()).map(|o| o.sender()).filter(Sender::has_engine);
        let pads = &mut self.jam_virtual;
        for e in events {
            let Event::Pad { column, row, down } = *e else { continue };
            let pad = usize::from(column) + usize::from(row) * 8;
            if pads.sounding.len() <= pad {
                pads.sounding.resize(pad + 1, PadNotes::new());
            }
            if down {
                let (notes, velocity) = hit(pads.route.as_ref(), pad);
                match &out {
                    Some(o) => {
                        for &(group, sound, pitch) in &notes {
                            // Held until the pad is let go, as the reader thread's are.
                            o.live(Live::NoteOn { group, sound, pitch, velocity, length: i64::MAX });
                        }
                        pads.sounding[pad] = notes;
                    }
                    // (No engine yet: queue the notes for the sync's replay, which boots
                    // it — dropping them here silences a tablet-only session until the
                    // reader plays first, exactly the MK3's old gap.)
                    None => {
                        pads.pending.extend(notes.iter().map(|&(g, n, p)| (g, n, p, velocity)));
                        pads.sounding[pad] = PadNotes::new();
                    }
                }
            } else if let Some(o) = &out {
                for (group, sound, pitch) in std::mem::take(&mut pads.sounding[pad]) {
                    o.live(Live::NoteRelease { group, sound, pitch });
                }
            }
        }
    }

    /// The one frame, scaled once, fanned out to every client that takes it: the device's own wire
    /// frame, and the panel's and the page's named copy of those same bytes.
    pub(crate) fn jam_show(&mut self, ctx: &eframe::egui::Context, frame: &Leds, route: &PadMap) {
        if let Some(j) = &self.jam {
            j.set_leds(frame.clone());
            j.set_route(route.clone());
        }
        let named = named(&frame);
        self.jam_panel_show(ctx, &named);
        // The encoder's turn travels with the frame, from the panel's own gesture: the page
        // paints the rim from the same drag the on-screen painter shows.
        let turns = self
            .jam_panel
            .as_ref()
            .map(|panel| panel.lock().unwrap_or_else(|e| e.into_inner()).panel.fresh_turns(std::time::Instant::now()))
            .unwrap_or_default();
        if let Some(server) = self.jam_server.as_mut() {
            server.show(&named, turns.clone());
        }
        // The tablet view's own server, beside the settings one: every shown frame
        // reaches it too, or the page renders and stays dark.
        if let Some(server) = self.tablet_jam.server_mut() {
            server.show(&named, turns);
        }
    }

    /// The panel's retained frame, and its glass, when the frame changed.
    fn jam_panel_show(&self, ctx: &eframe::egui::Context, frame: &deckard_jam::deckard::leds::Leds) {
        let Some(shared) = self.jam_panel.as_ref() else { return };
        let mut panel = shared.lock().unwrap_or_else(|e| e.into_inner());
        if panel.frame() == Some(frame) {
            return;
        }
        // The panel keeps the frame while it is hidden, so opening it paints at once instead of
        // waiting for a script to change a light.
        panel.show(frame);
        // A changed frame has to be painted, and egui paints only the viewport a request names:
        // the docked panel is in the root, the panel's own window is its own viewport. The reader
        // thread's request names the root alone, so a device-driven frame would land in a windowed
        // panel's retained frame and never on its glass.
        crate::onscreen_jam::request_repaint(ctx);
    }

    /// Whether the on-screen Jam is showing: the menu's check mark reads this.
    pub(crate) fn jam_panel_open(&self) -> bool {
        // A poisoned lock recovers onto the data it holds: a panel that stopped painting must still
        // answer for itself instead of hiding the menu entry.
        self.jam_panel.as_ref().is_some_and(|panel| panel.lock().unwrap_or_else(|e| e.into_inner()).open)
    }

    /// The JAM's events, to its script: the lights and the pads' route after them.
    /// Hardware-free, so tests drive it with made-up events.
    pub(crate) fn jam_events(&mut self, events: Vec<Event>, now: Instant) -> (Leds, PadMap) {
        self.follow_edits();
        self.update_slot_view();
        // (The scripts read the settings on every page: this is a comparison against
        // the last build, so it costs nothing when nothing moved.)
        self.refresh_surface_settings();
        if self.jam_device.is_none() {
            return (Leds::default(), PadMap::default());
        }
        let stamp = self.surface_view_stamp();
        let mut view = match self.frame_surface_view.take() {
            Some((s, v)) if s == stamp => v,
            _ => std::rc::Rc::new(self.surface_view()),
        };
        let Some(mut d) = self.jam_device.take() else { return (Leds::default(), PadMap::default()) };
        d.share_view(&view);
        let mut asked = d.poll(now);
        for e in coalesced(events) {
            asked.extend(match e {
                Event::Button(name, down) => {
                    // Every button is the script's, the ENCODER's press included: it is
                    // the script's cursor and edit flag the strip draws, so the press that
                    // moves them has to be the script's too.
                    d.button(name, down, &view, now)
                }
                Event::Pad { column, row, down } => d.pad(column, row, down, &view, now),
                Event::Strip { strip, finger, kind, pos } => d.strip(strip, finger, kind.name(), pos, &view, now),
                Event::Encoder(steps) => {
                    // The ENCODER is the script's: on a menu it steps the menu's cursor,
                    // on the keyboard tab it steps the tab's when its edit flag is set,
                    // and everywhere else it does what the script does with it (tempo,
                    // levels, cue and inputs).
                    d.encoder(steps, &view, now)
                }
            });
        }
        asked.extend(d.tick(&view, now));
        let applied = self.jam_asked(asked);
        self.follow_edits();
        self.update_slot_view();
        // A turn or press the script handled changes state *after* it published the page,
        // so the page it drew still says what it said before (PERFORM FX showed the mode
        // from before its FX went in). One more tick over what the host now holds
        // republishes it — and it publishes only: applying its requests again would
        // double the ones a tick emits by nature (a held strip's touch-write).
        //
        // (It republishes against the page as the host now holds it, and it applies
        // nothing, so that one build also serves the lights below. `applied == 0` can
        // still leave the page stale — a press the script handled without asking
        // anything of the app moves its own cursor — hence the stamp check.)
        if applied > 0 || self.surface_view_stamp() != stamp {
            view = std::rc::Rc::new(self.surface_view());
            d.share_view(&view);
        }
        if applied > 0 {
            self.jam_republish(d.tick(&view, now));
        }
        let (leds, route) = (d.leds(&view, now), d.pad_map(&view, now));
        let error = d.error();
        if error != self.jam_error {
            if let Some(e) = &error {
                self.status = format!("controller script: {e}");
            }
            self.jam_error = error;
        }
        self.jam_device = Some(d);
        (leds, route)
    }

    /// What the script asked of the app.
    /// What the script asked of the app; how many requests it made (the page a script
    /// drew before them is stale, and the caller republishes).
    fn jam_asked(&mut self, asked: Vec<Out>) -> usize {
        self.jam_apply(asked, true)
    }

    /// The same, for the tick that exists only to republish a page: its requests are
    /// dropped, because the tick before it already applied this frame's.
    fn jam_republish(&mut self, asked: Vec<Out>) {
        let _ = self.jam_apply(asked, false);
    }

    fn jam_apply(&mut self, asked: Vec<Out>, apply: bool) -> usize {
        let mut made = 0;
        for a in asked {
            match a {
                Out::App(a) => {
                    if apply {
                        self.surface_act(a);
                    }
                    made += 1;
                }
                Out::Print(p) => self.print_notes(&p),
                Out::Message(m) => self.status = m,
                Out::Midi { .. } => {}
            }
        }
        made
    }

    /// Group `g`'s Perform FX's mode: one is added if the group has none.
    pub(crate) fn jam_perform_mode(&mut self, g: usize, mode: usize) {
        use deckard_doc::{Chain, Target};
        let Some(doc) = self.doc.clone() else { return };
        if self.perform_slot(g).is_none()
            && let Err(e) = doc.borrow_mut().add_perform_fx(g)
        {
            self.status = format!("can't add a Perform FX: {e}");
            return;
        }
        if let Some(i) = self.perform_slot(g) {
            crate::layout::apply_acts(
                self,
                vec![crate::layout::Act::SetParam(Target::ChainModule(Chain::Group(g), i), "mode", mode.min(7) as f64)],
            );
        }
    }

    /// A sound's Sampler's tune, or every Sampler's in a group moved together so that the
    /// first is at `semitones`. Sounds with no Sampler have no tune to set.
    pub(crate) fn jam_tune(&mut self, g: usize, sound: Option<usize>, semitones: f64) {
        use crate::layout::Act;
        use deckard_doc::Target;
        let Some(doc) = self.doc.clone() else { return };
        let tunes: Vec<(usize, f64)> = {
            let d = doc.borrow();
            let Some(group) = d.project().groups.get(g) else { return };
            group
                .sounds
                .iter()
                .enumerate()
                .filter_map(|(s, snd)| snd.sampler.as_ref().map(|x| (s, x.tune * SAMPLER_TUNE_SEMITONES)))
                .collect()
        };
        let to_param = |st: f64| (st / SAMPLER_TUNE_SEMITONES).clamp(-1.0, 1.0);
        let acts = match sound {
            Some(s) => {
                tunes.iter().filter(|(x, _)| *x == s).map(|_| Act::SetParam(Target::Sampler(g, s), "tune", to_param(semitones))).collect()
            }
            None => {
                let Some(&(_, first)) = tunes.first() else { return };
                let by = semitones - first;
                tunes.iter().map(|&(s, t)| Act::SetParam(Target::Sampler(g, s), "tune", to_param(t + by))).collect()
            }
        };
        crate::layout::apply_acts(self, acts);
    }

    /// Control knob `pos` back to its default.
    pub(crate) fn jam_reset_knob(&mut self, pos: usize) {
        let Some(doc) = self.doc.clone() else { return };
        let knobs = if self.channel {
            let Some((_, _, pg)) = crate::layout::channel_page(self, &doc.borrow()) else { return };
            pg.slots
        } else {
            let Some(pg) = self.slot.and_then(|i| crate::layout::slot_page(self, doc.borrow().project(), i)) else { return };
            pg.knobs
        };
        if let Some(Some((_, _, _, Some(edit)))) = knobs.get(pos).cloned() {
            crate::layout::apply_acts(self, vec![crate::layout::Act::Exact(Box::new(edit.reset()))]);
        }
    }
}
