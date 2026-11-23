//! One light function for every Jam surface, and nothing else.
//!
//! The controller scripts report each LED as one hardware byte ([`deckard_jam::deckard::leds`]), and the
//! on-screen panel and any served page must show the same light from it, so neither decodes a
//! byte itself: both call here. `None` means dark — a painter draws an unlit control, never a
//! panic — and an id the table does not have is dark for the same reason.
//!
//! What the Jam lights, and how each bank's byte reads:
//! - the eight scene buttons, the 64 matrix cells and the eight group buttons sit on the packed
//!   palette bank: NI's colour index, 1-based on the wire (1 red … 17 white), and a level where 1
//!   is half-lit, 2 and 3 are full, and 0 — the table's `faint` — is drawn dark here (see
//!   [`from_palette`] for why that is a decode choice, not a measurement);
//! - every other drawn button sits on the brightness bank: 7-bit linear, 0 is off;
//! - the eight strips are level rows on their own bank: eleven palette bytes each, bottom segment
//!   first on the wire (`deckard_jam::map`'s `BOTTOM_FIRST`) and served top segment first, the
//!   order both painters draw, so a row and a matrix cell decode through the same palette;
//! - the encoder's push has no LED (no bank names one), and the two level meters' VU segments are
//!   deliberately unnamed in [`deckard_jam::deckard::leds`], so both stay dark. Neither is a source this
//!   module may invent: a dark meter is the honest picture of a controller nobody reports a level
//!   for.
//!
//! A byte on this controller carries no flash bit. The MK3's packed palette byte is a colour
//! index plus a *brightness and flash* pair, and its pads and group buttons ignore the flash
//! because the hardware holds a selection steady; the Jam's low two bits are one shade code with
//! no flash position in it (`1` half-lit, `2` and `3` full, `0` the table's `faint`, drawn dark
//! here — see [`from_palette`] and
//! [`crate::jam_lights_tests`]'s `a_byte_is_one_steady_light_never_a_pulse`), so the analogues of
//! the MK3's pads and group buttons — the 64 matrix cells and the eight group buttons — are steady
//! by construction and no control on this panel ever pulses. Nothing here is time-dependent: one
//! byte, one light.
//!
//! The palette is the app's ([`crate::led_palette::PALETTE`], which is [`crate::layout::PALETTE`]),
//! the one table the window, both panels and the scripts' screens read: a group button on the screen
//! is the same colour as that group's bar in the arranger, and the same on the MK3 beside it. It is
//! not the hardware's `LEDColors` table ([`deckard_mk3::leds::PALETTE`], where that table still
//! lives for the device path): these panels are a picture of the app, not an imitation of the glass,
//! and reading the app's index through the device's table painted a cyan group blue.

use crate::led_palette::PALETTE;
use crate::onscreen_jam::{hid_name, strip_index};
use deckard_jam::deckard::leds::{self, Leds};
use deckard_jam::map::{METER_HEIGHT, METER_LEDS};

/// How hard a dim LED drives against a full one. The number is [`crate::led_palette::DIM_DRIVE`]'s,
/// shared with the MK3: the same index at the same shade is the same light on both panels.
pub const DIM_DRIVE: f32 = crate::led_palette::DIM_DRIVE;

/// The colour a level-only LED shows when its own is white: the brightness bank names no hue, and
/// most of the glass is white-backlit.
pub const SINGLE: [u8; 3] = [0xdd, 0xdd, 0xdd];

/// The colour a one-colour LED is *made* of, where the glass is not white. The brightness bank names
/// no hue, so a level byte cannot say green or red — but the LED under PLAY is green and the one
/// under REC is red, and they light that way whatever the level. Painting every level LED white is
/// what made a lit PLAY look like a lit SHIFT.
fn single(id: &str) -> [u8; 3] {
    match id {
        "BUTTON_PLAY" => crate::led_palette::PALETTE[6],
        "BUTTON_RECORD" => crate::led_palette::PALETTE[0],
        // IN 1's LED is the cool one the cap's old tint was standing in for: blue, not white.
        "BUTTON_IN1" => crate::led_palette::PALETTE[10],
        _ => SINGLE,
    }
}

/// One control's light: the colour the glass shows and how hard it drives, `0..=1`. The drive is
/// the cap's glow and how far it mixes toward the LED, so a painter never re-derives brightness
/// from a byte.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Light {
    /// The colour, straight from the palette or the single white.
    pub rgb: [u8; 3],
    /// How hard the LED drives, `0..=1`: full for a bright colour and a bright button, dim for a
    /// dim one.
    pub drive: f32,
}

/// The light a packed palette byte is, or `None` when the byte names no colour: colour index 0 is
/// black at every shade, and shade 0 is the table's `faint`, which this panel draws dark (see the
/// shade note below — the rig has not measured what faint looks like on the glass).
/// The index is 1-based on the wire — palette slot 0 is black — so it leads straight into the
/// theme's colour table, and an index past the table clamps to white rather than wrapping.
pub fn from_palette(byte: u8) -> Option<Light> {
    let shade = byte & 3;
    if shade == 0 {
        return None;
    }
    let slot = usize::from(byte >> 2).checked_sub(1)?;
    // Shades 2 and 3 are the same drive. The palette's shades run faint, half, full and a paler
    // full (`docs/jam-usb.md`): the third entry is already full brightness, so a *bright* request
    // drives full either way — the scripts' `true` is shade 2, the surface's `LS_BRIGHT` is
    // `deckard_jam::deckard::leds`' level 3 — and only shade 1 is the half-lit one. Reading 2 as
    // dim left every selected light at [`DIM_DRIVE`] (the rig round's "selected pattern lit, not
    // bright").
    //
    // Shade 0 is the odd one: the table calls it `faint` and the scripts do send it (an empty
    // scene or group slot, and some pad lights), yet it has always decoded to dark here, and the
    // SONG round fixed the one place it showed by asking for `dim` instead. Whether the glass
    // shows a faint light at all is a rig question, so this stays dark until one measures it —
    // with a drive, not with `None`, if it turns out the LED does glow.
    Some(Light { rgb: PALETTE[slot.min(16)], drive: if shade >= 2 { 1.0 } else { DIM_DRIVE } })
}

/// The light a brightness-bank byte is: 0 is off, and the byte is the drive itself.
fn from_level(byte: u8, id: &str) -> Option<Light> {
    if byte == 0 {
        return None;
    }
    Some(Light { rgb: single(id), drive: (f32::from(byte) / f32::from(leds::BRIGHT)).clamp(0.0, 1.0) })
}

/// The two LEDs at the top of each meter bar are red on the glass; the six below them are white.
///
/// The scripts cannot say this. `light_meters` sends the same `1` for every lit segment (`led <= count
/// and 1 or 0`), so the byte carries no colour at all — the colour is a property of the *hardware*,
/// like PLAY's green or REC's red, and the panel is what knows it. Painting every segment white is why
/// the meters never showed their peak: a bar that fills white to the top reads as loudness, not as
/// clipping, and the top two pips are exactly where a meter says "into the red".
pub const METER_RED_FROM_TOP: usize = 2;

/// The light one meter segment is: on or off, never a ramp — and red at the top of the bar.
///
/// The meter is a count of segments, not a brightness: `light_meters` puts a level on the dB scale,
/// turns it into `count` LEDs and sends `1` for each lit one. Reading that `1` as a level of one in 127
/// is why the meters looked dead while the app was driving them — every lit segment came out at 0.8% of
/// the white. Any non-zero byte is therefore a lit segment at full; the byte's *presence* is the light,
/// and `at` — the segment's place from the top of the bar — is the colour.
fn from_meter(byte: u8, at: usize) -> Option<Light> {
    if byte == 0 {
        return None;
    }
    let rgb = match at < METER_RED_FROM_TOP {
        true => crate::led_palette::PALETTE[0],
        false => SINGLE,
    };
    Some(Light { rgb, drive: 1.0 })
}

/// Whether a decoded name is on the palette bank: the tops, the matrix and the groups. A name on
/// neither bank has no light at all, which is how the encoder's push comes out dark.
fn palette_bank(name: &str) -> bool {
    leds::MATRIX_LEDS.iter().any(|(led, _)| *led == name)
}

/// The frame at Preferences' LED brightness: the brightness bank dims, the colour banks keep their
/// colours (the palette has no dimmer) — the surface model's twin of the wire
/// [`deckard_jam::Leds::scaled`], so a frame is scaled one way whichever model it is in, and once.
pub(crate) fn scaled(frame: &Leds, level: u8) -> Leds {
    let mut out = frame.clone();
    if level >= 100 {
        return out;
    }
    for b in &mut out.buttons[1..] {
        if *b != 0 {
            *b = (u16::from(*b) * u16::from(level)).div_ceil(100).max(1) as u8;
        }
    }
    out
}

/// The light control `id` shows this frame, or `None` when it is dark or has no light of its own.
/// [`crate::jam_layout::control`] is the gate, so an id the panel does not draw is dark rather than
/// a panic, and [`hid_name`] names the LED the same way the press is named: one table for both.
pub fn control(leds: &Leds, id: &str) -> Option<Light> {
    crate::jam_layout::control(id)?;
    let name = hid_name(id)?;
    let byte = leds.get(name)?;
    if palette_bank(name) { from_palette(byte) } else { from_level(byte, id) }
}

/// One of the two stereo VU meters this frame: eight segments, **top first** as the panel draws them,
/// or `None` when `column` is not 0 or 1.
///
/// The meters are the tail of the button bank (offsets 37 and 45 in report 0x80), which
/// [`deckard_jam::deckard::leds`] leaves unnamed because no name is what a script needs: it sets them
/// by column and segment (`deckard.meter`), and the scripts here drive them from
/// `master_meter`/the focused group/the inputs/the cue bus, chosen by MST, GRP, IN 1, IN 2 and CUE.
/// LED 1 is the bottom of the column, so the row comes back reversed — the panel fills upward.
pub fn meter(leds: &Leds, column: usize) -> Option<[Option<Light>; METER_HEIGHT]> {
    if column > 1 {
        return None;
    }
    Some(std::array::from_fn(|at| {
        let offset = 1 + METER_LEDS + column * METER_HEIGHT + (METER_HEIGHT - 1 - at);
        // `at` counts from the top of the bar, which is where the red starts: the payload counts
        // from the bottom, so the offset reverses it.
        from_meter(leds.buttons[offset], at)
    }))
}

/// A strip's eleven segment lights this frame, top segment first, or `None` when `id` is not a
/// strip. The row is the hardware's own: eleven segments, and a segment no script lit is dark.
///
/// Bank 0x82 numbers a segment from the *bottom*: `crates/jam/src/map.rs`'s `BOTTOM_FIRST` is
/// true, so the payload's first byte is the lowest segment, and MJ1's `LED_TS_*01` — the scripts'
/// `strip_led(n, 1, …)`, which is the one `maschine_jam`'s level rows fill from — names that same
/// bottom one. A row handed out here is top segment first, the order both painters draw (the
/// on-screen `strip_row` starts at the strip's top, the page's segments run down it), so the
/// payload is reversed and a level fills upward from the bottom, as a meter does.
pub fn strip(leds: &Leds, id: &str) -> Option<[Option<Light>; leds::SEGMENTS]> {
    let row = leds.strip(strip_index(id)?)?;
    Some(std::array::from_fn(|at| from_palette(row[leds::SEGMENTS - 1 - at])))
}
