use std::time::Duration;

use crate::surface_pace::screen_gap;

/// The appliance's loop runs every 16 ms: a gap as long as that or longer skips every
/// other frame (30 a second on the Maschine+, measured 2026-12-18).
#[test]
fn the_maschine_plus_screens_keep_up_with_every_frame() {
    assert!(screen_gap(true) < Duration::from_millis(16));
}

/// Over USB the MK3's screens take ~38 pictures a second: they keep their gap.
#[test]
fn usb_screens_keep_their_gap() {
    assert_eq!(screen_gap(false), Duration::from_millis(20));
}
