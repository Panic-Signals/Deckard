//! The one LED colour table: what a script's `LEDColors` index looks like on both panels.
//!
//! The MK3 and the Jam name their colours from the same seventeen indices — 1 red … 17 white, the
//! theme's `LEDColors` order — so on a controller with both plugged in, `colour 3` has to be the
//! same orange on both glasses. One table, then: [`crate::mk3_lights`] reads it for the MK3's
//! packed palette byte and [`crate::jam_lights`] for the Jam's, and neither keeps a copy of its own.
//!
//! The table is the **app's** ([`crate::layout::PALETTE`]), not the hardware's. These panels are a
//! picture of DECKARD, so a group's button is the same orange as the group's bar in the arranger,
//! and the same orange again wherever the scripts draw it on the MK3's screens — one colour, one
//! table, across the window and both panels.
//!
//! The hardware keeps its own list. A real MK3 receives the same index and lights its `LEDColors`
//! table from it ([`deckard_mk3::leds::PALETTE`]), which is the glass's business and is where that
//! table still lives: the two are different colour spaces, index 9 a cyan on screen and a blue on
//! the glass, and reading the app's index through the device's table is what made an on-screen
//! cyan group light blue.
//!
//! [`crate::led_palette_tests`] parses `crates/surface/lua/themes/maschine.lua` and pins it to this
//! table, so the scripts' idea of colour 9 is the app's too.

/// The app's palette: 16 colours and white, as the window draws them.
pub(crate) use crate::layout::PALETTE;

/// How hard a dim light drives against a full one: a little under half, far enough from full to read
/// as dim on a small cap and close enough that a dim colour still shows its hue.
pub(crate) const DIM_DRIVE: f32 = 0.45;

/// The near-black the light is mixed into when it is dim: the panels' own moulding. Both panels mix
/// into it by [`DIM_DRIVE`], so the same index at the same shade is the same light on either — the
/// MK3's group buttons sat darker than the Jam's beside them while each did its own arithmetic.
pub(crate) const DIM_MOULDING: [u8; 3] = [0x28, 0x26, 0x24];
