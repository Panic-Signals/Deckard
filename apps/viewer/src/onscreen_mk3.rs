//! The on-screen MK3's core: pointer contact in, [`deckard_mk3::Event`]s out, no window.
//!
//! `Panel` turns pointer contact into the same events the MK3's drivers emit, so every consumer
//! downstream (`App::mk3_events`, `Pads`, the scripts) reads the panel and the hardware alike.
//! It holds no painting and no egui context: which finger is where (finger id to control), the
//! per-finger gesture state, and a queue of emitted events. The painter (Task 7) forwards pointer
//! contact; the tests beside this module pin the gestures with no window.
//!
//! Gesture map, per control kind:
//! - pad: down emits `PadOn`, moves inside it emit `PadPressure` from the finger's vertical place
//!   in the pad (top light, bottom full), up emits `PadOff`;
//! - button: down emits `Button(name, true)`, up emits `Button(name, false)`; a double-tap on a
//!   button whose page pins also presses display button 1 while it's held (`pin_tap`);
//! - knob: vertical/horizontal drags turn past a dead zone, emitting `Knob(index, inc)`;
//! - jog: the same drag emits `Wheel` clicks;
//! - strip: down/move/up emit `Touch(slot, 0|1|2, pos)` with the pointer's horizontal place;
//! - screen: held for bookkeeping, emits nothing.
//!
//! Every event names the control the finger landed on, not where it has moved to since.

pub(crate) mod drawer;
pub(crate) mod pin_tap;

use crate::mk3_layout::{self, Control, Kind};
use deckard_mk3::Event;
use eframe::egui;
use std::collections::HashMap;

/// The presented surface's size: the table itself, [`mk3_layout::WIDTH`] by [`mk3_layout::HEIGHT`].
pub fn surface_size() -> egui::Vec2 {
    egui::vec2(mk3_layout::WIDTH, mk3_layout::HEIGHT)
}
/// Velocity a pad press reports when the caller has no pressure: full enough to sound, inside 0..=1.
const FIXED_VELOCITY: f64 = 0.8;
/// Drag swallowed before a knob or jog starts turning: small jitters are not turns, and a click is a
/// click. A wheel's press is decided on release (see `emit_release`), so this is also the width of the
/// band where a hand that wobbles while clicking still clicks.
const DEAD_ZONE_PX: f32 = 5.0;
/// Pixels of drag past the dead zone for one knob step or jog click.
const PIXELS_PER_STEP: f32 = 6.0;
/// A fraction of a turn one knob step reports: a 300 px drag is one full turn, the same order as
/// the hardware's reports (1000 units to the turn, so a brisk flick is tens of units).
const KNOB_STEP: f64 = 0.02;
/// How far a pad's pressure must move before it reports: one pixel is ~0.013, so one pixel never reports.
const PAD_PRESSURE_EPS: f64 = 0.05;

/// Which finger is where, the per-finger gesture state, and the queue of emitted events.
#[derive(Debug, Default)]
pub struct Panel {
    down: HashMap<usize, &'static Control>,
    drags: Vec<Drag>,
    out: Vec<Event>,
    /// Each encoder's last turn: which way, and when. An endless encoder has no position to show,
    /// so the gesture is the only thing about it worth drawing — and only for a moment after it.
    turning: [Option<Turn>; 16],
    /// The last tap on a button whose page pins, and when: a second one soon after pins it
    /// (see [`pin_tap`]).
    last_tap: Option<(&'static str, std::time::Instant)>,
    /// Buttons kept held, by a double-tap or the side drawer, until the next tap on them.
    held: Vec<&'static str>,
}

/// How long a turn light stays on show after its last movement: long enough to see, short enough
/// that the panel is plain black the moment you stop. The core owns it because it is the gesture's
/// clock ([`Turn::at`]); the painter only reads it to fade out.
pub(crate) const TURN_SHOW: std::time::Duration = std::time::Duration::from_millis(320);

/// The slot the jog's turn light lives in. The eight encoders take 0..8, so the wheel takes the
/// next one and one painter draws both: a wheel and a knob report the same thing — a turn.
const JOG_TURN: usize = 8;

/// Degrees the light travels per pixel of drag: one detent (6 px) is a fifth of a turn, so one
/// click of a slow micro-drag still moves the light where it can be seen, and a flick whirls it.
pub(crate) const TURN_DEG_PER_PIXEL: f32 = 20.0 / PIXELS_PER_STEP;

/// Frames a second a move is credited with when it arrives with no measurable interval: one display
/// frame, so its distance stands in for a rate.
const TURN_FRAME_RATE: f32 = 60.0;
/// The shortest interval a move is ever rated over: below half a 120 Hz touch frame, moves
/// share one timestamp quantum — that is queue drain from a stall, never the hand, so rating
/// it at face value reads the drain as a flick and whips the tail to full length.
const TURN_MIN_DT: f32 = 1.0 / 240.0;

/// The fastest the light turns. Past this a frame at 60 Hz jumps further than the trail is long, so
/// a flick would read as random sparkle instead of as a whirl.
pub(crate) const TURN_MAX_SPEED: f32 = 1440.0;

/// A turn in progress: which way, when it last moved, how far it has travelled, and how fast.
///
/// `phase` is the light's angle and `speed` the rate the next move advances it — both driven by the
/// *drag* rather than by the clock alone, so the light turns as fast as the hand does. That is the
/// whole difference between a micro-drag and a flick: one detent in half a second moves it 20°,
/// and a 300 px/s drag moves it 1000°/s. `at` is when it last moved, so a finger resting still lets
/// the light fade rather than freezing it lit.
#[derive(Debug, Clone, Copy)]
pub struct Turn {
    /// `+1` clockwise (a drag up or right), `-1` anticlockwise (down or left).
    pub dir: i8,
    /// When the light last moved: how long it has left to show.
    pub at: std::time::Instant,
    /// Degrees travelled, signed by direction and free-running: the light's angle.
    pub phase: f32,
    /// Degrees a second, smoothed: the rate the next move advances at.
    pub speed: f32,
}

/// One held finger's gesture state: everything `pointer_move` and `pointer_up` need without
/// re-hitting the table, so a gesture always reports the control it started on.
#[derive(Debug)]
struct Drag {
    finger: usize,
    state: DragState,
}

/// The gesture state per control kind. Pads and the strip carry their rect so moves stay in the
/// down control's coordinates; knobs and the jog carry their drag accumulator.
#[derive(Debug)]
enum DragState {
    Pad { pad: usize, rect: egui::Rect, last: f64 },
    Button,
    Knob { index: usize, last: egui::Pos2, acc: f32, sent: i32 },
    Jog { last: egui::Pos2, acc: f32, sent: i32, ever: bool },
    Strip { slot: usize, rect: egui::Rect, pos: f64 },
    Idle,
}

/// The pad number of a `padN` id, if it names one.
fn pad_number(id: &str) -> Option<usize> {
    id.strip_prefix("pad")?.parse::<usize>().ok().filter(|&n| (1..=16).contains(&n))
}

/// The knob index of a `knobN` id (knob 1 is index 0), if it names one. Both the panel
/// (which records a turn under this index) and the painter (which draws that turn beside
/// this control) read it here. Parsed twice, the two drifted by one: `knobN` reads one
/// higher than the index the panel records, so the chase lit the knob *before* the one that
/// was turned, and a turn on knob 1 lit nothing at all.
pub(crate) fn knob_index(id: &str) -> Option<usize> {
    id.strip_prefix("knob")?.parse::<usize>().ok().filter(|&n| (1..=8).contains(&n)).map(|n| n - 1)
}

/// Steps of drag the accumulator has earned: nothing inside the dead zone, then one per
/// [`PIXELS_PER_STEP`] px, signed by direction.
fn turn_steps(acc: f32) -> i32 {
    let over = acc.abs() - DEAD_ZONE_PX;
    if over < 0.0 { 0 } else { (over / PIXELS_PER_STEP) as i32 * acc.signum() as i32 }
}

/// One move's contribution to a turn light: `slot` advanced by `drag` pixels of turning, or `None`
/// while the gesture has not turned anything yet.
///
/// The light's **speed** is the hand's, and that is the whole answer to "micro drags versus fast
/// ones": one detent in half a second moves it 20° and a 300 px/s drag moves it 1000°/s, because
/// the rate comes from this move's pixels over this move's time, not from a fixed clock. The rate is
/// smoothed (pointer events land unevenly, and an unsmoothed one flickers the speed) and capped
/// ([`TURN_MAX_SPEED`]), past which a 60 Hz frame would jump further than the trail is long and the
/// whirl would read as sparkle.
///
/// A move that does not move the pointer leaves the phase alone and lets the speed decay: a finger
/// resting on a knob has stopped turning it, so the light fades rather than freezing lit. And
/// nothing shows until a step has landed, so the dead zone never lights the panel.
pub(crate) fn moved(prev: Option<Turn>, drag: f32, turned: bool, now: std::time::Instant) -> Option<Turn> {
    if !turned {
        return None;
    }
    let mut turn = prev.unwrap_or(Turn { dir: 1, at: now, phase: 0.0, speed: 0.0 });
    if drag.abs() < 0.01 {
        // Held, not turned: nothing to measure, and the light coasts to a stop so it fades while
        // the finger rests instead of freezing lit.
        turn.speed *= 0.5;
        return Some(turn);
    }
    turn.dir = if drag > 0.0 { 1 } else { -1 };
    let positional = drag * TURN_DEG_PER_PIXEL;
    let dt = now.saturating_duration_since(turn.at).as_secs_f32();
    if dt < TURN_MIN_DT {
        // Two moves inside one clock tick — or a burst of them draining one queue: there is
        // no interval to measure a rate over, so the light reads this move's **distance**
        // instead — its travel at face value, and a rate as if the move took one frame, so the
        // first frame of a flick already shows its streak rather than a stub. (Magnitude
        // standing in for rate, which is the same thing one frame apart.)
        turn.phase += positional;
        turn.speed = (positional * TURN_FRAME_RATE).clamp(-TURN_MAX_SPEED, TURN_MAX_SPEED);
        return Some(turn);
    }
    // The rate this move implies, smoothed because pointer events land unevenly, and capped so a
    // frame never jumps further than the trail is long.
    let target = (positional / dt).clamp(-TURN_MAX_SPEED, TURN_MAX_SPEED);
    turn.speed = turn.speed * 0.55 + target * 0.45;
    // The light stands where the hand put it: the phase integrates this move's own travel,
    // never the smoothed rate over the interval — the rate lags on reversals and explodes
    // across stalls, and either one teleports the head.
    turn.phase += positional;
    turn.at = now;
    Some(turn)
}

/// The strip position of a pointer: the horizontal fraction across the strip, clamped to 0..1.
fn strip_pos(rect: egui::Rect, p: egui::Pos2) -> f64 {
    ((p.x - rect.min.x) / rect.width()).clamp(0.0, 1.0) as f64
}

/// The pad pressure of a pointer: the vertical fraction down the pad, clamped to 0..1.
fn pad_pressure(rect: egui::Rect, p: egui::Pos2) -> f64 {
    ((p.y - rect.min.y) / rect.height()).clamp(0.0, 1.0) as f64
}

impl Panel {
    /// A finger touched the panel: `at` decides the control, and the down event (if any) queues.
    /// A down for a finger that is already down releases the old gesture first, exactly as
    /// `pointer_up` would: paired down/up per finger is not required of callers.
    /// A down on no control, or on a strip with both finger slots held, records nothing.
    pub fn pointer_down(&mut self, finger: usize, p: egui::Pos2, pressure: Option<f32>) {
        let Some(control) = mk3_layout::at(p) else { return };
        if control.kind == Kind::Strip && self.strip_slot().is_none() {
            return;
        }
        // A down for a finger that never lifted releases its gesture first (see above):
        // the contact is still down somewhere, so the old control must not stick.
        self.release_drag(finger);
        self.down.insert(finger, control);
        // A pad, knob or anything but a button between two taps: not a double-tap.
        if !matches!(control.kind, Kind::Button) {
            self.last_tap = None;
        }
        let state = match control.kind {
            Kind::Pad => {
                match pad_number(control.id) {
                    Some(pad) => {
                        let velocity = pressure.map(f64::from).unwrap_or(FIXED_VELOCITY).clamp(0.0, 1.0);
                        self.out.push(Event::PadOn(pad, velocity));
                        DragState::Pad { pad, rect: control.rect, last: pad_pressure(control.rect, p) }
                    }
                    // Unreachable from the fixed table: loud in debug, a silent hold in release.
                    None => {
                        debug_assert!(false, "pad control with an unparseable id: {:?}", control.id);
                        DragState::Idle
                    }
                }
            }
            // A button kept held (a double-tap, or the side drawer): this tap lets it go, on the way up.
            Kind::Button if self.held.contains(&control.id) => {
                self.held.retain(|id| *id != control.id);
                self.last_tap = None;
                DragState::Button
            }
            Kind::Button => {
                self.out.push(Event::Button(control.id, true));
                // A double-tap on MUTE, SOLO, SELECT, PATTERN or SCENE pins its page: display
                // button 1 while it's held, as two fingers would. On SHIFT, ERASE or DUPLICATE it
                // keeps the button held until the next tap on it.
                if !pin_tap::double(&mut self.last_tap, control.id, std::time::Instant::now()) {
                    DragState::Button
                } else if pin_tap::LATCHING.contains(&control.id) {
                    self.held.push(control.id);
                    DragState::Idle
                } else {
                    self.out.push(Event::Button(pin_tap::PIN, true));
                    self.out.push(Event::Button(pin_tap::PIN, false));
                    DragState::Button
                }
            }
            Kind::Knob => {
                match knob_index(control.id) {
                    Some(index) => DragState::Knob { index, last: p, acc: 0.0, sent: 0 },
                    // Unreachable from the fixed table: loud in debug, a silent hold in release.
                    None => {
                        debug_assert!(false, "knob control with an unparseable id: {:?}", control.id);
                        DragState::Idle
                    }
                }
            }
            Kind::Jog => DragState::Jog { last: p, acc: 0.0, sent: 0, ever: false },
            Kind::Strip => {
                let slot = self.strip_slot().unwrap_or(0);
                let pos = strip_pos(control.rect, p);
                self.out.push(Event::Touch(slot, 0, pos));
                DragState::Strip { slot, rect: control.rect, pos }
            }
            Kind::Screen => DragState::Idle,
        };
        self.drags.push(Drag { finger, state });
    }

    /// A held finger moved: pads report pressure past [`PAD_PRESSURE_EPS`], knobs and the jog turn
    /// past the dead zone, the strip follows. Anything else, and any unknown finger, is silent.
    pub fn pointer_move(&mut self, finger: usize, p: egui::Pos2) {
        let (drags, out, turning) = (&mut self.drags, &mut self.out, &mut self.turning);
        let Some(drag) = drags.iter_mut().find(|d| d.finger == finger) else { return };
        match &mut drag.state {
            DragState::Pad { pad, rect, last } => {
                let now = pad_pressure(*rect, p);
                if (now - *last).abs() >= PAD_PRESSURE_EPS {
                    *last = now;
                    out.push(Event::PadPressure(*pad, now));
                }
            }
            DragState::Knob { index, last, acc, sent } => {
                // Right and up both turn clockwise; the remainder stays in the accumulator.
                let drag = (p.x - last.x) - (p.y - last.y);
                *acc += drag;
                *last = p;
                let steps = turn_steps(*acc) - *sent;
                if steps != 0 {
                    *sent += steps;
                    out.push(Event::Knob(*index, steps as f64 * KNOB_STEP));
                }
                // Every move, not every step: the light's speed is the hand's, so a slow drag that
                // has not earned its next step yet still moves it. Remembered because a turn is the
                // one thing an endless encoder can report about itself.
                if let Some(slot) = turning.get_mut(*index) {
                    *slot = moved(*slot, drag, *sent != 0, std::time::Instant::now());
                }
            }
            DragState::Jog { last, acc, sent, ever } => {
                let drag = (p.x - last.x) - (p.y - last.y);
                *acc += drag;
                *last = p;
                let steps = turn_steps(*acc) - *sent;
                if steps != 0 {
                    *sent += steps;
                    *ever = true;
                    out.push(Event::Wheel(steps));
                }
                // The wheel shows its turn the way the knobs do, from the same state and the same
                // painter: one gesture, one light.
                if let Some(slot) = turning.get_mut(JOG_TURN) {
                    *slot = moved(*slot, drag, *sent != 0, std::time::Instant::now());
                }
            }
            DragState::Strip { slot, rect, pos } => {
                // Every move reports, even an in-place one: the brief pins per-move Touch(1, pos).
                *pos = strip_pos(*rect, p);
                out.push(Event::Touch(*slot, 1, *pos));
            }
            DragState::Button | DragState::Idle => {}
        }
    }

    /// A finger lifted: the held control's release queues (`PadOff`, `Button(name, false)`,
    /// `Touch(slot, 2, pos)`), and the finger is forgotten. An unknown finger is silent.
    pub fn pointer_up(&mut self, finger: usize) {
        self.release_drag(finger);
    }

    /// Release one finger's gesture, emitting what `pointer_up` emits for it, then forget the
    /// finger. A re-down calls this before starting the new gesture, so no control sticks when
    /// paired down/up per finger is not honoured. An unknown finger only clears the record.
    fn release_drag(&mut self, finger: usize) {
        let Some(at) = self.drags.iter().position(|d| d.finger == finger) else {
            self.down.remove(&finger);
            return;
        };
        let drag = self.drags.remove(at);
        let control = self.down.remove(&finger);
        self.emit_release(drag.state, control);
    }

    /// Queue one gesture's release: `PadOff`, `Button(name, false)`, or `Touch(slot, 2, pos)`.
    /// Knobs and screens hold nothing downstream, so they clear silently; the jog presses on its way
    /// out when it never turned.
    fn emit_release(&mut self, state: DragState, control: Option<&'static Control>) {
        match state {
            DragState::Pad { pad, .. } => self.out.push(Event::PadOff(pad)),
            DragState::Button => {
                if let Some(control) = control {
                    self.out.push(Event::Button(control.id, false));
                }
            }
            DragState::Strip { slot, pos, .. } => self.out.push(Event::Touch(slot, 2, pos)),
            // The wheel is also a button: a touch that never turned anything is a press. Deciding it
            // on release is the only way both gestures can live on one disc — a press cannot be
            // claimed on the way down without stealing every drag that follows it — and `ever` (not
            // the net `sent`) is what "never turned" means, so a turn and back is still a turn.
            DragState::Jog { ever, .. } => {
                if !ever {
                    self.out.push(Event::Button("BUTTON_WHEEL", true));
                    self.out.push(Event::Button("BUTTON_WHEEL", false));
                }
            }
            DragState::Knob { .. } | DragState::Idle => {}
        }
    }

    /// Whether button `id` is kept held (a double-tap, or the side drawer).
    pub fn is_held(&self, id: &str) -> bool {
        self.held.contains(&id)
    }

    /// Keep button `id` held, or let it go: the side drawer's keys, for a pointer that
    /// can't hold one button while it presses another.
    pub fn set_held(&mut self, id: &'static str, on: bool) {
        if on == self.is_held(id) {
            return;
        }
        if on {
            self.held.push(id);
        } else {
            self.held.retain(|h| *h != id);
        }
        self.last_tap = None;
        self.out.push(Event::Button(id, on));
    }

    /// Hold or release the controller's SHIFT from somewhere that is not its surface — the
    /// keyboard's own SHIFT, while the pointer is over the panel. The same event a press sends.
    pub fn set_shift(&mut self, down: bool) {
        self.out.push(Event::Button("BUTTON_SHIFT", down));
    }

    /// Turn a browser's named encoder via the same drag and detent logic as a touch.
    pub(crate) fn turn_browser_encoder(&mut self, id: &str, steps: i32) {
        let Some(control) = mk3_layout::control(id).filter(|c| matches!(c.kind, Kind::Knob | Kind::Jog)) else { return };
        if steps == 0 {
            return;
        }
        let finger = (0..=usize::MAX).rev().find(|f| !self.down.contains_key(f)).unwrap();
        let centre = control.rect.center();
        let delta = (DEAD_ZONE_PX + (steps.unsigned_abs() as f32 + 0.25) * PIXELS_PER_STEP) * steps.signum() as f32;
        self.pointer_down(finger, centre, None);
        self.pointer_move(finger, centre + egui::vec2(delta, 0.0));
        self.pointer_up(finger);
    }

    /// A mouse-wheel tick over the panel: steps clockwise, the jog's own event.
    pub fn wheel(&mut self, steps: i32) {
        if steps != 0 {
            self.out.push(Event::Wheel(steps));
        }
    }

    /// Encoder `index`'s most recent turn, for the panel to show while it is fresh.
    pub fn turning(&self, index: usize) -> Option<Turn> {
        self.turning.get(index).copied().flatten()
    }

    /// The turn to draw beside control `id`, if it has one showing: a knob's, or the jog's. The one
    /// place the painter asks, so the index it reads is the index the panel recorded (see
    /// [`knob_index`]): parsed per call site, they drifted and the chase lit the knob before the one
    /// that was turned.
    pub(crate) fn turning_of(&self, id: &str) -> Option<Turn> {
        match id {
            "jog" => self.turning(JOG_TURN),
            _ => self.turning(knob_index(id)?),
        }
    }

    /// What the wire may show: every slot's turn while it is showing, oldest first is
    /// arrival order — the panel records them, the snapshot only reads.
    pub(crate) fn fresh_turns(&self, now: std::time::Instant) -> Vec<crate::TurnWire> {
        fresh_turns(&self.turning, now)
    }
    /// Let go of everything held, in a deterministic order: pads by number, then buttons in press
    /// order, then strip fingers by slot. Knobs, the jog and screens hold nothing downstream, so
    /// they clear silently. A client that disconnects must never leave a note or a light stuck.
    pub fn release_all(&mut self) {
        let mut pads: Vec<usize> = Vec::new();
        let mut strips: Vec<(usize, f64)> = Vec::new();
        for drag in &self.drags {
            match drag.state {
                DragState::Pad { pad, .. } => pads.push(pad),
                DragState::Strip { slot, pos, .. } => strips.push((slot, pos)),
                _ => {}
            }
        }
        pads.sort_unstable();
        strips.sort_by_key(|&(slot, _)| slot);
        for pad in pads {
            self.out.push(Event::PadOff(pad));
        }
        let drags = std::mem::take(&mut self.drags);
        for drag in drags {
            if matches!(drag.state, DragState::Button) {
                let control = self.down.get(&drag.finger).copied();
                self.emit_release(drag.state, control);
            }
        }
        for (slot, pos) in strips {
            self.out.push(Event::Touch(slot, 2, pos));
        }
        for id in std::mem::take(&mut self.held) {
            self.out.push(Event::Button(id, false));
        }
        self.down.clear();
    }

    /// Drain and return the queued events; nothing else drains the queue.
    pub fn take(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.out)
    }

    /// The lowest free strip finger slot (the hardware tracks two), if one is free.
    fn strip_slot(&self) -> Option<usize> {
        (0..2).find(|slot| !self.drags.iter().any(|d| matches!(d.state, DragState::Strip { slot: s, .. } if s == *slot)))
    }
}
/// The control whose turn light `slot` is: the eight encoders take 0..8, the wheel the
/// next one — the same vocabulary [`Panel::turning_of`] reads, so the snapshot and the
/// painter never disagree about which light belongs where.
fn turn_id(slot: usize) -> Option<&'static str> {
    const KNOBS: [&str; 8] = ["knob1", "knob2", "knob3", "knob4", "knob5", "knob6", "knob7", "knob8"];
    if slot == JOG_TURN {
        return Some("jog");
    }
    KNOBS.get(slot).copied()
}

/// Every turn still showing at `now`: fresh slots a control owns, with the age the page
/// fades by. Stale slots and slots no control owns never reach the wire.
pub(crate) fn fresh_turns(turning: &[Option<Turn>; 16], now: std::time::Instant) -> Vec<crate::TurnWire> {
    turning
        .iter()
        .enumerate()
        .filter_map(|(slot, turn)| {
            let turn = (*turn)?;
            let id = turn_id(slot)?;
            let age = now.saturating_duration_since(turn.at);
            if age >= TURN_SHOW {
                return None;
            }
            Some(crate::TurnWire { id, dir: turn.dir, phase: turn.phase, speed: turn.speed, age_ms: age.as_millis() as u64 })
        })
        .collect()
}

/// The on-screen MK3: the window-free [`Panel`] as a sink, so frames fan out to
/// it through [`crate::mk3_sink::Sinks`] like any other sink and its pointer contact
/// drains back through [`crate::mk3_sink::Sinks::events`]. One host owns the panel;
/// the docked surface (`ui`) and the panel's own window ([`Host::viewport`]) are two
/// ways to present it, never two hosts. The painter (`onscreen_mk3_paint`) draws
/// [`last`](Host::last) and forwards contact to [`panel`](Host::panel); this core
/// stays window-free.
#[derive(Default)]
pub struct Host {
    /// Pointer contact in, [`deckard_mk3::Event`]s out: the sink drains it.
    pub(crate) panel: Panel,
    /// The last frame shown, with the last screens the source drew: most frames carry
    /// `screens: None` (nothing changed), and the retained screens stay until the
    /// source draws again, as in [`crate::mk3_sink::Sinks`].
    pub(crate) last: Option<crate::Mk3Out>,
    /// The screens' texture, rebuilt only when the frame's change count moves: a
    /// per-frame upload of a 1 MB image is the defect this cache exists to prevent.
    pub(crate) screens: Option<(u64, egui::TextureHandle)>,
    /// Whether the panel is shown at all (docked or in its own window): the Controller
    /// menu's choice, persisted in the settings. A closed host still sinks frames, so
    /// opening shows the current one.
    pub(crate) open: bool,
    /// Touch contacts by `TouchId`: the finger each live touch drives, so two fingers
    /// hold two controls. The painter owns the mapping (it sees the touch events);
    /// `Panel` only ever sees per-finger contact, whatever its source.
    pub(crate) touches: HashMap<u64, usize>,
    /// Whether a pointer button is held on the surface this frame: the painter reads it
    /// to tell a press from a drag from a release (see [`contact_step`]).
    pub(crate) pointer_down: bool,
    /// Whether the keyboard's SHIFT is currently standing in for the controller's: the state we last
    /// sent, so only a change reaches the scripts.
    pub(crate) key_shift: bool,
    /// The last report from the panel's own window, written by the viewport closure
    /// and taken by the app on the next frame: closing and geometry both persist.
    outcome: Option<ViewportOutcome>,
    /// Whether the panel is drawn in its own window: the one case where it sizes that window itself,
    /// from a drag in its edge band.
    pub(crate) own_window: bool,
    /// Where the surface was drawn last frame, and at what scale: the painter's own numbers,
    /// so a test can aim at the picture rather than at arithmetic done a second time.
    pub(crate) drawn: Option<(egui::Rect, f32)>,
    /// Whether the side drawer of held keys is pulled out (see [`drawer`]).
    pub(crate) drawer: bool,
}

/// What the panel's own window reports back each frame: whether the user closed it,
/// and the window's geometry, so the app remembers both across restarts. `None`
/// geometry is unknown (Wayland never reports the position); fullscreen reports
/// nothing, so a fullscreened window never persists its fullscreen size.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewportOutcome {
    /// The user clicked the window's close button: hiding it is the app's job.
    pub close_requested: bool,
    /// A place the user moved the window to, worth remembering.
    pub moved_to: Option<[f32; 2]>,
}

/// The panel's own window, whichever presentation it is drawn in.
pub fn viewport_id() -> egui::ViewportId {
    egui::ViewportId::from_hash_of("deckard-mk3-panel")
}

/// Repaint wherever the panel is drawn. egui repaints only the viewport a request names, so a frame
/// that lands while the panel is in its own window would otherwise wait for input: the window then
/// stutters while the docked panel, in the main viewport, keeps time.
pub fn request_repaint(ctx: &egui::Context) {
    ctx.request_repaint();
    ctx.request_repaint_of(viewport_id());
}

impl Host {
    /// The panel's own window: a deferred viewport titled DECKARD MK3, sized and
    /// placed from the remembered geometry, drawing the same surface as the docked
    /// panel through [`Host::ui`]. Deferred, as the viewport docs recommend: the
    /// child repaints on its own cadence instead of with the parent. The `'static`
    /// closure shares the one host through `host`, so the panel still has a single
    /// owner and [`Mk3Sink`](crate::mk3_sink::Mk3Sink)'s contract is unchanged —
    /// `show`/`events`/`wants_frames` behave exactly as docked. Each run reports the
    /// window back into the host; this call hands the previous run's report to the
    /// app, which persists it. `ViewportCommand::Screenshot` is per viewport, so
    /// the panel's own window can be captured on a machine with a display.
    /// Draw one frame in the panel's own window: the one presentation where it sizes its own window,
    /// from a drag in its corner patch. Docked it does not, and the flag does not outlive the frame —
    /// a panel that was in a window and is later docked must not try to resize the app's.
    pub fn window_ui(&mut self, ui: &mut egui::Ui) {
        self.own_window = true;
        self.ui(ui);
        self.own_window = false;
    }

    pub fn viewport(ctx: &egui::Context, host: &std::sync::Arc<std::sync::Mutex<Host>>, pos: Option<[f32; 2]>) -> Option<ViewportOutcome> {
        let shared = std::sync::Arc::clone(host);
        let id = viewport_id();
        // The window's size is the panel's own on the frame it is created, and the panel's *ratio*
        // every frame after it. A
        // window wider or taller than the surface is empty moulding the hardware does not have; the ratio
        // is restored once a resize comes to rest, because asking for a size every frame is a resize
        // command every frame, which is the flicker these windows had while they were being dragged.
        let surface = surface_size();
        let (at, moved_to) = crate::jam_window::place_window(ctx, id, pos);
        // `resizable(false)`: the panel sizes itself, at its own ratio, on every platform — see the Jam's
        // builder for why the window manager must not be the one deciding.
        let mut builder = egui::ViewportBuilder::default().with_title("DECKARD MK3").with_resizable(false);
        // The window's own size is the panel's when it is created…
        // ...and it is not the window manager's to shape: the panel sizes its own window from a drag in
        // its edge band, and only ever names the panel's shape.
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

    /// One frame's touch contacts, each driving its own finger: a `Start` inside the
    /// presented surface takes the lowest free finger, `Move` follows it, `End` and
    /// `Cancel` release it. A `Start` outside the surface is not a finger — the panel
    /// would ignore it anyway, and the slot must stay free for a finger that lands
    /// inside. Force rides along as the pressure the panel reads, when reported.
    pub(crate) fn forward_touches(
        &mut self,
        rect: egui::Rect,
        scale: f32,
        contacts: &[(egui::TouchId, egui::TouchPhase, egui::Pos2, Option<f32>)],
    ) {
        for &(id, phase, pos, force) in contacts {
            let table = crate::onscreen_mk3_paint::table_point(rect, scale, pos);
            match phase {
                egui::TouchPhase::Start => {
                    if !rect.contains(pos) {
                        continue;
                    }
                    if let Some(&finger) = self.touches.get(&id.0) {
                        self.panel.pointer_down(finger, table, force);
                        continue;
                    }
                    let mut finger = 0;
                    while self.touches.values().any(|&f| f == finger) {
                        finger += 1;
                    }
                    self.touches.insert(id.0, finger);
                    self.panel.pointer_down(finger, table, force);
                }
                egui::TouchPhase::Move => {
                    if let Some(&finger) = self.touches.get(&id.0) {
                        self.panel.pointer_move(finger, table);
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

impl crate::mk3_sink::Mk3Sink for Host {
    /// Retain the frame, keeping the last screens the source drew across frames that
    /// carry none — the late-join replay (`joined`) then hands a new panel the
    /// current picture with no re-render.
    fn show(&mut self, out: &crate::Mk3Out) {
        let mut frame = out.clone();
        if frame.screens.is_none() {
            frame.screens = self.last.as_ref().and_then(|prev| prev.screens.clone());
        }
        self.last = Some(frame);
    }

    /// The panel's queued pointer events; nothing else drains the queue.
    fn events(&mut self) -> Vec<deckard_mk3::Event> {
        self.panel.take()
    }

    /// Whether any control's colour LED is flashing now: the app repaints on the
    /// [`crate::mk3_lights`] cadence while one is. Only what
    /// [`crate::mk3_lights::color`] reads as flashing counts — a colour byte whose
    /// shade has the flash bit and names a real palette colour — so neither painter
    /// can invent its own blink.
    fn wants_frames(&self) -> bool {
        let Some(out) = &self.last else { return false };
        crate::mk3_layout::controls().iter().any(|c| {
            let Some(name) = crate::mk3_layout::led(c.id) else { return false };
            let Some(byte) = out.leds.get(&name) else { return false };
            deckard_mk3::leds::is_colour(&name) && matches!(byte >> 2, 1..=17) && byte & 1 != 0
        })
    }
}
