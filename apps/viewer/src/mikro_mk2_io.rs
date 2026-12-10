//! The Maschine Mikro MK2 over USB (`deckard-mikro-mk2`): a dedicated thread reads the controller.
//! Pads play straight from that thread, as the MK3's and JAM's do, so a note never waits for a
//! frame; every event also goes to the app, which hands it to the controller script
//! (`crates/surface/lua/devices/maschine_mikro_mk2`).
//!
//! Preferences ▸ MIDI switches it off.

use crate::App;
use deckard_engine::Live;
use deckard_engine::output::Sender;
use deckard_mikro_mk2::{Event, MikroMk2, Screen, leds::Leds};
use deckard_surface::device::{Device, Out, PadMap, PadNotes};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The script's id: `devices/<id>/`.
pub const DEVICE: &str = "maschine_mikro_mk2";

/// How often the lights and OLED screen want redrawing when nothing else asks.
const FRAME: Duration = Duration::from_millis(16);

const LOGO_FONT: &[u8] = include_bytes!("../assets/logo.ttf");

/// Rasterize one line of the branding font into the MK2's 1-bit framebuffer.
fn draw_logo_line(screen: &mut Screen, row: usize, col: usize, region_width: usize, text: &str, target_width: f32) {
    let Ok(font) = fontdue::Font::from_bytes(LOGO_FONT, fontdue::FontSettings::default()) else { return };
    // Match the original bold 5x7 line's 53-pixel advance.  Scaling the font
    // before rasterization keeps the result crisp on the 1-bit framebuffer.
    let reference_size = 9.0;
    let reference_metrics: Vec<_> = text.chars().map(|ch| font.metrics(ch, reference_size)).collect();
    let reference_width: f32 = reference_metrics.iter().map(|m| m.advance_width).sum();
    let size = reference_size * target_width / reference_width;
    let metrics: Vec<_> = text.chars().map(|ch| font.metrics(ch, size)).collect();
    let text_width: f32 = metrics.iter().map(|m| m.advance_width).sum();
    let mut pen = (col as f32 + (region_width as f32 - text_width) / 2.0).max(col as f32);
    let baseline = row as f32 + size * 0.82;
    for (ch, metric) in text.chars().zip(metrics) {
        let (raster, bitmap) = font.rasterize(ch, size);
        let left = (pen + raster.xmin as f32).round() as isize;
        let top = (baseline - raster.height as f32 - raster.ymin as f32).round() as isize;
        for y in 0..raster.height {
            for x in 0..raster.width {
                if bitmap[y * raster.width + x] >= 128 {
                    let sx = left + x as isize;
                    let sy = top + y as isize;
                    if sx >= 0 && sy >= 0 {
                        screen.set(sy as usize, sx as usize, true);
                    }
                }
            }
        }
        pen += metric.advance_width;
    }
}

#[derive(Default)]
#[cfg_attr(test, allow(dead_code))]
pub(crate) struct Shared {
    /// Preferences' switch (until told, on: the app sets it as it starts).
    enabled: bool,
    connected: bool,
    status: String,
    events: Vec<Event>,
    /// Pad hits that came while no engine played: (group, sound, pitch, velocity).
    pending: Vec<(usize, usize, i64, i64)>,
    /// Notes currently held by Mikro pads, for the piano-roll UI.
    pub(crate) active: std::collections::HashSet<(usize, usize, i64)>,
    /// Last time Mikro input changed the playable route or started a pad note.
    last_used: Option<Instant>,
    output: Option<Sender>,
    route: Option<PadMap>,
    velocity_scaling: i8,
    leds: Option<Leds>,
    leds_seq: u64,
    screen: Option<Screen>,
    screen_seq: u64,
    goodbye: Option<Screen>,
    repaint: Option<eframe::egui::Context>,
    /// DECKARD is closing: lights and screen off, then stop.
    closing: bool,
    closed: bool,
}

pub struct MikroMk2Io {
    shared: Arc<Mutex<Shared>>,
}

impl MikroMk2Io {
    /// Start looking for a Maschine Mikro MK2 (and keep looking: it may be plugged in later).
    pub fn start() -> MikroMk2Io {
        let shared: Arc<Mutex<Shared>> = Arc::default();
        let s = shared.clone();
        std::thread::Builder::new().name("DECKARD MIKRO MK2".into()).spawn(move || run(&s)).ok();
        MikroMk2Io { shared }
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

    pub fn set_velocity_scaling(&self, scaling: i8) {
        self.shared.lock().unwrap().velocity_scaling = scaling;
    }

    pub fn connected(&self) -> bool {
        self.shared.lock().unwrap().connected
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
        let mut s = self.shared.lock().unwrap();
        if s.route.as_ref().is_some_and(|old| old != &route) {
            s.last_used = Some(Instant::now());
        }
        s.route = Some(route);
    }

    /// When Mikro was most recently used as a playable input source.
    pub fn last_used(&self) -> Option<Instant> {
        self.shared.lock().unwrap().last_used
    }

    /// A current keyboard-mode pitch for the focused sound, if the Mikro's
    /// route contains one. The keyboard octave controls are reflected here.
    pub fn keyboard_key(&self, sound: usize) -> Option<i64> {
        self.shared
            .lock()
            .unwrap()
            .route
            .as_ref()?
            .pads
            // Pad 1 is the bottom-left physical pad. It is the canonical
            // bottom note of Mikro's keyboard layout; the 8x8 map stores it
            // at column 0, row 3 rather than at index 0.
            .get(pad_map_index(1))?
            .iter()
            .find(|&&(_, s, pitch)| s == sound && (0..128).contains(&pitch))
            .map(|&(_, _, pitch)| pitch)
    }

    /// Notes currently held by Mikro pads for the focused sound.
    pub fn active_pitches(&self, group: usize, sound: usize) -> Vec<i64> {
        self.shared.lock().unwrap().active.iter().filter_map(|&(g, s, pitch)| (g == group && s == sound).then_some(pitch)).collect()
    }

    /// Light the LEDs so (only what changed is sent).
    pub fn set_leds(&self, leds: Leds) {
        let mut s = self.shared.lock().unwrap();
        s.leds = Some(leds);
        s.leds_seq = s.leds_seq.wrapping_add(1);
    }

    /// Update the 128×32 monochrome OLED screen (only sent when pixels change).
    pub fn set_screen(&self, screen: Screen) {
        let mut s = self.shared.lock().unwrap();
        s.screen = Some(screen);
        s.screen_seq = s.screen_seq.wrapping_add(1);
    }

    pub fn shut_down(&self) {
        let mut s = self.shared.lock().unwrap();
        s.closing = true;
        s.leds = Some(Leds::blank());
        s.screen = Some(Screen::new());
        s.repaint = None;
    }

    pub fn closed(&self) -> bool {
        self.shared.lock().unwrap().closed
    }

    /// A Mikro handle with no USB thread, for tests that only check shutdown cleanup.
    #[cfg(test)]
    pub(crate) fn detached() -> MikroMk2Io {
        MikroMk2Io { shared: Arc::default() }
    }

    /// A connected handle with deterministic input queues for app-side tests.
    #[cfg(test)]
    pub(crate) fn test_connected(events: Vec<Event>, pending: Vec<(usize, usize, i64, i64)>) -> MikroMk2Io {
        let shared = Shared { connected: true, events, pending, ..Shared::default() };
        MikroMk2Io { shared: Arc::new(Mutex::new(shared)) }
    }

    /// The screen frame `shut_down` queued, if it has.
    #[cfg(test)]
    pub(crate) fn queued_screen(&self) -> Option<Screen> {
        self.shared.lock().unwrap().goodbye.clone()
    }
}

/// Convert pad 1..16 to PadMap 0..63 index.
/// Pad 1 is bottom-left (col 0, row 3).
/// In PadMap: idx = col + row * 8.
pub(crate) fn pad_map_index(pad: usize) -> usize {
    if !(1..=16).contains(&pad) {
        return 0;
    }
    let col = (pad - 1) % 4;
    let row = 3 - (pad - 1) / 4;
    col + row * 8
}

/// What a pad's hit does: the notes it started and velocity.
/// Respects per-pad velocity overrides (e.g. 16 Velocities), Fixed Velocity mode,
/// or falls back to pressure-sensitive velocity with the user's velocity scaling curve.
pub(crate) fn hit(route: Option<&PadMap>, pad: usize, pressure: f64, scaling: i8) -> (PadNotes, i64) {
    let pressure_vel = ((crate::mk3_io::pad_velocity(pressure, scaling) * 127.0).round() as i64).clamp(1, 127);
    match route {
        Some(r) => {
            let idx = pad_map_index(pad);
            let notes = r.pads.get(idx).cloned().unwrap_or_default();
            let vel = r
                .pad_velocities
                .get(idx)
                .copied()
                .flatten()
                .or_else(|| r.fixed_velocity.then_some(r.velocity.clamp(1, 127)))
                .unwrap_or(pressure_vel);
            (notes, vel)
        }
        None => (Vec::new(), pressure_vel),
    }
}

/// Velocity update for continuous pad pressure (Note Repeat / Arp dynamics).
/// Returns `None` when fixed velocity or a per-pad velocity override (e.g. 16 Velocities)
/// controls the pad's loudness.
pub(crate) fn repeat_pressure_velocity(route: Option<&PadMap>, pad: usize, pressure: f64, scaling: i8) -> Option<i64> {
    if let Some(r) = route {
        let idx = pad_map_index(pad);
        if r.fixed_velocity || r.pad_velocities.get(idx).copied().flatten().is_some() {
            return None;
        }
    }
    Some(((crate::mk3_io::pad_velocity(pressure, scaling) * 127.0).round() as i64).clamp(1, 127))
}

pub(crate) fn coalesced(events: Vec<Event>) -> Vec<Event> {
    events
}

fn run(shared: &Arc<Mutex<Shared>>) {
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
        let mut mikro = match MikroMk2::open() {
            Some(m) => m,
            None => {
                shared.lock().unwrap().status = "Maschine Mikro MK2: not found".into();
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };
        {
            let mut s = shared.lock().unwrap();
            s.connected = true;
            s.status = "Maschine Mikro MK2 connected".into();
        }
        let mut sounding: Vec<PadNotes> = vec![Vec::new(); 16];
        let mut last_vel: [Option<i64>; 16] = [None; 16];
        let mut pad_flash = PadFlash::default();
        let mut applied_leds_seq = 0u64;
        let mut applied_screen_seq = 0u64;

        loop {
            let (closing, enabled) = {
                let s = shared.lock().unwrap();
                (s.closing, s.enabled)
            };
            if closing || !enabled {
                let _ = mikro.send_leds(&Leds::blank());
                let mut bye = Screen::new();
                const STANDBY_ICON: [u64; 30] = [
                    0xfffffffffffffff0,
                    0xfffffffffffffff0,
                    0x8000000000000010,
                    0x8000000000000010,
                    0xfffffffffffffff0,
                    0x8000000000000010,
                    0x80000001f3e7cf90,
                    0x8fff1871f3e7cf90,
                    0x88013c71f3e7cf90,
                    0x88016601f3e7cf90,
                    0x8801660000000010,
                    0x88013c71f3e7cf90,
                    0x88011871f3e7cf90,
                    0x8fff0001f3e7cf90,
                    0x80000001f3e7cf90,
                    0x8f7bde7000000010,
                    0x8f7bde71f3e7cf90,
                    0x80000001f3e7cf90,
                    0x80000001f3e7cf90,
                    0x8f7bde71f3e7cf90,
                    0x8f7bde7000000010,
                    0x80000001f3e7cf90,
                    0x8f7bde71f3e7cf90,
                    0x8f7bde71f3e7cf90,
                    0x80000001f3e7cf90,
                    0xfffffffffffffff0,
                    0x8000000000000010,
                    0x8000000000000010,
                    0xfffffffffffffff0,
                    0xfffffffffffffff0,
                ];
                let ox = 3usize;
                let oy = 4usize;
                for (ry, row_bits) in STANDBY_ICON.iter().enumerate() {
                    for x in 0..60usize {
                        if (row_bits >> (63 - x)) & 1 == 1 {
                            bye.set(oy + ry, ox + x, true);
                        }
                    }
                }
                // Keep the original composition: controller image at left,
                // plain branding text in the upper-right quadrant, and the
                // original lower caption. Use lowercase because the logo font
                // reserves its uppercase glyphs for the Blade Runner mark.
                draw_logo_line(&mut bye, 10, 66, 60, "deckard", 53.0);
                bye.draw_text_centered(22, 66, 60, "MIKRO MK2", true);
                bye.draw_text_centered(22, 67, 60, "MIKRO MK2", true);
                bye.hline(38, 16, 96, true);
                bye.draw_text_centered(46, 0, 128, "PRODUCTION STUDIO", true);
                let _ = mikro.send_screen(&bye);
                let mut s = shared.lock().unwrap();
                s.leds = None;
                s.screen = None;
                s.route = None;
                s.events.clear();
                s.closed = closing;
                s.connected = false;
                release(&mut s, &mut sounding);
                if closing {
                    return;
                }
                break;
            }

            let events = mikro.drain();
            let mut flash_dirty = false;
            if !events.is_empty() {
                let mut s = shared.lock().unwrap();
                let out = s.output.clone().filter(Sender::has_engine);
                let route = s.route.clone();
                let scaling = s.velocity_scaling;
                for e in &events {
                    match *e {
                        Event::PadOn(pad, pressure) => {
                            pad_flash.on_pad(pad, true);
                            flash_dirty = true;
                            let idx = pad.saturating_sub(1).min(15);
                            let (notes, velocity) = hit(route.as_ref(), pad, pressure, scaling);
                            last_vel[idx] = Some(velocity);
                            if let Some(o) = &out {
                                for &(group, sound, pitch) in &notes {
                                    o.live(Live::NoteOn { group, sound, pitch, velocity, length: i64::MAX });
                                }
                                sounding[idx] = notes;
                            } else {
                                for &(g, sfx, p) in &notes {
                                    s.pending.push((g, sfx, p, velocity));
                                }
                                sounding[idx] = notes;
                            }
                            s.active.extend(sounding[idx].iter().map(|(g, sfx, n)| (*g, *sfx, *n)));
                            s.last_used = Some(Instant::now());
                        }
                        Event::PadPressure(pad, pressure) => {
                            let idx = pad.saturating_sub(1).min(15);
                            if !sounding[idx].is_empty() {
                                if let Some(velocity) = repeat_pressure_velocity(route.as_ref(), pad, pressure, scaling) {
                                    if last_vel[idx] != Some(velocity) {
                                        last_vel[idx] = Some(velocity);
                                        if let Some(o) = &out {
                                            for &(group, sound, pitch) in &sounding[idx] {
                                                o.live(Live::RepeatPressure { group, sound, pitch, velocity });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        Event::PadOff(pad) => {
                            pad_flash.on_pad(pad, false);
                            flash_dirty = true;
                            let idx = pad.saturating_sub(1).min(15);
                            last_vel[idx] = None;
                            let notes = std::mem::take(&mut sounding[idx]);
                            for (group, sound, pitch) in &notes {
                                let still_held = sounding.iter().any(|slot| slot.iter().any(|n| n == &(*group, *sound, *pitch)));
                                if !still_held {
                                    s.active.remove(&(*group, *sound, *pitch));
                                    if let Some(o) = &out {
                                        o.live(Live::NoteRelease { group: *group, sound: *sound, pitch: *pitch });
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
                s.events.extend(events);
                if let Some(ctx) = &s.repaint {
                    ctx.request_repaint();
                }
            }

            let (leds, leds_seq, screen, screen_seq) = {
                let s = shared.lock().unwrap();
                (s.leds.clone(), s.leds_seq, s.screen.clone(), s.screen_seq)
            };
            let has_leds = if let Some(l) = leds {
                if leds_seq != applied_leds_seq {
                    pad_flash.on_script_leds(l);
                    applied_leds_seq = leds_seq;
                    true
                } else {
                    flash_dirty && applied_leds_seq != 0
                }
            } else {
                false
            };
            if has_leds {
                let _ = mikro.send_leds(&pad_flash.leds());
                pad_flash.released = [false; 16];
            }
            if let Some(scr) = screen {
                if screen_seq != applied_screen_seq {
                    let _ = mikro.send_screen(&scr);
                    applied_screen_seq = screen_seq;
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
}

/// Immediate pad LED flash for the HID thread.
#[derive(Default, Clone)]
pub(crate) struct PadFlash {
    base: Leds,
    rest: [(u8, u8, u8); 16],
    held: [bool; 16],
    released: [bool; 16],
}

impl PadFlash {
    pub(crate) fn on_script_leds(&mut self, next: Leds) {
        self.base = next;
        for pad in 1..=16usize {
            let i = pad - 1;
            if !self.held[i] {
                let idx = pad_hw_index(pad);
                let b = self.base.as_bytes();
                let base = 30 + idx * 3;
                self.rest[i] = (b[base], b[base + 1], b[base + 2]);
                self.released[i] = false;
            }
        }
    }

    pub(crate) fn on_pad(&mut self, pad: usize, down: bool) {
        if !(1..=16).contains(&pad) {
            return;
        }
        let i = pad - 1;
        if down {
            self.held[i] = true;
            self.released[i] = false;
        } else {
            self.held[i] = false;
            self.released[i] = true;
        }
    }

    pub(crate) fn leds(&self) -> Leds {
        let mut out = self.base.clone();
        for pad in 1..=16usize {
            let i = pad - 1;
            if self.held[i] {
                // The Lua device owns the pad colour.  In particular,
                // Keyboard/Chords use the Sound/group palette while held,
                // and 16 Velocities deliberately uses white.  Replacing
                // every held pad here with white loses that distinction.
                let idx = pad_hw_index(pad);
                let base = 30 + idx * 3;
                out.set_pad_rgb(pad, self.base.as_bytes()[base], self.base.as_bytes()[base + 1], self.base.as_bytes()[base + 2]);
            } else if self.released[i] {
                let (r, g, b) = self.rest[i];
                out.set_pad_rgb(pad, r, g, b);
            }
        }
        out
    }
}

fn pad_hw_index(pad_number: usize) -> usize {
    let n = pad_number.saturating_sub(1).min(15);
    let row_from_bottom = n / 4;
    let col = n % 4;
    let row_from_top = 3 - row_from_bottom;
    row_from_top * 4 + col
}

/// Release any sounding notes when the Mikro MK3 disconnects or is turned off.
pub(crate) fn release(s: &mut Shared, sounding: &mut [PadNotes]) {
    s.active.clear();
    let Some(o) = s.output.as_ref().filter(|o| o.has_engine()) else {
        for notes in sounding {
            notes.clear();
        }
        return;
    };
    for notes in sounding {
        for (group, sound, pitch) in std::mem::take(notes) {
            o.live(Live::NoteRelease { group, sound, pitch });
        }
    }
}

impl App {
    /// A Mikro pad press in Manual slicing is a chop trigger: put a marker at the
    /// currently playing frame.  `Catch(true)` deliberately skips beat snapping so the
    /// hardware press records the exact playhead position.
    fn mikro_mk2_manual_slice_pad(&mut self) -> bool {
        if self.sampling_open && self.sampling.tab == 2 && self.sampling.slice_mode == 3 && self.sampling.playhead.is_some() {
            let before = self.sampling.slices.len();
            self.sampling_act(crate::layout::sampling::SamplingAct::Catch(true));
            return self.sampling.slices.len() != before;
        }
        false
    }

    /// Synchronize the Maschine Mikro MK2 controller state with the app and surface scripts.
    pub(crate) fn mikro_mk2_sync(&mut self, ctx: &eframe::egui::Context, covered: bool) {
        let Some(m) = &self.mikro_mk2 else { return };
        m.set_context(ctx);
        m.set_enabled(self.settings.mikro_mk2_enabled);
        m.set_velocity_scaling(self.settings.velocity_scaling);
        let connected = m.connected();
        let (events, pending) = (m.take_events(), m.take_pending());
        let now = Instant::now();

        if !connected {
            if let Some(mut d) = self.mikro_mk2_device.take() {
                let asked = d.close();
                self.mikro_mk2_asked(asked);
                self.status = "Maschine Mikro MK2 disconnected".into();
            }
            return;
        }

        if self.mikro_mk2_device.is_none() {
            let user = crate::menu::settings_dir().map(|d| d.join("controller"));
            let mut d = Device::new(DEVICE, user);
            let view = self.surface_view();
            let asked = d.open(&view, now);
            self.mikro_mk2_device = Some(d);
            self.mikro_mk2_asked(asked);
            self.status = "Maschine Mikro MK2 connected".into();
            eprintln!("Maschine Mikro MK2 connected");
        }

        let (leds, screen, route) = self.mikro_mk2_events(events, now);
        if let Some(m) = &self.mikro_mk2 {
            m.set_leds(leds.scaled(self.settings.led_brightness));
            m.set_screen(screen);
            m.set_route(route);
        }

        // Pad hits that came while no engine ran
        for (group, sound, pitch, velocity) in pending {
            self.play_note(Live::NoteOn { group, sound, pitch, velocity, length: deckard_model::PPQ });
        }

        self.input_sync();
        ctx.request_repaint_after(if covered { crate::undrawn(ctx, FRAME) } else { FRAME });
    }

    /// Process Mikro events through its Lua device script: produce LEDs, OLED screen, and pad route.
    pub(crate) fn mikro_mk2_events(&mut self, events: Vec<Event>, now: Instant) -> (Leds, Screen, PadMap) {
        self.update_slot_view();
        let view = self.surface_view();
        let Some(mut d) = self.mikro_mk2_device.take() else {
            return (Leds::default(), Screen::default(), PadMap::default());
        };

        let mut asked = d.poll(now);
        let mut manual_slice_changed = false;
        for e in coalesced(events) {
            asked.extend(match e {
                Event::Button(name, down) => d.button(name, down, &view, now),
                Event::EncoderTurn(delta) => d.encoder(delta as i32, &view, now),
                Event::PadOn(pad, _) => {
                    manual_slice_changed |= self.mikro_mk2_manual_slice_pad();
                    let col = ((pad - 1) % 4) as u8;
                    let row = (3 - (pad - 1) / 4) as u8;
                    d.pad(col, row, true, &view, now)
                }
                Event::PadOff(pad) => {
                    let col = ((pad - 1) % 4) as u8;
                    let row = (3 - (pad - 1) / 4) as u8;
                    d.pad(col, row, false, &view, now)
                }
                Event::PadPressure(_, _) => Vec::new(),
            });
        }
        asked.extend(d.tick(&view, now));
        let view_stale = !asked.is_empty() || manual_slice_changed;
        self.mikro_mk2_asked(asked);
        // Restore `mikro_device` before calling `surface_view()` so `self.mikro_mk2_device.is_some()`
        // remains true when populating `v.browser` and `v.control.modules` for LEDs and OLED.
        self.mikro_mk2_device = Some(d);
        let view = if view_stale {
            self.sync_arp();
            self.update_slot_view();
            self.surface_view()
        } else {
            view
        };
        let d = self.mikro_mk2_device.as_mut().expect("restored above");
        let (leds, screen, route) = (d.mikro_mk2_leds(&view, now), d.mikro_mk2_screen(&view, now), d.pad_map(&view, now));

        let error = d.error();
        if error != self.mikro_mk2_error {
            if let Some(e) = &error {
                self.status = format!("controller script: {e}");
            }
            self.mikro_mk2_error = error;
        }
        (leds, screen, route)
    }

    /// Handle actions requested by the Mikro MK3 Lua script.
    fn mikro_mk2_asked(&mut self, asked: Vec<Out>) {
        for a in asked {
            match a {
                Out::App(a) => self.surface_act(a),
                Out::Print(p) => self.print_notes(&p),
                Out::Message(m) => self.status = m,
                Out::Midi { .. } => {}
            }
        }
    }
}
