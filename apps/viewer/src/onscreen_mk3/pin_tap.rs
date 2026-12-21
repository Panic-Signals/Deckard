//! A double-tap pins a held page, for a pointer that can't hold one button and press
//! another (a mouse, or a touchscreen macOS reads as one). MUTE, SOLO, SELECT, PATTERN,
//! SCENE, EVENTS, NOTE REPEAT and FOLLOW show a page while held (global.lua's `HOLD`),
//! and display button 1 pins it, as on the hardware:
//! the second tap of a double-tap presses display button 1 while that tap holds the
//! button, so the scripts pin (or unpin) it exactly as two fingers would. SHIFT, ERASE,
//! VARIATION and MACRO have no page: a double-tap keeps them held until the next tap on
//! them.

use std::time::{Duration, Instant};

/// The buttons whose held pages pin.
pub(crate) const PINNABLE: [&str; 8] = [
    "BUTTON_MUTE",
    "BUTTON_SOLO",
    "BUTTON_SELECT",
    "BUTTON_PATTERN",
    "BUTTON_SCENE",
    "BUTTON_EVENTS",
    "BUTTON_NOTE_REPEAT",
    "BUTTON_FOLLOW",
];

/// The buttons a double-tap keeps held.
pub(crate) const LATCHING: [&str; 4] = ["BUTTON_SHIFT", "BUTTON_TRANSPORT_ERASE", "BUTTON_VARIATION", "BUTTON_MACRO"];

/// The display button that pins the page shown.
pub(crate) const PIN: &str = "BUTTON_SCREEN_1";

/// Two taps closer together than this are a double-tap.
pub(crate) const WINDOW: Duration = Duration::from_millis(400);

/// A press of `id` at `now`: whether it's the second tap of a double-tap on a pinnable
/// button or one that latches. `last` is the panel's last pinnable tap; a double-tap clears it, so a third
/// tap starts over rather than undoing the pin.
pub(crate) fn double(last: &mut Option<(&'static str, Instant)>, id: &'static str, now: Instant) -> bool {
    if !PINNABLE.contains(&id) && !LATCHING.contains(&id) {
        *last = None;
        return false;
    }
    twice(last, id, now)
}

/// A press of `id` at `now`: whether it's a second tap on it, within [`WINDOW`]. The
/// Jam's panel asks this of the buttons it holds.
pub(crate) fn twice(last: &mut Option<(&'static str, Instant)>, id: &'static str, now: Instant) -> bool {
    let again = last.is_some_and(|(was, at)| was == id && now.saturating_duration_since(at) < WINDOW);
    *last = if again { None } else { Some((id, now)) };
    again
}
