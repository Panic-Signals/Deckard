//! The panel core's contract, with no device and no window: pointer contact in,
//! `deckard_mk3::Event`s out. Every test drives `Panel` directly — no egui context exists here.

use crate::mk3_layout;
use crate::mk3_sink::Mk3Sink;
use crate::onscreen_mk3::Panel;
use deckard_mk3::Event;
use eframe::egui;

/// The middle of the named control: every gesture below starts from a known control.
fn center(id: &str) -> egui::Pos2 {
    mk3_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect.center()
}

#[test]
fn a_pad_press_emits_pad_on_with_velocity() {
    let mut panel = Panel::default();
    panel.pointer_down(0, center("pad1"), None);
    let events = panel.take();
    assert_eq!(events.len(), 1, "one event for the press");
    let Event::PadOn(pad, velocity) = events[0] else { panic!("a pad press is a PadOn, got {:?}", events[0]) };
    assert_eq!(pad, 1, "the middle of pad 1 is pad 1");
    assert!((0.0..=1.0).contains(&velocity), "velocity {velocity} is inside 0..=1");
    // A caller with pressure decides the velocity.
    let mut panel = Panel::default();
    panel.pointer_down(0, center("pad2"), Some(0.25));
    assert_eq!(panel.take(), vec![Event::PadOn(2, 0.25)], "the caller's pressure is the velocity");
}

#[test]
fn a_knob_drag_emits_turns_and_a_dead_zone() {
    let mut panel = Panel::default();
    panel.pointer_down(0, center("knob1"), None);
    assert_eq!(panel.take(), Vec::new(), "touching a knob turns nothing");
    // 1 px is inside the dead zone: still nothing.
    panel.pointer_move(0, center("knob1") + egui::vec2(0.0, -1.0));
    assert_eq!(panel.take(), Vec::new(), "1 px moves nothing");
    // 9 px past the dead zone's 5 still earns no step: the first step lands at 5 + 6 = 11 px, so a
    // hand that wobbles while clicking is still clicking.
    panel.pointer_move(0, center("knob1") + egui::vec2(0.0, -9.0));
    assert_eq!(panel.take(), Vec::new(), "9 px is still no step");
    // Past the threshold: one step, and up reads clockwise (positive).
    panel.pointer_move(0, center("knob1") + egui::vec2(0.0, -12.0));
    let events = panel.take();
    assert_eq!(events.len(), 1, "one step past the dead zone is one turn event");
    let Event::Knob(index, inc) = events[0] else { panic!("a knob drag is a Knob, got {:?}", events[0]) };
    assert_eq!(index, 0, "knob 1 is index 0");
    assert!(inc > 0.0, "an up drag turns clockwise (inc {inc})");
    // Back down past the threshold turns the other way.
    panel.pointer_move(0, center("knob1") + egui::vec2(0.0, 13.0));
    let events = panel.take();
    assert_eq!(events.len(), 1, "the return drag is one turn event");
    let Event::Knob(index, inc) = events[0] else { panic!("a knob drag is a Knob, got {:?}", events[0]) };
    assert_eq!(index, 0, "still knob 1");
    assert!(inc < 0.0, "a down drag turns counter-clockwise (inc {inc})");
}

/// The knob that shows the chase is the knob that was turned. The painter used to parse the
/// index out of the control's id itself (`knob1` → 1) while the panel recorded it zero-based:
/// the chase lit the knob *before* the one turned, and a turn on knob 1 lit nothing, because
/// no control ever asked for index 0.
#[test]
fn a_turn_is_shown_on_the_knob_that_was_turned() {
    let mut panel = Panel::default();
    let at = center("knob3");
    panel.pointer_down(0, at, None);
    panel.pointer_move(0, at + egui::vec2(0.0, -12.0));
    assert!(!panel.take().is_empty(), "the drag turned knob 3");

    // The id-to-index map is the one thing both sides read: `knobN` is index N - 1, and the
    // painter asks for the turn under exactly that index.
    assert_eq!(crate::onscreen_mk3::knob_index("knob1"), Some(0), "the first knob is index 0");
    assert_eq!(crate::onscreen_mk3::knob_index("knob3"), Some(2), "knob 3 is index 2");
    assert!(panel.turning(2).is_some(), "the turn is recorded under the index the painter asks for");

    assert!(panel.turning_of("knob3").is_some(), "knob 3 shows its own turn");
    for other in ["knob1", "knob2", "knob4", "knob8"] {
        assert!(panel.turning_of(other).is_none(), "{other} was not turned and shows nothing");
    }
    // Only the jog and the knobs turn; a pad has no light of its own.
    assert!(panel.turning_of("jog").is_none(), "the jog was not touched");
    assert!(panel.turning_of("pad1").is_none(), "a pad does not turn");
}

/// The light's speed is the hand's. Two drags of the same length, one made of small slow moves and
/// one of big quick ones, must not travel the same distance — that sameness was the defect: one
/// clock for every gesture made a single-detent nudge whirl like a flick.
///
/// Driven through `moved` with invented timestamps, so the assertion is about the physics rather
/// than about how fast this machine happens to deliver pointer events.
#[test]
fn a_micro_drag_moves_the_light_less_than_a_flick() {
    use std::time::{Duration, Instant};
    let run = |step: f32, gap: Duration| {
        let mut at = Instant::now();
        let mut turn = crate::onscreen_mk3::moved(None, step, true, at);
        for _ in 0..12 {
            at += gap;
            turn = crate::onscreen_mk3::moved(turn, step, true, at);
        }
        turn.expect("turning")
    };
    // 2 px every 25 ms: 24 px over 300 ms, a deliberate nudge. 30 px every 5 ms: 360 px over 60 ms,
    // a flick the length of the panel.
    let nudge_px = 2.0 * 12.0;
    let slow = run(2.0, Duration::from_millis(25)).phase.abs();
    let fast_turn = run(30.0, Duration::from_millis(5));
    let fast = fast_turn.phase.abs();
    assert!(slow > 0.0 && fast > 0.0, "both move the light: {slow} and {fast}");
    // A drag the hand can follow turns the light about as far as the hand went: no clock, no
    // fudge, one detent of drag is a fifth of a turn of light.
    let expected = nudge_px * crate::onscreen_mk3::TURN_DEG_PER_PIXEL;
    assert!((slow - expected).abs() < expected * 0.2, "the nudge travelled {slow}, the hand's {expected}");
    // And a flick outruns it, capped so that it stays a whirl rather than a strobe.
    assert!(fast > slow * 2.0, "the flick travels further than the nudge: {fast} against {slow}");
    // The speed, not the distance, is what the cap holds: a longer flick goes further.
    assert!(fast_turn.speed.abs() <= crate::onscreen_mk3::TURN_MAX_SPEED + 1.0, "the cap holds the rate: {} deg/s", fast_turn.speed);
}

/// A move that arrives after a stall advances the light by its own travel, never by the stale
/// speed times the stall: a 2 px nudge half a second after a flick must not whirl the head two
/// hundred degrees. (The phase used to integrate the smoothed rate over the caller's interval,
/// so every pipeline stall teleported the head — and the trail with it.)
#[test]
fn a_stalled_move_advances_the_light_by_its_own_travel() {
    use std::time::{Duration, Instant};
    let dpp = crate::onscreen_mk3::TURN_DEG_PER_PIXEL;
    let t0 = Instant::now();
    let fast = crate::onscreen_mk3::moved(None, 30.0, true, t0).expect("a flick starts a turn");
    assert!(fast.speed > 1000.0, "the prime really is fast: {}", fast.speed);
    let before = fast.phase;
    let after = crate::onscreen_mk3::moved(Some(fast), 2.0, true, t0 + Duration::from_millis(500)).expect("still turning");
    let travelled = after.phase - before;
    assert!((travelled - 2.0 * dpp).abs() < 0.01, "the nudge travelled {travelled}, the hand's {}", 2.0 * dpp);
}

/// A reversed move moves the light backwards at once: scrubbing back through the drums must not
/// keep spinning the head forward on the old speed before whipping back.
#[test]
fn a_reversed_move_moves_the_light_backwards() {
    use std::time::{Duration, Instant};
    let mut at = Instant::now();
    let mut turn = crate::onscreen_mk3::moved(None, 30.0, true, at).expect("a flick starts a turn");
    for _ in 0..6 {
        at += Duration::from_millis(5);
        turn = crate::onscreen_mk3::moved(Some(turn), 30.0, true, at).expect("still turning");
    }
    assert!(turn.speed > 0.0, "spinning forward: {}", turn.speed);
    let before = turn.phase;
    at += Duration::from_millis(5);
    let back = crate::onscreen_mk3::moved(Some(turn), -30.0, true, at).expect("still turning");
    assert_eq!(back.dir, -1, "the direction flips at once");
    assert!(back.phase < before, "the light moved backwards with the hand: {before} to {}", back.phase);
}

/// A burst of moves rates like one frame, never like the queue: when the pipeline stalls and
/// the queued moves drain with ~1 ms processing gaps, rating them at face value reads the drain
/// as a flick and whips the tail to full length on a slow drag. The rate must stand on one
/// move's travel, the way the same-tick branch already does.
#[test]
fn burst_moves_rate_like_one_frame_not_the_queue() {
    use std::time::{Duration, Instant};
    let mut at = Instant::now();
    let mut turn = crate::onscreen_mk3::moved(None, 2.0, true, at).expect("a nudge starts a turn");
    for _ in 0..6 {
        at += Duration::from_millis(25);
        turn = crate::onscreen_mk3::moved(Some(turn), 2.0, true, at).expect("still turning");
    }
    assert!(turn.speed > 100.0 && turn.speed < 500.0, "slow and steady: {} deg/s", turn.speed);
    // The stall: six moves' worth of hand travel delivered in one processing burst.
    for _ in 0..8 {
        at += Duration::from_millis(1);
        turn = crate::onscreen_mk3::moved(Some(turn), 2.0, true, at).expect("still turning");
    }
    assert!(turn.speed < 600.0, "the burst must not read as a flick: {} deg/s", turn.speed);
}

/// Nothing lights until the drag has actually turned something: the dead zone is not a gesture.
#[test]
fn the_dead_zone_lights_nothing() {
    use std::time::Instant;
    assert!(crate::onscreen_mk3::moved(None, 2.0, false, Instant::now()).is_none());
}

/// The jog shows its turn the way a knob does, from the same state and through the same painter:
/// the wheel is a control you can turn, so it reports a turn.
#[test]
fn the_jog_shows_its_turn() {
    let mut panel = Panel::default();
    let jog = mk3_layout::control("jog").expect("the jog is in the table");
    // A point the wheel's four dots leave free, so this is the jog and not one of them.
    let at = jog.rect.center() + egui::vec2(jog.rect.width() * 0.3, jog.rect.height() * 0.3);
    panel.pointer_down(0, at, None);
    panel.pointer_move(0, at + egui::vec2(0.0, -14.0));
    assert!(!panel.take().is_empty(), "the drag clicked the wheel");
    let turn = panel.turning_of("jog").expect("the wheel shows its turn");
    assert!(turn.phase != 0.0, "the light has travelled: {}", turn.phase);
    assert!(turn.dir > 0, "an upward drag turns the wheel clockwise");
    assert!(panel.turning_of("knob1").is_none(), "no knob was touched");
}

#[test]
fn wheel_ticks_and_jog_drags_turn() {
    let mut panel = Panel::default();
    panel.wheel(0);
    assert_eq!(panel.take(), Vec::new(), "zero ticks are silent");
    panel.wheel(3);
    assert_eq!(panel.take(), vec![Event::Wheel(3)], "ticks report clockwise");
    // The jog turns like a knob, from its own surface: the wheel's push sits at its
    // centre and the four directions ring its pips, so the probe takes a point the ring
    // leaves free (the disc's lower right).
    let jog = mk3_layout::control("jog").expect("jog is in the table");
    let at_jog = jog.rect.center() + egui::vec2(jog.rect.width() * 0.3, jog.rect.height() * 0.3);
    assert_eq!(mk3_layout::at(at_jog).map(|c| c.id), Some("jog"), "the probe point lands on the jog, not on the ring drawn over it");
    panel.pointer_down(0, at_jog, None);
    assert_eq!(panel.take(), Vec::new(), "touching the jog turns nothing");
    panel.pointer_move(0, at_jog + egui::vec2(0.0, -9.0));
    assert_eq!(panel.take(), Vec::new(), "9 px is still no click");
    panel.pointer_move(0, at_jog + egui::vec2(0.0, -12.0));
    assert_eq!(panel.take(), vec![Event::Wheel(1)], "past the threshold: one clockwise click");
    panel.pointer_move(0, at_jog + egui::vec2(0.0, 12.0));
    assert_eq!(panel.take(), vec![Event::Wheel(-2)], "the return drag clicks back twice");
}

#[test]
fn two_fingers_on_two_pads_are_independent() {
    let mut panel = Panel::default();
    panel.pointer_down(0, center("pad1"), None);
    panel.pointer_down(1, center("pad2"), None);
    assert_eq!(panel.take().len(), 2, "each finger presses its own pad");
    panel.pointer_up(0);
    assert_eq!(panel.take(), vec![Event::PadOff(1)], "lifting finger 0 lifts only pad 1");
    // Finger 1 still holds pad 2: a move still tracks it, and its lift still releases it.
    panel.pointer_move(1, center("pad2") + egui::vec2(0.0, 1.0));
    assert_eq!(panel.take(), Vec::new(), "1 px moves no pressure (a pixel is ~0.013, well under the eps)");
    panel.pointer_move(1, center("pad2") + egui::vec2(0.0, 20.0));
    assert!(matches!(panel.take().as_slice(), [Event::PadPressure(2, _)]), "finger 1 still holds pad 2 after finger 0 lifted");
    panel.pointer_up(1);
    assert_eq!(panel.take(), vec![Event::PadOff(2)], "lifting finger 1 lifts pad 2");
}

#[test]
fn release_all_lifts_everything_held() {
    let mut panel = Panel::default();
    panel.pointer_down(0, center("pad3"), None);
    panel.pointer_down(1, center("BUTTON_SHIFT"), None);
    panel.pointer_down(2, center("pad1"), None);
    panel.pointer_down(3, center("strip"), None);
    let down = panel.take();
    assert_eq!(down.len(), 4, "down queues the press for every held control");
    assert_eq!(
        &down[..3],
        &[Event::PadOn(3, 0.8), Event::Button("BUTTON_SHIFT", true), Event::PadOn(1, 0.8)],
        "down queues the press for every held control",
    );
    // The strip reports the pointer's horizontal fraction: the table's centre
    // is 0.5 up to f32 rounding, so the middle reads approximately.
    let Event::Touch(slot, kind, pos) = down[3] else { panic!("the strip down is a Touch, got {:?}", down[3]) };
    assert_eq!((slot, kind), (0, 0), "the first strip touch is finger 0, touched");
    assert!((pos - 0.5).abs() < 1e-6, "the strip down reports the middle: {pos}");
    panel.release_all();
    panel.release_all();
    let up = panel.take();
    assert_eq!(up.len(), 4, "release_all drains every held gesture");
    assert_eq!(
        &up[..3],
        &[Event::PadOff(1), Event::PadOff(3), Event::Button("BUTTON_SHIFT", false)],
        "pads by number, then buttons in press order, then strip fingers by slot",
    );
    let Event::Touch(slot, kind, pos) = up[3] else { panic!("the strip release is a Touch, got {:?}", up[3]) };
    assert_eq!((slot, kind), (0, 2), "the strip finger releases");
    assert!((pos - 0.5).abs() < 1e-6, "the release reports where the finger was: {pos}");
    panel.release_all();
    assert_eq!(panel.take(), Vec::new(), "release_all clears: a second call emits nothing");
}

#[test]
fn a_touch_strip_drag_emits_touch_positions() {
    let strip = mk3_layout::control("strip").expect("strip is in the table");
    let at = |frac: f32| egui::pos2(strip.rect.min.x + strip.rect.width() * frac, strip.rect.center().y);
    let mut panel = Panel::default();
    panel.pointer_down(0, at(0.25), None);
    let down = panel.take();
    assert_eq!(down.len(), 1, "one event for the touch");
    let Event::Touch(finger, kind, pos) = down[0] else { panic!("a strip touch is a Touch, got {:?}", down[0]) };
    assert_eq!((finger, kind), (0, 0), "the first strip touch is finger 0, touched");
    assert!((pos - 0.25).abs() < 1e-6, "pos {pos} is where the finger landed");
    panel.pointer_move(0, at(0.75));
    let moved = panel.take();
    assert_eq!(moved.len(), 1, "one event for the move");
    let Event::Touch(finger, kind, pos) = moved[0] else { panic!("a strip move is a Touch, got {:?}", moved[0]) };
    assert_eq!((finger, kind), (0, 1), "the same finger, moved");
    assert!((pos - 0.75).abs() < 1e-6, "pos {pos} follows the finger");
    panel.pointer_up(0);
    let up = panel.take();
    assert_eq!(up.len(), 1, "one event for the lift");
    let Event::Touch(finger, kind, pos) = up[0] else { panic!("a strip lift is a Touch, got {:?}", up[0]) };
    assert_eq!((finger, kind), (0, 2), "the same finger, released");
    assert!((pos - 0.75).abs() < 1e-6, "the release reports where the finger was");
}

#[test]
fn a_finger_on_a_held_control_does_not_disturb_the_first() {
    let mut panel = Panel::default();
    panel.pointer_down(0, center("pad1"), None);
    panel.pointer_down(1, center("pad1"), None);
    assert!(
        matches!(panel.take().as_slice(), [Event::PadOn(1, _), Event::PadOn(1, _)]),
        "both fingers press: two PadOns, and the second neither clears nor replaces the first"
    );
    panel.pointer_up(0);
    assert_eq!(panel.take(), vec![Event::PadOff(1)], "lifting the first releases once");
    // The second finger still holds pad 1.
    panel.pointer_move(1, center("pad1") + egui::vec2(0.0, 20.0));
    assert!(matches!(panel.take().as_slice(), [Event::PadPressure(1, _)]), "the second finger still tracks pad 1 after the first lifted");
    panel.pointer_up(1);
    assert_eq!(panel.take(), vec![Event::PadOff(1)], "the second lift releases again");
}

#[test]
fn gestures_keep_the_down_control() {
    let mut panel = Panel::default();
    // A pad drag that wanders onto another pad still reports the pad it started on.
    panel.pointer_down(0, center("pad1"), None);
    panel.take();
    panel.pointer_move(0, center("pad16"));
    assert!(matches!(panel.take().as_slice(), [Event::PadPressure(1, _)]), "the wandered drag reports pad 1, not the pad it moved onto");
    // A knob drag far past its own rect still turns the knob it started on.
    panel.pointer_down(1, center("knob2"), None);
    panel.take();
    panel.pointer_move(1, center("knob2") + egui::vec2(0.0, -100.0));
    let events = panel.take();
    assert!(!events.is_empty(), "the drag turns something");
    assert!(
        events.iter().all(|e| matches!(e, Event::Knob(1, _))),
        "every turn names knob 2 (index 1), not whatever is under the finger now: {events:?}"
    );
    assert!(events.iter().all(|e| matches!(e, Event::Knob(_, inc) if *inc > 0.0)), "up is clockwise: {events:?}");
    // A button released nowhere still releases the button it started on.
    panel.pointer_down(2, center("BUTTON_SHIFT"), None);
    assert_eq!(panel.take(), vec![Event::Button("BUTTON_SHIFT", true)], "down presses the button it landed on");
    panel.pointer_move(2, egui::pos2(mk3_layout::WIDTH - 8.0, mk3_layout::HEIGHT - 8.0));
    panel.pointer_up(2);
    assert_eq!(panel.take(), vec![Event::Button("BUTTON_SHIFT", false)], "up names the down button, not the gap the finger moved to");
}

#[test]
fn a_re_down_releases_the_old_gesture() {
    let mut panel = Panel::default();
    panel.pointer_down(0, center("pad1"), None);
    assert!(matches!(panel.take().as_slice(), [Event::PadOn(1, _)]), "pad 1 presses");
    // No lift: the finger lands on pad 2. Pad 1 releases first, then pad 2 presses.
    panel.pointer_down(0, center("pad2"), None);
    assert!(
        matches!(panel.take().as_slice(), [Event::PadOff(1), Event::PadOn(2, _)]),
        "the old pad releases before the new one presses: no orphaned PadOn"
    );
    panel.pointer_up(0);
    assert_eq!(panel.take(), vec![Event::PadOff(2)], "the lift releases pad 2; pad 1 is not orphaned");
    // Same for a button: a re-down elsewhere releases the held button first.
    panel.pointer_down(1, center("BUTTON_SHIFT"), None);
    assert_eq!(panel.take(), vec![Event::Button("BUTTON_SHIFT", true)], "shift presses");
    panel.pointer_down(1, center("pad3"), None);
    assert!(
        matches!(panel.take().as_slice(), [Event::Button("BUTTON_SHIFT", false), Event::PadOn(3, _)]),
        "shift releases before pad 3 presses: no stuck light"
    );
    panel.pointer_up(1);
    panel.pointer_up(1);
    assert_eq!(panel.take(), vec![Event::PadOff(3)], "the lift releases pad 3");
}

/// A frame the docked host is shown: fixed LEDs, group 3's route.
fn host_frame(leds: deckard_mk3::leds::Leds, screens: Option<(u64, crate::mk3_io::ScreenFrame)>) -> crate::Mk3Out {
    crate::Mk3Out {
        route: crate::mk3_io::PadRoute {
            play: true,
            group: 3,
            keys: None,
            chords: None,
            velocity: None,
            scaling: 0,
            fixed: 100,
            touches: [deckard_model::pad_touch::PadTouch::default(); 16],
            base_keys: [crate::mk3_io::PAD_PITCH; 16],
        },
        leds,
        screens,
        turns: Vec::new(),
    }
}

#[test]
fn the_docked_host_returns_pointer_events_as_mk3_events() {
    let mut host = crate::onscreen_mk3::Host::default();
    host.panel.pointer_down(0, center("pad1"), None);
    host.show(&host_frame(deckard_mk3::leds::Leds::default(), None));
    let events = host.events();
    assert!(matches!(events.as_slice(), [Event::PadOn(1, _)]), "pointer down in pad 1's rect drains as one PadOn(1, _): {events:?}");
    assert_eq!(host.events(), Vec::new(), "a second drain is empty");
}

#[test]
fn the_docked_host_retains_the_last_frame() {
    let mut host = crate::onscreen_mk3::Host::default();
    assert!(host.last.is_none(), "no frame yet");
    let px = vec![[1, 2, 3, 255]; 4];
    host.show(&host_frame(
        deckard_mk3::leds::Leds::default(),
        Some((7, crate::mk3_io::ScreenFrame::Pixels(std::sync::Arc::new(px.clone())))),
    ));
    assert_eq!(
        host.last.as_ref().and_then(|o| o.screens.as_ref().map(|(n, f)| (*n, f.clone().into_pixels()))),
        Some((7, px.clone())),
        "show retains the frame's screens"
    );
    host.show(&host_frame(deckard_mk3::leds::Leds::default(), None));
    assert_eq!(
        host.last.as_ref().and_then(|o| o.screens.as_ref().map(|(n, f)| (*n, f.clone().into_pixels()))),
        Some((7, px)),
        "a frame without screens keeps the retained screens"
    );
}

#[test]
fn the_docked_host_wants_frames_only_while_a_led_flashes() {
    let mut host = crate::onscreen_mk3::Host::default();
    assert!(!host.wants_frames(), "no frame yet: no repaint asked");
    let mut steady = deckard_mk3::leds::Leds::default();
    assert!(steady.set("LED_PAD_1", 17 * 4 + 2), "white, bright, steady");
    host.show(&host_frame(steady, None));
    assert!(!host.wants_frames(), "a steady LED needs no repaint");
    let mut flashing = deckard_mk3::leds::Leds::default();
    assert!(flashing.set("LED_PAD_1", 17 * 4 + 3), "white, dim flash");
    host.show(&host_frame(flashing, None));
    assert!(host.wants_frames(), "a flashing LED asks for frames");
}

/// Two touch fingers hold two pads: per-finger identity survives the painter's
/// forwarding, so the second finger holds its own control instead of re-downing
/// finger 0 (which would release the first pad). Screen coords are table coords
/// here: scale 1 from the origin, landscape.
#[test]
fn two_touch_fingers_hold_two_pads() {
    use crate::onscreen_mk3::Host;
    use eframe::egui::{TouchId, TouchPhase};
    let mut host = Host::default();
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(mk3_layout::WIDTH, mk3_layout::HEIGHT));
    let pad = |id| mk3_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect.center();
    host.forward_touches(rect, 1.0, &[(TouchId(1), TouchPhase::Start, pad("pad1"), None)]);
    assert_eq!(host.events(), vec![Event::PadOn(1, 0.8)], "the first finger holds pad 1");
    host.forward_touches(rect, 1.0, &[(TouchId(2), TouchPhase::Start, pad("pad2"), None)]);
    assert_eq!(host.events(), vec![Event::PadOn(2, 0.8)], "the second finger holds its own pad, not finger 0's re-down");
    host.forward_touches(rect, 1.0, &[(TouchId(1), TouchPhase::End, pad("pad1"), None)]);
    assert_eq!(host.events(), vec![Event::PadOff(1)], "lifting one finger releases only its pad");
    host.forward_touches(rect, 1.0, &[(TouchId(2), TouchPhase::End, pad("pad2"), None)]);
    assert_eq!(host.events(), vec![Event::PadOff(2)], "the held pad releases on its own lift");
}

/// A turn is remembered for the moment it happens, and it knows which way: a drag up turns
/// clockwise, a drag down anticlockwise. That is all the panel has to show for an endless encoder.
#[test]
fn a_turn_is_remembered_and_knows_its_direction() {
    let mut panel = Panel::default();
    assert!(panel.turning(0).is_none(), "a knob at rest is not turning");

    // Up: clockwise, so the right-hand chase.
    panel.pointer_down(0, center("knob1"), None);
    panel.pointer_move(0, center("knob1") + egui::vec2(0.0, -20.0));
    let up = panel.turning(0).expect("a turned knob remembers its turn");
    assert_eq!(up.dir, 1, "a drag up turns clockwise");
    assert!(up.at.elapsed().as_secs() < 5, "the turn is stamped when it happened");
    panel.pointer_up(0);

    // Down: anticlockwise, so the left-hand chase.
    panel.pointer_down(0, center("knob2"), None);
    panel.pointer_move(0, center("knob2") + egui::vec2(0.0, 20.0));
    assert_eq!(panel.turning(1).expect("a turned knob remembers its turn").dir, -1, "a drag down turns anticlockwise");
    // And only that knob: a neighbour is untouched.
    assert!(panel.turning(2).is_none(), "knob 3 was never turned");
}

/// One disc, two gestures: a drag turns it, a touch that turns nothing is a press. Both are decided
/// on release, because claiming the press on the way down would steal every drag that follows.
#[test]
fn the_wheel_turns_when_dragged_and_presses_when_tapped() {
    let mut panel = Panel::default();

    // The grip: on the disc, off its centre — which is where a hand lands on a wheel.
    let grip = center("jog");
    panel.pointer_down(0, grip, None);
    assert_eq!(panel.take(), Vec::new(), "putting a finger down is not a press");
    panel.pointer_move(0, grip + egui::vec2(0.0, -40.0));
    let turned = panel.take();
    assert!(turned.iter().any(|e| matches!(e, Event::Wheel(_))), "a drag turns it: {turned:?}");
    panel.pointer_up(0);
    assert!(!panel.take().iter().any(|e| matches!(e, Event::Button("BUTTON_WHEEL", _))), "a turn is not also a press");

    panel.pointer_down(0, grip, None);
    panel.pointer_up(0);
    let tapped = panel.take();
    assert!(
        tapped.iter().any(|e| matches!(e, Event::Button("BUTTON_WHEEL", true)))
            && tapped.iter().any(|e| matches!(e, Event::Button("BUTTON_WHEEL", false))),
        "a tap presses and releases: {tapped:?}"
    );
}

/// The wheel's four lights are its four direction buttons: the dot you can see is the thing you can
/// click, and the hit area is that dot with room around it.
#[test]
fn each_direction_is_its_own_led_dot() {
    for (id, side) in
        [("BUTTON_WHEEL_UP", "up"), ("BUTTON_WHEEL_DOWN", "down"), ("BUTTON_WHEEL_LEFT", "left"), ("BUTTON_WHEEL_RIGHT", "right")]
    {
        let dot = center(id);
        let hit = crate::mk3_layout::at(dot).unwrap_or_else(|| panic!("{side} dot is a control"));
        assert_eq!(hit.id, id, "the {side} dot is the {side} button");
        // And the dot is far smaller than the ring it sits on: a press is a dot, a turn is the disc.
        let jog = center("jog");
        assert!((dot - jog).length() > 40.0, "{side} sits out on the ring, not in the middle");
    }
}

/// The keyboard's SHIFT is the controller's only while the pointer is over that panel, and never
/// past a lost window: the app uses SHIFT for its own gestures everywhere else, and a modifier that
/// sticks would change the meaning of every press after it.
#[test]
fn the_keyboards_shift_is_the_panels_only_over_it() {
    use crate::onscreen_mk3_paint::key_shift;
    assert!(key_shift(true, true, true), "hovered, focused, held: the panel holds SHIFT");
    assert!(!key_shift(false, true, true), "the pointer elsewhere: the app's own shift, not the panel's");
    assert!(!key_shift(true, false, true), "an unfocused window cannot hold a modifier");
    assert!(!key_shift(true, true, false), "released");
}

/// And holding it is the same event a press sends, so nothing downstream can tell the difference.
#[test]
fn the_panels_shift_is_its_own_button() {
    let mut panel = Panel::default();
    panel.set_shift(true);
    assert_eq!(panel.take(), vec![Event::Button("BUTTON_SHIFT", true)]);
    panel.set_shift(false);
    assert_eq!(panel.take(), vec![Event::Button("BUTTON_SHIFT", false)]);
}

/// The wire carries what is showing: a fresh knob's turn with its age, never a
/// stale one and never a slot no control owns.
#[test]
fn fresh_turns_keep_what_is_showing() {
    use crate::onscreen_mk3::{Turn, fresh_turns};
    use std::time::{Duration, Instant};
    let now = Instant::now();
    let mut turning: [Option<Turn>; 16] = [None; 16];
    turning[0] = Some(Turn { dir: 1, at: now - Duration::from_millis(10), phase: 90.0, speed: 400.0 });
    turning[1] = Some(Turn { dir: -1, at: now - Duration::from_millis(1000), phase: 45.0, speed: 100.0 });
    turning[15] = Some(Turn { dir: 1, at: now, phase: 0.0, speed: 0.0 });
    let fresh = fresh_turns(&turning, now);
    assert_eq!(fresh.len(), 1, "only the fresh knob survives");
    assert_eq!(fresh[0].id, "knob1", "slot 0 is the first knob");
    assert_eq!(fresh[0].dir, 1, "the snapshot keeps the direction");
    assert_eq!(fresh[0].phase, 90.0, "the snapshot keeps the angle");
    assert_eq!(fresh[0].speed, 400.0, "the snapshot keeps the speed");
    assert_eq!(fresh[0].age_ms, 10, "the snapshot keeps the age");
}

/// A tap on MUTE, let go, and a second one: the second presses display button 1 while it
/// holds MUTE, the hardware's pin. A third tap is a plain press again.
#[test]
fn a_double_tap_on_mute_presses_the_pin() {
    let mut panel = Panel::default();
    let tap = |panel: &mut Panel| {
        panel.pointer_down(0, center("BUTTON_MUTE"), None);
        panel.pointer_up(0);
        panel.take()
    };
    let (mute, pin) = ("BUTTON_MUTE", "BUTTON_SCREEN_1");
    assert_eq!(tap(&mut panel), vec![Event::Button(mute, true), Event::Button(mute, false)], "one tap is a press");
    assert_eq!(
        tap(&mut panel),
        vec![Event::Button(mute, true), Event::Button(pin, true), Event::Button(pin, false), Event::Button(mute, false)],
        "the second pins while MUTE is held"
    );
    assert_eq!(tap(&mut panel), vec![Event::Button(mute, true), Event::Button(mute, false)], "a third starts over");
}

/// Only a quick second tap on the same pinnable button pins: a slow one, another button
/// between, or a button whose page doesn't pin is a press.
#[test]
fn only_a_quick_tap_on_the_same_pinnable_button_pins() {
    use crate::onscreen_mk3::pin_tap::{WINDOW, double};
    let t = std::time::Instant::now();
    let mut last = None;
    assert!(!double(&mut last, "BUTTON_SOLO", t));
    assert!(double(&mut last, "BUTTON_SOLO", t + WINDOW / 2), "quick");
    assert!(!double(&mut last, "BUTTON_SOLO", t + WINDOW), "starts over");
    assert!(!double(&mut last, "BUTTON_SOLO", t + WINDOW * 3), "slow");
    assert!(!double(&mut last, "BUTTON_MUTE", t + WINDOW * 3), "another button");
    assert!(!double(&mut last, "BUTTON_PLAY", t + WINDOW * 3), "a button between");
    assert!(!double(&mut last, "BUTTON_MUTE", t + WINDOW * 3), "isn't a double");
    let mut last = None;
    assert!(!double(&mut last, "BUTTON_PLAY", t) && !double(&mut last, "BUTTON_PLAY", t), "PLAY has no page to pin");
}

/// With one pointer, through DECKARD's controller layer: a double-tap on MUTE keeps the
/// mute page, so pad taps mute sounds; a double-tap again takes the pin off.
#[test]
fn one_pointer_mutes_sounds_after_a_double_tap() {
    let mut app = crate::App::default();
    app.new_project();
    app.settings.controller = crate::settings::ControllerChoice::Deckard;
    let mut panel = Panel::default();
    // The app handles what the panel sent after the taps, so a double-tap stays inside
    // the panel's window however slow the app is to handle each tap (a busy CI runner).
    // (What the controller layer saw: each event, the page after it and the pins, for
    // the assertions' messages.)
    let seen = std::cell::RefCell::new(Vec::<String>::new());
    let handle = |app: &mut crate::App, panel: &mut Panel| {
        for e in std::iter::once(Vec::new()).chain(panel.take().into_iter().map(|e| vec![e])) {
            let mut requests = Vec::new();
            let what = format!("{e:?}");
            app.mk3_events(e, &mut requests);
            let asked = requests.len();
            app.handle(requests);
            seen.borrow_mut().push(format!("{what} ({asked} requests) -> {:?} pinned {:?}", app.surface.screen(), app.surface.pinned()));
        }
    };
    let tap = |panel: &mut Panel, id: &str| {
        panel.pointer_down(0, center(id), None);
        panel.pointer_up(0);
    };
    let run = |app: &mut crate::App, panel: &mut Panel, id: &str| {
        tap(panel, id);
        handle(app, panel);
    };
    let double = |app: &mut crate::App, panel: &mut Panel, id: &str| {
        tap(panel, id);
        tap(panel, id);
        handle(app, panel);
    };
    let muted = |app: &crate::App, s: usize| app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[s].muted;
    run(&mut app, &mut panel, "BUTTON_MUTE");
    run(&mut app, &mut panel, "pad1");
    assert!(!muted(&app, 0), "one tap and let go: the pad plays, mutes nothing");
    double(&mut app, &mut panel, "BUTTON_MUTE");
    run(&mut app, &mut panel, "pad1");
    run(&mut app, &mut panel, "pad2");
    assert!(
        muted(&app, 0) && muted(&app, 1),
        "pinned: each pad tap mutes its sound ({}; controller: {:?})\n{}",
        app.status,
        app.settings.controller,
        seen.borrow().join("\n")
    );
    run(&mut app, &mut panel, "pad2");
    assert!(!muted(&app, 1), "and unmutes it");
    // Double-tap again: unpinned, and the pads play again.
    std::thread::sleep(crate::onscreen_mk3::pin_tap::WINDOW);
    double(&mut app, &mut panel, "BUTTON_MUTE");
    run(&mut app, &mut panel, "pad3");
    assert!(!muted(&app, 2), "unpinned: a pad plays");
}

/// A double-tap on SHIFT keeps it held: no release on the way up, so a pad or button
/// tapped after it is a SHIFT combination. The next tap on SHIFT lets it go, and a panel
/// that lets go of everything lets go of it too.
#[test]
fn a_double_tap_on_shift_keeps_it_held() {
    let mut panel = Panel::default();
    let shift = "BUTTON_SHIFT";
    let tap = |panel: &mut Panel, id: &str| {
        panel.pointer_down(0, center(id), None);
        panel.pointer_up(0);
        panel.take()
    };
    assert_eq!(tap(&mut panel, shift), vec![Event::Button(shift, true), Event::Button(shift, false)], "one tap is a press");
    assert_eq!(tap(&mut panel, shift), vec![Event::Button(shift, true)], "the second holds it");
    assert_eq!(tap(&mut panel, "pad1"), vec![Event::PadOn(1, 0.8), Event::PadOff(1)], "a pad, while SHIFT is held");
    assert_eq!(tap(&mut panel, shift), vec![Event::Button(shift, false)], "the next tap lets it go");
    assert_eq!(tap(&mut panel, shift), vec![Event::Button(shift, true), Event::Button(shift, false)], "and it's a plain press again");
    assert_eq!(tap(&mut panel, shift), vec![Event::Button(shift, true)], "a second tap holds it again");
    panel.release_all();
    assert_eq!(panel.take(), vec![Event::Button(shift, false)], "letting go of everything lets go of SHIFT");
}

/// The side drawer's keys hold their buttons together, so one pointer reaches SHIFT +
/// ERASE + pad: each key holds until it's tapped again, in the drawer or on the panel.
#[test]
fn drawer_keys_hold_buttons_together() {
    let (shift, erase) = ("BUTTON_SHIFT", "BUTTON_TRANSPORT_ERASE");
    let mut panel = Panel::default();
    panel.set_held(shift, true);
    panel.set_held(erase, true);
    panel.set_held(erase, true);
    assert_eq!(panel.take(), vec![Event::Button(shift, true), Event::Button(erase, true)], "held once each");
    panel.pointer_down(0, center("pad1"), None);
    panel.pointer_up(0);
    assert_eq!(panel.take(), vec![Event::PadOn(1, 0.8), Event::PadOff(1)], "a pad, with both held");
    panel.pointer_down(0, center(erase), None);
    panel.pointer_up(0);
    assert_eq!(panel.take(), vec![Event::Button(erase, false)], "ERASE on the panel lets it go");
    assert!(panel.is_held(shift) && !panel.is_held(erase));
    panel.set_held(shift, false);
    assert_eq!(panel.take(), vec![Event::Button(shift, false)]);
    // Every key is a button on the panel.
    for (id, _) in crate::onscreen_mk3::drawer::MK3_KEYS {
        assert!(crate::mk3_layout::control(id).is_some() || id == "BUTTON_WHEEL", "{id} is on the MK3");
    }
}
