//! The on-screen Jam's core: pointer contact in, [`deckard_jam::Event`]s out, no window.
//!
//! [`Panel`] turns pointer contact into the very events the Jam's hardware decoder emits, so
//! everything downstream — `App::jam_input`, the scripts — reads the panel and the device
//! alike, and a virtual press has no second path to keep in step. It
//! holds no painting and no egui context: which finger is where, the per-finger gesture state,
//! and a queue of emitted events. The painter forwards contact into it; the tests beside this
//! module pin the gestures with no window.
//!
//! The names are the hardware's own. A control's id in [`crate::jam_layout`] is the `NI.HW`
//! constant the scripts switch on, and the decoder's name for that constant is the one
//! [`jam_layout::input`] spells — one table says both, so nothing here invents a button. The LED a
//! control lights is a second vocabulary, [`hid_name`]'s, and [`crate::jam_map`] is that one table.
//!
//! Gesture map, per control kind:
//! Gesture map, per control kind. The events are the hardware decoder's own, and
//! [`jam_layout::input`] is what names a control in that vocabulary — one table, so the panel and
//! the device cannot word one press two ways:
//! - button and matrix cell: down emits the control's own `Button(name, true)` or
//!   `Pad { column, row, down: true }`, and up emits the same with `false`;
//! - encoder: a drag past the dead zone emits `Encoder(clicks)` (right and up turn clockwise), and
//!   the push is `Button("ENCODER", true)` then `false`) **on release**, only if the gesture never
//!   turned: one disc, two gestures, and the press cannot be claimed on the way down without
//!   swallowing every turn that follows it;
//! - strip: down/move/up emit `Strip { strip, finger: 0, kind, pos }`, `strip` being the strip's
//!   own `TouchID` (`strip_a` is 0) and `pos` the pointer's place across it as 0..1.
//!
//! One hardware signal has no gesture here: the encoder's capacitive cap touch
//! (`encoder_touch`). A pointer that presses the encoder cannot say whether the finger then
//! stayed on the cap, so the panel reports the push alone and the cap touch reaches no script.

use crate::jam_layout::{self, Control, Input, Kind};
use crate::jam_map;
use crate::onscreen_mk3::{Turn, moved};
use deckard_jam::{Event, Touch};
use eframe::egui;
use std::collections::HashMap;

/// The panel's own size: the canvas both panels are drawn on, which is the MK3's stage. The Jam's
/// own stage is shorter and is drawn top-aligned in it; the rest is moulding.
pub fn surface_size() -> egui::Vec2 {
    egui::vec2(jam_layout::WIDTH, jam_layout::CANVAS_HEIGHT)
}

/// Drag swallowed before the encoder starts turning: small jitters are not turns, and a press is a
/// press. The first click needs `DEAD_ZONE_PX + PIXELS_PER_CLICK` of travel, so a hand that wobbles a
/// few pixels while clicking still clicks.
const DEAD_ZONE_PX: f32 = 5.0;
/// Pixels of drag past the dead zone for one encoder click.
const PIXELS_PER_CLICK: f32 = 6.0;
/// The most clicks one `Wheel` carries: the hardware reports a signed 4-bit count, `-8..=+7`,
/// and `jam_map` sends the count whole, so a wider drag is split into reports rather than
/// reporting a turn the device could not have produced.
const CLICKS_PER_REPORT_MAX: i32 = 7;
const CLICKS_PER_REPORT_MIN: i32 = -8;

/// Which finger is where, the per-finger gesture state, and the queue of emitted events.
#[derive(Debug, Default)]
pub struct Panel {
    down: HashMap<usize, &'static Control>,
    drags: Vec<Drag>,
    out: Vec<Event>,
    /// The wheel's last turn: which way, how far, how fast. The Jam has one encoder, so one slot —
    /// and it is the MK3 knobs' own state ([`crate::onscreen_mk3::moved`]), because a turn is one
    /// gesture whatever the panel it happens on.
    turning: Option<Turn>,
    /// Buttons kept held, by wire name: a double-tap or the side drawer holds one until the
    /// next tap on it, for a pointer that can't hold one button while it presses another.
    held: Vec<&'static str>,
    /// The last tap on a button that holds, and when (see [`HOLDS`]).
    last_tap: Option<(&'static str, std::time::Instant)>,
}

/// The buttons DECKARD's Jam layer reads as held (`devices/maschine_jam/main.lua`): SHIFT,
/// SELECT, SOLO, MUTE, DUPLICATE and CLEAR act on what's pressed next, a channel mode's
/// button picks the channel, and GRID, STEP and NOTES have their own held combinations.
/// The side drawer's keys, by wire name, with the name on the key; a double-tap on one
/// keeps it held.
pub(crate) const HOLDS: [(&str, &str); 15] = [
    ("SHIFT", "SHIFT"),
    ("SELECT", "SELECT"),
    ("SOLO", "SOLO"),
    ("MUTE", "MUTE"),
    ("DUPLICATE", "DUPLICATE"),
    ("CLEAR", "CLEAR"),
    ("MACRO", "MACRO"),
    ("LEVEL", "LEVEL"),
    ("AUX", "AUX"),
    ("CONTROL", "CONTROL"),
    ("TUNE", "TUNE"),
    ("SWING", "SWING"),
    ("GRID", "GRID"),
    ("STEP", "STEP"),
    ("NOTES", "NOTES"),
];

/// One held finger's gesture state: everything `pointer_move` and `pointer_up` need without
/// re-hitting the table, so a gesture always reports the control it started on.
#[derive(Debug)]
struct Drag {
    finger: usize,
    state: Gesture,
}

/// The gesture state per control kind. The encoder carries its drag accumulator, the strip its
/// rect and last position so a move stays in the down control's own coordinates.
#[derive(Debug)]
enum Gesture {
    /// A control that holds one switch until the finger lifts: a drawn button or a matrix cell.
    /// The control it started on is in `Panel::down`, which names the release.
    Hold,
    Encoder {
        last: egui::Pos2,
        acc: f32,
        sent: i32,
        /// Whether this gesture has turned at all — a turn and back is still a turn, not a press.
        ever: bool,
    },
    Strip {
        strip: usize,
        rect: egui::Rect,
        pos: f64,
    },
    /// A control kind the panel holds but has no gesture for. Unreachable from the fixed table
    /// (it draws buttons, one encoder and eight strips); a silent hold rather than a panic.
    Idle,
}

/// The decoder's name for a control, which is also the name of the LED it lights: the panel and
/// the glass address a control by the same name, and [`crate::jam_map`]'s table is the one
/// place that says which `NI.HW` constant is which decoded name. `None` for a control the
/// decoder never names (the eight strips, whose only address is their `TouchID`).
pub(crate) fn hid_name(id: &str) -> Option<&'static str> {
    jam_map::led_name(id)
}

/// The `TouchID` a strip control is: `strip_a` is 0 through `strip_h` is 7, the hardware's own
/// numbering — the table names strips by letter precisely because no `NI.HW` constant exists
/// for one.
pub(crate) fn strip_index(id: &str) -> Option<usize> {
    let [letter] = id.strip_prefix("strip_")?.as_bytes() else { return None };
    (b'a'..=b'h').contains(letter).then(|| usize::from(letter - b'a'))
}

/// Clicks of drag the accumulator has earned: nothing inside the dead zone, then one per
/// [`PIXELS_PER_CLICK`] px, signed by direction.
fn turn_clicks(acc: f32) -> i32 {
    let over = acc.abs() - DEAD_ZONE_PX;
    if over < 0.0 { 0 } else { (over / PIXELS_PER_CLICK) as i32 * acc.signum() as i32 }
}

/// The position of a pointer along a strip: how far **up** it, 0 at the bottom and 1 at the top.
///
/// The Jam's eight strips are vertical columns, and the scripts count a strip's LEDs from the bottom
/// (`devices/maschine_jam/main.lua:13`), so that is the axis and the direction a finger's place is
/// reported in. This read the *horizontal* fraction, copied from the MK3 whose strip is one long
/// horizontal ribbon: on a 30 px-wide column a drag up or down reported the same number every time,
/// so a strip answered only a sideways twitch and a tap landed wherever the pointer happened to be
/// across it.
fn strip_pos(rect: egui::Rect, p: egui::Pos2) -> f64 {
    (1.0 - (p.y - rect.min.y) / rect.height()).clamp(0.0, 1.0) as f64
}

/// A press or a release on `input`: the event the hardware's own report of that control is.
fn press(input: Input, down: bool) -> Event {
    match input {
        Input::Button(name) => Event::Button(name, down),
        Input::Pad { column, row } => Event::Pad { column, row, down },
    }
}

/// Queue a turn as the reports the hardware would have sent: one `Wheel` per signed 4-bit count.
fn push_turn(out: &mut Vec<Event>, clicks: i32) {
    let mut left = clicks;
    while left > CLICKS_PER_REPORT_MAX {
        out.push(Event::Encoder(CLICKS_PER_REPORT_MAX));
        left -= CLICKS_PER_REPORT_MAX;
    }
    while left < CLICKS_PER_REPORT_MIN {
        out.push(Event::Encoder(CLICKS_PER_REPORT_MIN));
        left -= CLICKS_PER_REPORT_MIN;
    }
    if left != 0 {
        out.push(Event::Encoder(left));
    }
}

impl Panel {
    /// A finger touched the panel: [`crate::jam_layout::at`] decides the control, and the down
    /// event (if any) queues. A down for a finger that is already down releases the old gesture
    /// first, exactly as `pointer_up` would, so no control sticks when a caller does not pair
    /// down with up. A down on no control, or on a strip another finger already holds, records
    /// nothing: one strip is one touch surface, and its `TouchID` is the whole address.
    pub fn pointer_down(&mut self, finger: usize, p: egui::Pos2) {
        let Some(control) = jam_layout::at(p) else { return };
        if control.kind == Kind::Strip
            && let Some(strip) = strip_index(control.id)
            && self.strips_held().any(|(held, by)| held == strip && by != finger)
        {
            return;
        }
        self.release_drag(finger);
        self.down.insert(finger, control);
        let state = match control.kind {
            Kind::Button | Kind::Pad => match jam_layout::input(control) {
                // A button kept held: this tap lets it go, on the way up.
                Some(Input::Button(name)) if self.held.contains(&name) => {
                    self.held.retain(|h| *h != name);
                    self.last_tap = None;
                    Gesture::Hold
                }
                Some(input) => {
                    self.out.push(press(input, true));
                    match input {
                        // A double-tap on a button that holds keeps it held until the next tap.
                        Input::Button(name)
                            if HOLDS.iter().any(|(h, _)| *h == name)
                                && crate::onscreen_mk3::pin_tap::twice(&mut self.last_tap, name, std::time::Instant::now()) =>
                        {
                            self.held.push(name);
                            Gesture::Idle
                        }
                        _ => {
                            self.last_tap = match input {
                                Input::Button(name) if HOLDS.iter().any(|(h, _)| *h == name) => self.last_tap,
                                _ => None,
                            };
                            Gesture::Hold
                        }
                    }
                }
                // Unreachable from the fixed table: loud in debug, a silent hold in release.
                None => {
                    debug_assert!(false, "control with no decoded press: {:?}", control.id);
                    Gesture::Idle
                }
            },
            Kind::Knob => match jam_layout::input(control) {
                // The press waits for the release: a wheel that turns has been turned, not pushed.
                Some(_) => Gesture::Encoder { last: p, acc: 0.0, sent: 0, ever: false },
                None => {
                    debug_assert!(false, "encoder control with no decoded press: {:?}", control.id);
                    Gesture::Idle
                }
            },
            Kind::Strip => match strip_index(control.id) {
                Some(strip) => {
                    let pos = strip_pos(control.rect, p);
                    self.out.push(Event::Strip { strip: strip as u8, finger: 0, kind: Touch::Down, pos });
                    Gesture::Strip { strip, rect: control.rect, pos }
                }
                None => {
                    debug_assert!(false, "strip control whose id names no TouchID: {:?}", control.id);
                    Gesture::Idle
                }
            },
            _ => {
                debug_assert!(false, "the Jam's table draws no {:?} control: {:?}", control.kind, control.id);
                Gesture::Idle
            }
        };
        self.drags.push(Drag { finger, state });
    }

    /// A held finger moved: the encoder turns past the dead zone, and the strip follows the
    /// finger with one `Touch` per move (the scripts read every one, including an in-place
    /// one). Anything else, and any unknown finger, is silent.
    pub fn pointer_move(&mut self, finger: usize, p: egui::Pos2) {
        let (drags, out) = (&mut self.drags, &mut self.out);
        let Some(drag) = drags.iter_mut().find(|d| d.finger == finger) else { return };
        match &mut drag.state {
            Gesture::Encoder { last, acc, sent, ever } => {
                // Right and up both turn clockwise; the remainder stays in the accumulator.
                let drag = (p.x - last.x) - (p.y - last.y);
                *acc += drag;
                *last = p;
                let clicks = turn_clicks(*acc) - *sent;
                if clicks != 0 {
                    *sent += clicks;
                    *ever = true;
                    push_turn(out, clicks);
                }
                // The light's phase and speed come from the drag itself, per move: the wheel turns
                // as fast as the hand does, exactly as a knob does on the MK3.
                self.turning = moved(self.turning, drag, *sent != 0, std::time::Instant::now());
            }
            Gesture::Strip { strip, rect, pos } => {
                *pos = strip_pos(*rect, p);
                out.push(Event::Strip { strip: *strip as u8, finger: 0, kind: Touch::Move, pos: *pos });
            }
            Gesture::Hold | Gesture::Idle => {}
        }
    }

    /// A finger lifted: the held control's release queues (`Button(name, false)` or
    /// `Touch(.., released)`), and the finger is forgotten. An unknown finger is silent.
    pub fn pointer_up(&mut self, finger: usize) {
        self.release_drag(finger);
    }

    /// Hold or release the controller's SHIFT from somewhere that is not its surface — the
    /// keyboard's own SHIFT, while the pointer is over the panel. The same event a press sends.
    pub fn set_shift(&mut self, down: bool) {
        self.out.push(Event::Button("SHIFT", down));
    }

    /// Whether button `name` (a wire name) is kept held.
    pub fn is_held(&self, name: &str) -> bool {
        self.held.contains(&name)
    }

    /// Keep button `name` (a wire name) held, or let it go: the side drawer's keys.
    pub fn set_held(&mut self, name: &'static str, on: bool) {
        if on == self.is_held(name) {
            return;
        }
        if on {
            self.held.push(name);
        } else {
            self.held.retain(|h| *h != name);
        }
        self.last_tap = None;
        self.out.push(Event::Button(name, on));
    }

    /// A mouse-wheel tick over the panel: the encoder's own turn, in the hardware's own reports.
    pub fn wheel(&mut self, clicks: i32) {
        push_turn(&mut self.out, clicks);
        // A mouse-wheel tick is the same turn the drag reports: the same pixels of travel, so the
        // light moves the same way for the same gesture.
        let drag = clicks as f32 * PIXELS_PER_CLICK;
        self.turning = moved(self.turning, drag, true, std::time::Instant::now());
    }

    /// The wheel's last turn, for the painter to show while it is fresh.
    pub(crate) fn turning(&self) -> Option<Turn> {
        self.turning
    }

    /// What the wire may show: the encoder's turn while it is showing, with the age the page
    /// fades by — the same 320 ms clock as the MK3's rims, so a stale light never animates.
    pub(crate) fn fresh_turns(&self, now: std::time::Instant) -> Vec<crate::TurnWire> {
        let Some(turn) = self.turning else { return Vec::new() };
        let age = now.saturating_duration_since(turn.at);
        if age >= crate::onscreen_mk3::TURN_SHOW {
            return Vec::new();
        }
        vec![crate::TurnWire { id: "BUTTON_WHEEL", dir: turn.dir, phase: turn.phase, speed: turn.speed, age_ms: age.as_millis() as u64 }]
    }

    /// Drain and return the queued events; nothing else drains the queue.
    pub fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.out)
    }

    /// Let go of everything held, in a deterministic order: buttons and the encoder in press
    /// order, then strips by `TouchID`. A panel that is closed, or a client that disconnects,
    /// must never leave a script holding a button or a strip mid-touch.
    pub fn release_all(&mut self) {
        let drags = std::mem::take(&mut self.drags);
        let mut strips: Vec<(usize, f64)> = Vec::new();
        for drag in drags {
            match drag.state {
                Gesture::Strip { strip, pos, .. } => strips.push((strip, pos)),
                state => {
                    let control = self.down.get(&drag.finger).copied();
                    self.emit_release(state, control);
                }
            }
        }
        strips.sort_by_key(|&(strip, _)| strip);
        for (strip, pos) in strips {
            self.out.push(Event::Strip { strip: strip as u8, finger: 0, kind: Touch::Up, pos });
        }
        for name in std::mem::take(&mut self.held) {
            self.out.push(Event::Button(name, false));
        }
        self.down.clear();
    }

    /// Release one finger's gesture, emitting what `pointer_up` emits for it, then forget the
    /// finger. A re-down calls this before starting the new gesture. An unknown finger only
    /// clears the record.
    fn release_drag(&mut self, finger: usize) {
        let Some(at) = self.drags.iter().position(|d| d.finger == finger) else {
            self.down.remove(&finger);
            return;
        };
        let drag = self.drags.remove(at);
        let control = self.down.remove(&finger);
        self.emit_release(drag.state, control);
    }

    /// Queue one gesture's release. The encoder releases the press it began with; knobs and
    /// strips hold nothing else downstream.
    fn emit_release(&mut self, state: Gesture, control: Option<&'static Control>) {
        match state {
            Gesture::Hold => {
                if let Some(control) = control
                    && let Some(input) = jam_layout::input(control)
                {
                    self.out.push(press(input, false));
                }
            }
            // The encoder's push is decided here, on the way up, and only for a gesture that never
            // turned: a wheel that turned has been turned, not clicked, and claiming the press on
            // the way down would swallow every turn that starts with a few pixels of wobble.
            Gesture::Encoder { ever, .. } => {
                if !ever
                    && let Some(control) = control
                    && let Some(input) = jam_layout::input(control)
                {
                    self.out.push(press(input, true));
                    self.out.push(press(input, false));
                }
            }
            Gesture::Strip { strip, pos, .. } => {
                self.out.push(Event::Strip { strip: strip as u8, finger: 0, kind: Touch::Up, pos });
            }
            Gesture::Idle => {}
        }
    }

    /// Every strip a finger is on, with the finger: the panel holds one touch per strip, so a
    /// second finger landing on the same strip starts no gesture.
    fn strips_held(&self) -> impl Iterator<Item = (usize, usize)> + '_ {
        self.drags.iter().filter_map(|d| match d.state {
            Gesture::Strip { strip, .. } => Some((strip, d.finger)),
            _ => None,
        })
    }
}

/// The on-screen Jam: the window-free [`Panel`] and the frame it last drew. The panel's
/// The on-screen Jam: the window-free [`Panel`] and the frame it last drew. The panel's
/// pointer contact drains back as [`deckard_jam::Event`]s — the device's own, byte for byte the
/// events its hardware decoder emits — so the app feeds both through one dispatch and no script
/// can tell them apart. The painter draws the retained frame and forwards contact to the panel;
/// this core stays window-free.
#[derive(Default)]
pub struct Host {
    /// Pointer contact in, [`deckard_jam::Event`]s out.
    pub(crate) panel: Panel,
    /// The lights the last frame showed: what the scripts asked for, retained until the next
    /// frame. `None` before the first frame, when nothing is lit and nothing is drawn.
    pub(crate) leds: Option<deckard_jam::deckard::leds::Leds>,
    /// Whether the panel is shown at all (docked or not): the user's choice, persisted in the
    /// settings. A closed host still keeps the frames it is shown.
    pub(crate) open: bool,
    /// Touch contacts by `TouchId`: the finger each live touch drives, so two fingers hold two
    /// strips. The painter owns the mapping (it sees the touch events); [`Panel`] only ever
    /// sees per-finger contact, whatever its source.
    pub(crate) touches: HashMap<u64, usize>,
    /// Whether a pointer button is held on the surface this frame: the painter reads it to tell a
    /// press from a drag from a release (see [`crate::onscreen_jam_paint::contact_step`]).
    pub(crate) pointer_down: bool,
    /// Whether the keyboard's SHIFT is currently standing in for the controller's: the state we last
    /// sent, so only a change reaches the scripts.
    pub(crate) key_shift: bool,
    /// The last report from the panel's own window, written by the viewport closure and taken by
    /// the app on the next frame: closing and geometry both persist.
    pub(crate) outcome: Option<ViewportOutcome>,
    /// Whether the panel is drawn in its own window (rather than docked in the app's): the one case
    /// where it sizes that window itself, from a drag in its edge band.
    pub(crate) own_window: bool,
    /// Where the surface was drawn last frame, and at what scale. The painter's own numbers, so a
    /// test can aim at the picture it would see rather than at arithmetic done twice — and so a
    /// mismatch between the drawing and the hit boxes can be measured instead of argued about.
    pub(crate) drawn: Option<(egui::Rect, f32)>,
    /// Whether the side drawer of held keys is pulled out (see [`crate::onscreen_mk3::drawer`]).
    pub(crate) drawer: bool,
}

impl crate::onscreen_mk3::drawer::Held for Panel {
    fn is_held(&self, id: &str) -> bool {
        Panel::is_held(self, id)
    }
    fn set_held(&mut self, id: &'static str, on: bool) {
        Panel::set_held(self, id, on);
    }
}

/// What the panel's own window reports back each frame: whether the user closed it, and the
/// window's geometry, so the app remembers both across restarts. `None` geometry is unknown
/// (Wayland never reports the position); fullscreen reports nothing, so a fullscreened window
/// never persists its fullscreen size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportOutcome {
    /// The user clicked the window's close button: hiding it is the app's job.
    pub close_requested: bool,
    /// A place the user moved the window to, worth remembering.
    pub moved_to: Option<[f32; 2]>,
}

/// The viewport id the panel's own window answers to: one name for the deferred viewport below and
/// for a repaint request aimed at it, so the two cannot drift apart.
pub fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("deckard-jam-panel")
}

/// Ask for the frame the panel is holding to be painted, in whichever presentation it shows in.
///
/// egui repaints only the viewport a request names ([`egui::Context::request_repaint_of`], and
/// eframe turns one request into one window's redraw), so one call cannot cover both: the docked
/// panel lives in the root viewport, and the panel's own window is a viewport of its own. A frame
/// the device drives arrives with the reader thread's request for the root (`jam_io`), which the
/// windowed panel never sees — its glass would keep the frame it had before the press — so the
/// app names both here rather than leaving the window to the root's luck.
pub fn request_repaint(ctx: &egui::Context) {
    ctx.request_repaint();
    ctx.request_repaint_of(viewport_id());
}

impl Host {
    /// The panel's own window: a deferred viewport titled DECKARD Jam, sized and placed from the
    /// remembered geometry, drawing the same surface as the docked panel through [`Host::ui`].
    /// Deferred, as the viewport docs recommend, and therefore `'static`: the host arrives behind
    /// an `Arc<Mutex<>>` because the closure cannot borrow it (the MK3's host, the same shape).
    /// The painter owns the surface; this only says which window it is drawn in.
    pub fn viewport(host: &std::sync::Arc<std::sync::Mutex<Host>>, ctx: &egui::Context, pos: Option<[f32; 2]>) -> Option<ViewportOutcome> {
        let shared = std::sync::Arc::clone(host);
        let id = viewport_id();
        // The window's size is the panel's own on the frame it is created, and the panel's *ratio* every
        // frame after it: a window wider or taller than the surface is empty moulding the hardware does
        // not have, and the surface is a picture of a controller. The ratio is restored when a resize
        // comes to rest rather than forced every frame, which is what a resize command per frame was:
        // the flicker while these windows were being dragged.
        let surface = surface_size();
        let (at, moved_to) = crate::jam_window::place_window(ctx, id, pos);
        // `resizable(false)` is the point, not a restriction: the window manager must not be the thing
        // that decides this window's size. The panel resizes itself from its edge band, at its own
        // ratio, which is the only arrangement that works the same on macOS, Windows and Linux — and
        // the only one that can be right on Wayland, where a client cannot constrain its window at all.
        let mut builder = egui::ViewportBuilder::default().with_title("DECKARD Jam").with_resizable(false);
        // The window's own size is the panel's when it is created…
        // ...and it is not the window manager's to shape: the panel sizes its own window from a drag in
        // its edge band, and only ever names the panel's shape. No snap, no correction, no race — and
        // the same code on every platform, because no platform is asked to enforce anything.
        // Opens whole and small enough for a laptop: the MK3's natural 1518 x 1382 is taller than any
        // laptop panel, and a window that opens with its bottom row off the screen is a window the user
        // resizes before they can use it.
        let fresh = ctx.input_for(id, |i| i.viewport().inner_rect.is_none());
        if fresh {
            let monitor = ctx.input_for(egui::ViewportId::ROOT, |i| i.viewport().monitor_size);
            let size = crate::jam_window::default_window_size(surface, monitor);
            builder = builder.with_inner_size(size);
        }
        if let Some([x, y]) = at {
            builder = builder.with_position([x, y]);
        }
        ctx.show_viewport_deferred(id, builder, move |ui, _class| {
            // A poisoned lock recovers onto the data it holds: the window must keep painting and
            // reporting instead of going dark silently.
            let mut host = shared.lock().unwrap_or_else(|e| e.into_inner());
            host.window_ui(ui);
            let close_requested = ui.ctx().input_for(id, |i| i.viewport().close_requested());
            host.outcome = Some(ViewportOutcome { close_requested, moved_to });
        });
        host.lock().unwrap_or_else(|e| e.into_inner()).outcome.take()
    }

    /// Draw one frame in the panel's own window: the one presentation where it sizes its own window,
    /// from a drag in its corner patch. Docked it does not, and the flag does not outlive the frame —
    /// a panel that was in a window and is later docked must not try to resize the app's.
    pub fn window_ui(&mut self, ui: &mut egui::Ui) {
        self.own_window = true;
        self.ui(ui);
        self.own_window = false;
    }

    /// Retain this frame's lights: the panel draws them until the next frame replaces them.
    pub fn show(&mut self, leds: &deckard_jam::deckard::leds::Leds) {
        self.leds = Some(leds.clone());
    }

    /// The panel's queued pointer events; nothing else drains the queue.
    pub fn events(&mut self) -> Vec<Event> {
        self.panel.take()
    }

    /// The lights the panel is drawing, if it has a frame yet.
    pub fn frame(&self) -> Option<&deckard_jam::deckard::leds::Leds> {
        self.leds.as_ref()
    }

    /// One frame's touch contacts, each driving its own finger: a `Start` inside the presented
    /// surface takes the lowest free finger, `Move` follows it, `End` and `Cancel` release it. A
    /// `Start` outside the surface is not a finger — the panel would ignore it anyway, and the
    /// slot must stay free for a finger that lands inside.
    pub(crate) fn forward_touches(&mut self, rect: egui::Rect, scale: f32, contacts: &[(egui::TouchId, egui::TouchPhase, egui::Pos2)]) {
        for &(id, phase, pos) in contacts {
            let at = crate::onscreen_jam_paint::table_point(rect, scale, pos);
            match phase {
                egui::TouchPhase::Start => {
                    if !rect.contains(pos) {
                        continue;
                    }
                    if let Some(&finger) = self.touches.get(&id.0) {
                        self.panel.pointer_down(finger, at);
                        continue;
                    }
                    let mut finger = 0;
                    while self.touches.values().any(|&f| f == finger) {
                        finger += 1;
                    }
                    self.touches.insert(id.0, finger);
                    self.panel.pointer_down(finger, at);
                }
                egui::TouchPhase::Move => {
                    if let Some(&finger) = self.touches.get(&id.0) {
                        self.panel.pointer_move(finger, at);
                    }
                }
                egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                    if let Some(finger) = self.touches.remove(&id.0) {
                        self.panel.pointer_up(finger);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The middle of the named control: every gesture below starts from a known control.
    fn center(id: &str) -> egui::Pos2 {
        jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect.center()
    }
    /// Every button bit the decoder's table has: report 0x01's bytes 2..17.
    const BITS: usize = 15 * 8;
    /// The middle of a strip's hardware range: the decoder quantises a finger to 1023 steps and
    /// the panel reports the pointer's own fraction, so a strip's position agrees to within one
    /// step and not exactly.
    const STRIP_STEP: f64 = 1.0 / 1023.0;
    /// The raw position a press in the middle of a strip carries, 512 of 1023.
    const STRIP_MIDDLE: u16 = 512;

    /// The panel's id for a control the decoder reports, read off the decoder's own name: a matrix
    /// cell is its column and its row, and a button is its `NI.HW` constant — which is its wire
    /// name except for the eight whose two vocabularies differ at all. This is the claim under
    /// test, written from the decoder's side so that a name the panel derives for itself cannot
    /// agree with itself.
    fn layout_id(control: deckard_jam::map::Control) -> Option<String> {
        use deckard_jam::map::Control;
        match control {
            Control::Pad(column, row) => Some(format!("BUTTON_{}{}", char::from(b'A' + column), row + 1)),
            Control::Button(name) => Some(format!(
                "BUTTON_{}",
                match name {
                    "UP" => "DPAD_UP",
                    "DOWN" => "DPAD_DOWN",
                    "LEFT" => "DPAD_LEFT",
                    "RIGHT" => "DPAD_RIGHT",
                    "ENCODER" => "WHEEL",
                    "NOTE_REPEAT" => "ARP_REPEAT",
                    "REC" => "RECORD",
                    "PAGE_LEFT" => "ARROW_LEFT",
                    "PAGE_RIGHT" => "ARROW_RIGHT",
                    other => other,
                }
            )),
            Control::Nothing => None,
        }
    }

    /// The bit the decoder reports `id` on: its own table says which control that bit is, so the
    /// expectation is built from the decoder and never from the panel.
    fn bit(id: &str) -> usize {
        (0..BITS)
            .find(|&n| layout_id(deckard_jam::map::control(n)).as_deref() == Some(id))
            .unwrap_or_else(|| panic!("{id} is a control the Jam reports"))
    }

    /// One input report with the control's own bit (or strip) turned on, or all off.
    fn report(id: &str, down: bool) -> Vec<u8> {
        if let Some(strip) = strip_index(id) {
            let mut r = vec![0u8; 49];
            r[0] = 0x02;
            let at = 1 + strip * 6 + 2;
            let raw: u16 = if down { STRIP_MIDDLE } else { 0 };
            r[at..at + 2].copy_from_slice(&raw.to_le_bytes());
            return r;
        }
        let bit = bit(id);
        let mut r = vec![0u8; 17];
        r[0] = 0x01;
        if down {
            r[2 + bit / 8] |= 1 << (bit % 8);
        }
        r
    }

    /// The event the hardware's decoder makes of a press (or a release) on `id`. The decoder
    /// reports changes, so the state before the event is the other one: a press follows the
    /// released state, a release follows the press.
    fn decoded(id: &str, down: bool) -> Event {
        let mut decoder = deckard_jam::Decoder::default();
        let mut out = Vec::new();
        decoder.decode(&report(id, !down), &mut out);
        out.clear();
        decoder.decode(&report(id, down), &mut out);
        assert_eq!(out.len(), 1, "{id}: one event per report: {out:?}");
        out.pop().expect("one event")
    }

    /// The panel's event is the decoder's: exactly, except a strip's position, which the hardware
    /// quantises and the pointer does not.
    fn assert_same(got: &[Event], want: Event, id: &str) {
        let [pressed] = got else { panic!("{id}: one event, got {got:?}") };
        match (*pressed, want) {
            (Event::Strip { strip, finger, kind, pos }, Event::Strip { strip: ws, finger: wf, kind: wk, pos: wp }) => {
                assert_eq!((strip, finger, kind), (ws, wf, wk), "{id}: the strip, its finger and what it did");
                assert!((pos - wp).abs() <= STRIP_STEP, "{id}: position {pos} is the decoder's {wp} to one hardware step");
            }
            (got, want) => assert_eq!(got, want, "{id} is the decoder's own event"),
        }
    }

    /// The touch events in a queue, as `(strip, what the finger did, position)`.
    fn touches(events: &[Event]) -> Vec<(u8, Touch, f64)> {
        events
            .iter()
            .filter_map(|e| match *e {
                Event::Strip { strip, kind, pos, .. } => Some((strip, kind, pos)),
                _ => None,
            })
            .collect()
    }

    /// Two touch lists agree: the strip and what the finger did exactly, the position to a rounding
    /// step of the table's own `f32` coordinates.
    fn assert_touches(events: &[Event], expected: &[(u8, Touch, f64)]) {
        let got = touches(events);
        assert_eq!(got.len(), expected.len(), "one touch per finger: {got:?}");
        for (got, want) in got.iter().zip(expected) {
            assert_eq!((got.0, got.1), (want.0, want.1), "strip and what the finger did: {got:?} against {want:?}");
            assert!((got.2 - want.2).abs() < 1e-6, "position {} is {}: {got:?}", got.2, want.2);
        }
    }

    /// Every drawn control presses as the hardware's own decoder reports it: the expectation is
    /// one HID report decoded by the device's own `Decoder`, the actual is a press at that
    /// control's centre, and neither side reads the other's table. One stream is the whole point of
    /// the panel — a virtual press is indistinguishable from a device's downstream.
    #[test]
    fn every_drawn_control_presses_as_the_decoder_reports_it() {
        let mut checked = 0;
        for control in jam_layout::controls() {
            if control.kind == Kind::Knob {
                // The one control whose press is decided on release: a wheel that turned has been
                // turned, not clicked, so the press and its release both land on the way up.
                let mut panel = Panel::default();
                panel.pointer_down(0, control.rect.center());
                assert_eq!(panel.take(), Vec::new(), "{}: the press waits for the release", control.id);
                panel.pointer_up(0);
                assert_eq!(
                    panel.take(),
                    vec![Event::Button("ENCODER", true), Event::Button("ENCODER", false)],
                    "{}: the click, both halves, on release",
                    control.id
                );
                checked += 1;
                continue;
            }
            let (down, up) = (decoded(control.id, true), decoded(control.id, false));
            let mut panel = Panel::default();
            panel.pointer_down(0, control.rect.center());
            assert_same(&panel.take(), down, control.id);
            panel.pointer_up(0);
            assert_same(&panel.take(), up, control.id);
            checked += 1;
        }
        assert_eq!(checked, jam_layout::controls().len(), "every control, the strips included");
        // And the decoder's side is covered too: the controls no drawn control answers are exactly
        // the ones the panel cannot show, so a name this table dropped would fail here rather than
        // disappear from the stream.
        let orphans: Vec<&str> = (0..BITS)
            .filter_map(|n| match deckard_jam::map::control(n) {
                deckard_jam::map::Control::Button(name) => Some(name),
                _ => None,
            })
            .filter(|name| layout_id(deckard_jam::map::Control::Button(name)).and_then(|id| jam_layout::control(&id)).is_none())
            .collect();
        assert_eq!(orphans, ["ENCODER_TOUCH", "FOOT_TIP", "FOOT_RING"], "the only controls the panel does not draw");
    }

    /// The other half of the claim: an event the panel queues names the control it was pressed on,
    /// which is what the app's dispatch and the LED follow read back.
    #[test]
    fn every_press_names_the_control_it_came_from() {
        let mut checked = 0;
        for control in jam_layout::controls().iter().filter(|c| c.kind != Kind::Strip) {
            let mut panel = Panel::default();
            panel.pointer_down(0, control.rect.center());
            let mut events = panel.take();
            if events.is_empty() {
                // The encoder decides on release (a turn is not a press), so its click is collected
                // there: the press first, then its release.
                panel.pointer_up(0);
                events = panel.take();
            }
            let event = events.first().unwrap_or_else(|| panic!("{} queues one press: {events:?}", control.id));
            let (named, down) = match *event {
                Event::Button(name, down) => (Input::Button(name), down),
                Event::Pad { column, row, down } => (Input::Pad { column, row }, down),
                other => panic!("{} is not a press: {other:?}", control.id),
            };
            assert!(down, "{} reports pressed", control.id);
            assert_eq!(jam_layout::pressed(named).map(|c| c.id), Some(control.id), "{} names itself back", control.id);
            checked += 1;
        }
        assert_eq!(checked, 116, "every button, every matrix cell and the encoder");
    }

    #[test]
    fn a_button_holds_until_it_is_released() {
        let mut panel = Panel::default();
        let at = center("BUTTON_PLAY");
        panel.pointer_down(0, at);
        assert_eq!(panel.take(), vec![Event::Button("PLAY", true)]);
        // A drag across the panel keeps the down control, and a button reports no movement.
        panel.pointer_move(0, center("BUTTON_A1"));
        assert_eq!(panel.take(), Vec::new(), "a button reports nothing between down and up");
        panel.pointer_up(0);
        assert_eq!(panel.take(), vec![Event::Button("PLAY", false)], "the release names the control it started on");
        panel.pointer_up(0);
        assert_eq!(panel.take(), Vec::new(), "a second lift is silent");
    }

    #[test]
    fn the_encoder_presses_and_turns() {
        let mut panel = Panel::default();
        let at = center("BUTTON_WHEEL");
        panel.pointer_down(0, at);
        assert_eq!(panel.take(), Vec::new(), "the press waits for the release: this might still be a turn");
        // 1 px is inside the dead zone; 11 px is past it, and up turns clockwise.
        panel.pointer_move(0, at + egui::vec2(0.0, -1.0));
        assert_eq!(panel.take(), Vec::new(), "1 px turns nothing");
        panel.pointer_move(0, at + egui::vec2(0.0, -11.0));
        assert_eq!(panel.take(), vec![Event::Encoder(1)], "past the threshold: one clockwise click");
        panel.pointer_move(0, at + egui::vec2(0.0, 11.0));
        assert_eq!(panel.take(), vec![Event::Encoder(-2)], "the return drag clicks back twice");
        panel.pointer_up(0);
        assert_eq!(panel.take(), Vec::new(), "a gesture that turned is a turn, not a click");

        // A press that never turns is a click — and it lands on the release, whole.
        panel.pointer_down(0, at);
        panel.pointer_move(0, at + egui::vec2(0.0, -2.0));
        assert_eq!(panel.take(), Vec::new(), "2 px of wobble is not a turn");
        panel.pointer_up(0);
        assert_eq!(
            panel.take(),
            vec![Event::Button("ENCODER", true), Event::Button("ENCODER", false)],
            "the click, both halves, on release"
        );
    }

    #[test]
    fn a_wide_turn_is_split_into_the_reports_the_device_sends() {
        // One report carries at most -8..=+7 clicks, so a drag wider than that is several
        // reports: no single event can claim a turn the hardware could not have produced.
        let mut panel = Panel::default();
        panel.pointer_down(0, center("BUTTON_WHEEL"));
        panel.take();
        panel.pointer_move(0, center("BUTTON_WHEEL") + egui::vec2(0.0, -1000.0));
        let events = panel.take();
        // 1000 px of drag past the dead zone is 165 clicks at six pixels each (`(1000 - 5) / 6`).
        let mut expected = vec![Event::Encoder(CLICKS_PER_REPORT_MAX); 23];
        expected.push(Event::Encoder(4));
        assert_eq!(events, expected, "23 full reports and the remainder: 165 clicks in all");
        for event in &events {
            let Event::Encoder(clicks) = event else { panic!("a turn is an Encoder") };
            assert!((-8..=7).contains(clicks), "every report is inside the device's own range: {clicks}");
        }
        // The mouse wheel over the panel is the same turn, split the same way.
        panel.wheel(-20);
        assert_eq!(panel.take(), vec![Event::Encoder(-8), Event::Encoder(-8), Event::Encoder(-4)]);
        panel.wheel(0);
        assert_eq!(panel.take(), Vec::new(), "zero clicks are silent");
    }

    /// SHIFT from the keyboard is the Jam's own SHIFT, as a press names it.
    #[test]
    fn the_panels_shift_is_its_own_button() {
        let mut panel = Panel::default();
        panel.set_shift(true);
        assert_eq!(panel.take(), vec![Event::Button("SHIFT", true)]);
        panel.set_shift(false);
        assert_eq!(panel.take(), vec![Event::Button("SHIFT", false)]);
    }

    /// The wheel shows its turn the way an MK3 knob does — same state, same painter — so a drag on it
    /// lights a travelling light round its rim, and the direction is the hand's.
    #[test]
    fn the_wheel_shows_its_turn() {
        let mut panel = Panel::default();
        assert!(panel.turning().is_none(), "a wheel at rest shows nothing");
        let grip = center("BUTTON_WHEEL");
        panel.pointer_down(0, grip);
        panel.pointer_move(0, grip + egui::vec2(0.0, -14.0));
        assert!(!panel.take().is_empty(), "the drag turned the wheel");
        let turn = panel.turning().expect("the wheel shows its turn");
        assert!(turn.phase != 0.0, "the light has travelled: {}", turn.phase);
        assert!(turn.dir > 0, "an upward drag turns it clockwise");
        // The mouse wheel over the panel is the same gesture, and moves the same light.
        let before = turn.phase;
        panel.wheel(3);
        let after = panel.turning().expect("still turning").phase;
        assert!(after > before, "a wheel tick advances the light the drag's way: {after} against {before}");
    }

    /// The wire carries what is showing: the encoder's turn with its age while fresh, nothing
    /// once it rests past the fade and nothing when it never turned — so the page paints the
    /// rim from the same gesture the painter shows, and a stale light never animates.
    #[test]
    fn fresh_turns_carry_the_wheels_turn_while_it_shows() {
        use std::time::{Duration, Instant};
        let mut panel = Panel::default();
        let now = Instant::now();
        assert!(panel.fresh_turns(now).is_empty(), "a wheel at rest shows nothing");
        let grip = center("BUTTON_WHEEL");
        panel.pointer_down(0, grip);
        panel.pointer_move(0, grip + egui::vec2(0.0, -14.0));
        let showing = panel.fresh_turns(Instant::now());
        assert_eq!(showing.len(), 1, "one encoder, one turn");
        assert_eq!(showing[0].id, "BUTTON_WHEEL", "the wire names the encoder");
        assert!(showing[0].age_ms < 320, "the snapshot carries the age: {} ms", showing[0].age_ms);
        assert!(panel.fresh_turns(now + Duration::from_millis(400)).is_empty(), "rested past the fade, the wire goes quiet");
    }

    #[test]
    fn a_strip_touch_is_its_touch_id_and_position() {
        let letters = ["a", "b", "c", "d", "e", "f", "g", "h"];
        for (touch_id, letter) in letters.iter().enumerate() {
            let id = format!("strip_{letter}");
            let strip = jam_layout::control(&id).unwrap_or_else(|| panic!("{id} is in the table"));
            // A strip is a column, so a finger's place is how far *up* it: a quarter up is 0.25,
            // three quarters is 0.75 (the scripts count a strip's LEDs from the bottom).
            let up = |frac: f32| egui::pos2(strip.rect.center().x, strip.rect.max.y - strip.rect.height() * frac);
            let mut panel = Panel::default();
            panel.pointer_down(0, up(0.25));
            assert_touches(&panel.take(), &[(touch_id as u8, Touch::Down, 0.25)]);
            panel.pointer_move(0, up(0.75));
            assert_touches(&panel.take(), &[(touch_id as u8, Touch::Move, 0.75)]);
            panel.pointer_up(0);
            assert_touches(&panel.take(), &[(touch_id as u8, Touch::Up, 0.75)]);
        }
    }

    /// The strip's position is a finger's place *up* it, and the strip is a column: a drag across it
    /// must not move the position at all. Reading the horizontal fraction, as this did, made a
    /// vertical drag report the same number every time — a strip that answered only a sideways
    /// twitch, and a tap that landed wherever the pointer crossed its 30 px width.
    #[test]
    fn a_strip_reads_a_finger_up_it_not_across_it() {
        let strip = jam_layout::control("strip_d").expect("strip D").rect;
        let at = |up: f32| egui::pos2(strip.center().x, strip.max.y - strip.height() * up);
        let mut panel = Panel::default();
        panel.pointer_down(0, at(0.25));
        assert_touches(&panel.take(), &[(3, Touch::Down, 0.25)]);
        // Across the column: same height, so the same position — within the table's f32 coordinates.
        panel.pointer_move(0, egui::pos2(strip.min.x + 2.0, at(0.25).y));
        assert_touches(&panel.take(), &[(3, Touch::Move, 0.25)]);
        // Up it: the position follows the finger.
        panel.pointer_move(0, at(0.8));
        assert_touches(&panel.take(), &[(3, Touch::Move, 0.8)]);
    }

    #[test]
    fn two_fingers_hold_two_strips_and_one_strip_holds_one() {
        let mut panel = Panel::default();
        panel.pointer_down(0, center("strip_a"));
        panel.pointer_down(1, center("strip_c"));
        assert!(
            matches!(panel.take().as_slice(), [Event::Strip { strip: 0, .. }, Event::Strip { strip: 2, .. }]),
            "each finger takes its own strip"
        );
        // A second finger on strip A is no finger: one strip is one touch surface, and a
        // second touch on the same TouchID would read downstream as one finger teleporting.
        panel.pointer_down(2, center("strip_a"));
        assert_eq!(panel.take(), Vec::new(), "a strip another finger holds starts nothing");
        // Up to three quarters of the way, by the strip's own height.
        let strip_c = jam_layout::control("strip_c").expect("strip C").rect;
        panel.pointer_move(1, egui::pos2(strip_c.center().x, strip_c.max.y - strip_c.height() * 0.75));
        assert!(
            matches!(panel.take().as_slice(), [Event::Strip { strip: 2, kind: Touch::Move, .. }]),
            "the held finger still tracks its own strip"
        );
        panel.release_all();
        panel.release_all();
        // Each strip lifts where its finger left it: A never moved, C went to three quarters.
        assert_touches(&panel.take(), &[(0, Touch::Up, 0.5), (2, Touch::Up, 0.75)]);
    }

    #[test]
    fn release_all_lifts_everything_held_in_a_fixed_order() {
        let mut panel = Panel::default();
        panel.pointer_down(0, center("BUTTON_PLAY"));
        panel.pointer_down(1, center("strip_f"));
        panel.pointer_down(2, center("BUTTON_WHEEL"));
        panel.pointer_down(3, center("BUTTON_A1"));
        panel.pointer_down(4, center("strip_b"));
        panel.take();
        panel.release_all();
        let events = panel.take();
        let released: Vec<Event> = events.iter().filter(|e| matches!(e, Event::Button(..) | Event::Pad { .. })).cloned().collect();
        assert_eq!(
            released,
            vec![
                Event::Button("PLAY", false),
                // The encoder never turned, so letting go is its click: both halves.
                Event::Button("ENCODER", true),
                Event::Button("ENCODER", false),
                Event::Pad { column: 0, row: 0, down: false },
            ],
            "the buttons, in press order"
        );
        assert_touches(&events, &[(1, Touch::Up, 0.5), (5, Touch::Up, 0.5)]);
        // Nothing is left held: a second call, and any late move, is silent.
        panel.release_all();
        panel.pointer_move(0, center("strip_b"));
        panel.pointer_up(0);
        assert_eq!(panel.take(), Vec::new());
    }

    #[test]
    fn a_re_down_releases_the_old_gesture() {
        let mut panel = Panel::default();
        panel.pointer_down(0, center("BUTTON_SONG"));
        panel.pointer_down(0, center("BUTTON_TEMPO"));
        assert_eq!(
            panel.take(),
            vec![Event::Button("SONG", true), Event::Button("SONG", false), Event::Button("TEMPO", true)],
            "the unpaired re-down releases what the finger held, then presses the new control"
        );
        panel.pointer_up(0);
        assert_eq!(panel.take(), vec![Event::Button("TEMPO", false)]);
    }

    #[test]
    fn a_point_on_no_control_presses_nothing() {
        let mut panel = Panel::default();
        // The panel's outer margin is no control's.
        panel.pointer_down(0, egui::pos2(jam_layout::WIDTH - 2.0, 2.0));
        assert_eq!(panel.take(), Vec::new(), "the margin is nothing to press");
        panel.pointer_move(0, center("BUTTON_PLAY"));
        panel.pointer_up(0);
        assert_eq!(panel.take(), Vec::new(), "a finger that never landed stays silent");
        // A point between two buttons is nothing either.
        let a = jam_layout::control("BUTTON_SONG").expect("song").rect;
        let b = jam_layout::control("BUTTON_STEP").expect("step").rect;
        assert!(jam_layout::at(egui::pos2(a.center().x, (a.max.y + b.min.y) / 2.0)).is_none(), "the gap between two buttons hits nothing");
        panel.pointer_down(0, egui::pos2(a.center().x, (a.max.y + b.min.y) / 2.0));
        assert_eq!(panel.take(), Vec::new());
    }

    #[test]
    fn the_host_retains_the_frame_and_hands_events_back() {
        use deckard_jam::deckard::leds::{Leds, palette};
        let mut host = Host::default();
        assert!(host.frame().is_none(), "no frame before the first show");
        let mut leds = Leds::default();
        assert!(leds.set("play", 0x7f));
        host.show(&leds);
        assert_eq!(host.frame().and_then(|l| l.get("play")), Some(0x7f), "the frame is what the panel draws");
        host.panel.pointer_down(0, center("BUTTON_PLAY"));
        assert_eq!(host.events(), vec![Event::Button("PLAY", true)], "the painter's contact drains back as the device's events");
        assert_eq!(host.events(), Vec::new(), "and the queue is drained");
        // A later frame replaces the lights, and the last one is retained.
        let mut next = Leds::default();
        assert!(next.set("matrix_3_5", palette(6, 3)));
        host.show(&next);
        assert_eq!(host.frame().and_then(|l| l.get("play")), Some(0), "the replaced frame is gone");
        assert_eq!(host.frame().and_then(|l| l.get("matrix_3_5")), Some(palette(6, 3)));
    }

    #[test]
    fn two_touch_fingers_hold_two_strips() {
        let mut host = Host::default();
        let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), surface_size());
        let scale = 1.0;
        let drawn = |id: &str| {
            let at = jam_layout::control(id).expect("in the table").rect.center();
            rect.min + egui::vec2(at.x * scale, at.y * scale)
        };
        host.forward_touches(
            rect,
            scale,
            &[(egui::TouchId(7), egui::TouchPhase::Start, drawn("strip_b")), (egui::TouchId(9), egui::TouchPhase::Start, drawn("strip_g"))],
        );
        assert!(
            matches!(host.events().as_slice(), [Event::Strip { strip: 1, .. }, Event::Strip { strip: 6, .. }]),
            "two fingers, two strips, in the order they landed"
        );
        host.forward_touches(rect, scale, &[(egui::TouchId(9), egui::TouchPhase::End, drawn("strip_g"))]);
        assert!(
            matches!(host.events().as_slice(), [Event::Strip { strip: 6, kind: Touch::Up, .. }]),
            "the finger that lifted releases its own strip"
        );
        // A start outside the surface is not a finger: it takes no slot and presses nothing.
        host.forward_touches(rect, scale, &[(egui::TouchId(11), egui::TouchPhase::Start, egui::pos2(-40.0, -40.0))]);
        assert!(host.events().is_empty(), "outside the surface is no finger");
        assert_eq!(host.touches.len(), 1, "and the slot stays free");
    }
}
