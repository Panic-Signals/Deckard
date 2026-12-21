//! The Jam's LEDs: output report 0x80 holds the button LEDs (7-bit linear brightness),
//! report 0x81 the tops, the 8x8 matrix and the groups (packed palette bytes), report 0x82
//! the eight Smart Strips' meters (packed palette bytes too). Offsets are 0-based and
//! HIL-corrected (Jamini `jam-led.ts`, 2026-10-15): the descriptor read 1-based, the glass
//! does not. A report is its prefix byte and then the whole payload: 67 bytes for bank 0x80,
//! 82 for 0x81, 91 for 0x82. The reference's `bufferSize` is the payload and the prefix an
//! extra wire byte: `jam-led.ts` sets 90 for bank 0x82, which `jam-strip-output.ts` flushes
//! as "whole 91B HID frames (prefix 0x82)".
//!
//! Two colour conventions, one per kind of bank. Bank 0x80's LEDs are a 7-bit linear
//! brightness and nothing else; banks 0x81 and 0x82's LEDs are NI's packed palette byte
//! and cannot show a brightness. [`Lit`] is what a script asked for, and
//! [`Leds::set_lit`] is how it reaches a name: the bank the name lives in picks
//! [`button_byte`] or [`palette_byte`], so no caller has to know which bank a name is in.
//! Bank 0x82's segments take packed palette bytes, not 7-bit brightness (the HIL note in
//! `jam-led.ts:265-270`: dim `0x45`, bright `0x47`), so [`palette`] with [`PALETTE_DIM`] and
//! [`PALETTE_BRIGHT`] is a strip's shade scale. No strip colour is chosen here: that is the
//! caller's, and the rig confirms segment order and orientation in slice 2's HIL gate.

/// Bank 0x80's payload length: the reference's `bufferSize`, and the space a name's
/// 0-based offset indexes.
pub const BUTTON_PAYLOAD: usize = 66;

/// Bank 0x81's payload length: the reference's `bufferSize`.
pub const MATRIX_PAYLOAD: usize = 81;

/// Bank 0x80's report length on the wire: the prefix byte, then the whole payload.
pub const BUTTON_BANK: usize = BUTTON_PAYLOAD + 1;

/// Bank 0x81's report length on the wire: the same prefix-plus-payload accounting as
/// [`BUTTON_BANK`].
pub const MATRIX_BANK: usize = MATRIX_PAYLOAD + 1;

/// Bank 0x82's payload length: the reference's `bufferSize`. Each strip's meter is eleven
/// segments at `strip * 11`, then two spare bytes (payload 88 and 89).
pub const STRIP_PAYLOAD: usize = 90;

/// Bank 0x82's report length on the wire: the same prefix-plus-payload accounting as
/// [`BUTTON_BANK`].
pub const STRIP_BANK: usize = STRIP_PAYLOAD + 1;

/// How many Smart Strips the Jam has: one eleven-segment meter each (MJ1's
/// `TOUCHSTRIP_LEDS` has eight rows).
pub const STRIPS: usize = 8;

/// How many segments one strip's meter has (the length of a `TOUCHSTRIP_LEDS` row).
pub const SEGMENTS: usize = 11;

/// Each bank's dirty-flag index: the flush order, 0x80 then 0x81 then 0x82.
const BANK_BUTTONS: usize = 0;
const BANK_MATRIX: usize = 1;
const BANK_STRIPS: usize = 2;

/// How many reports one flush can owe.
const BANKS: usize = 3;

/// A bank 0x80 LED off.
pub const OFF: u8 = 0x00;

/// A bank 0x80 LED dim: the reference's `linear_7bit` dim byte.
pub const DIM: u8 = 0x26;

/// A bank 0x80 LED bright: its brightness scale's full.
pub const BRIGHT: u8 = 0x7f;

/// A bank 0x81 LED off: the one byte that is no colour at any shade.
pub const PALETTE_OFF: u8 = 0x00;

/// White, dim: the reference's index-LED dim byte, `(16 + 1) << 2 | 1`.
pub const PALETTE_DIM: u8 = 0x45;

/// White, bright: `(16 + 1) << 2 | 3`.
pub const PALETTE_BRIGHT: u8 = 0x47;

/// NI's white, the top of the scripts' colour range (`LEDColors.WHITE`, 16) and the
/// packed palette's hardware id 17.
pub const PALETTE_WHITE: i64 = 16;

/// Bank 0x80's button LEDs: `(name, offset)`, offsets 0-based after the prefix byte.
/// The stereo VU meters (8 segments each at offsets 37 and 45) have no name here: no
/// script sets them in this slice.
pub const BUTTON_LEDS: &[(&str, usize)] = &[
    ("song", 0),
    ("step", 1),
    ("pad_mode", 2),
    ("clear", 3),
    ("duplicate", 4),
    ("dpad_up", 5),
    ("dpad_left", 6),
    ("dpad_right", 7),
    ("dpad_down", 8),
    ("note_repeat", 9),
    ("master", 10),
    ("group", 11),
    ("in", 12),
    ("headphones", 14),
    ("browse", 16),
    ("macro", 17),
    ("level", 18),
    ("aux", 19),
    ("control", 20),
    ("auto", 21),
    ("perform", 22),
    ("notes", 23),
    ("lock", 24),
    ("tune", 25),
    ("swing", 26),
    ("shift", 27),
    ("play", 28),
    ("rec", 29),
    ("left", 30),
    ("right", 31),
    ("tempo", 32),
    ("grid", 33),
    ("solo", 34),
    ("mute", 35),
    ("select", 36),
];

/// Bank 0x81's LEDs: `(name, offset)`, offsets 0-based after the prefix byte. The tops
/// at 0..=7, the 8x8 matrix row-major at 8..=71 (`matrix_1_1` is 8), the groups at
/// 72..=79; byte 80 is spare.
pub const MATRIX_LEDS: &[(&str, usize)] = &[
    ("top_1", 0),
    ("top_2", 1),
    ("top_3", 2),
    ("top_4", 3),
    ("top_5", 4),
    ("top_6", 5),
    ("top_7", 6),
    ("top_8", 7),
    ("matrix_1_1", 8),
    ("matrix_1_2", 9),
    ("matrix_1_3", 10),
    ("matrix_1_4", 11),
    ("matrix_1_5", 12),
    ("matrix_1_6", 13),
    ("matrix_1_7", 14),
    ("matrix_1_8", 15),
    ("matrix_2_1", 16),
    ("matrix_2_2", 17),
    ("matrix_2_3", 18),
    ("matrix_2_4", 19),
    ("matrix_2_5", 20),
    ("matrix_2_6", 21),
    ("matrix_2_7", 22),
    ("matrix_2_8", 23),
    ("matrix_3_1", 24),
    ("matrix_3_2", 25),
    ("matrix_3_3", 26),
    ("matrix_3_4", 27),
    ("matrix_3_5", 28),
    ("matrix_3_6", 29),
    ("matrix_3_7", 30),
    ("matrix_3_8", 31),
    ("matrix_4_1", 32),
    ("matrix_4_2", 33),
    ("matrix_4_3", 34),
    ("matrix_4_4", 35),
    ("matrix_4_5", 36),
    ("matrix_4_6", 37),
    ("matrix_4_7", 38),
    ("matrix_4_8", 39),
    ("matrix_5_1", 40),
    ("matrix_5_2", 41),
    ("matrix_5_3", 42),
    ("matrix_5_4", 43),
    ("matrix_5_5", 44),
    ("matrix_5_6", 45),
    ("matrix_5_7", 46),
    ("matrix_5_8", 47),
    ("matrix_6_1", 48),
    ("matrix_6_2", 49),
    ("matrix_6_3", 50),
    ("matrix_6_4", 51),
    ("matrix_6_5", 52),
    ("matrix_6_6", 53),
    ("matrix_6_7", 54),
    ("matrix_6_8", 55),
    ("matrix_7_1", 56),
    ("matrix_7_2", 57),
    ("matrix_7_3", 58),
    ("matrix_7_4", 59),
    ("matrix_7_5", 60),
    ("matrix_7_6", 61),
    ("matrix_7_7", 62),
    ("matrix_7_8", 63),
    ("matrix_8_1", 64),
    ("matrix_8_2", 65),
    ("matrix_8_3", 66),
    ("matrix_8_4", 67),
    ("matrix_8_5", 68),
    ("matrix_8_6", 69),
    ("matrix_8_7", 70),
    ("matrix_8_8", 71),
    ("group_a", 72),
    ("group_b", 73),
    ("group_c", 74),
    ("group_d", 75),
    ("group_e", 76),
    ("group_f", 77),
    ("group_g", 78),
    ("group_h", 79),
];

/// The brightness byte of a level 0..1: bank 0x80's LEDs are 7-bit linear.
pub fn brightness(level: f64) -> u8 {
    (level.clamp(0.0, 1.0) * f64::from(BRIGHT)).round() as u8
}

/// What a script asked an LED to do, before the bank decides the byte: bank 0x80's LEDs
/// are 7-bit linear brightness, banks 0x81/0x82's are NI's packed palette, so the same
/// request is a different byte on each. The variants are the scripts' three LED calls
/// (`setLEDLevel`, `setLEDColorLUT`, `setLEDColor`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lit {
    /// Nothing lit.
    Off,
    /// A brightness, 0..1 (`setLEDLevel`).
    Level(f64),
    /// A palette colour index 0..=16 (16 white, the scripts' `LEDColors` index) and an
    /// LED state (their `LEDHelper.LS_*`: 1 off, 2 dim, 3 dim flash, 4 bright, 5 flash).
    Colour { colour: i64, state: i64 },
    /// RGB, 0..=127 a channel (what the host's `setLEDColor` clamps to).
    Rgb(u8, u8, u8),
}

/// A script LED state (`LEDHelper.LS_*`: 1 off, 2 dim, 3 dim flash, 4 bright, 5 flash)
/// as the packed palette's level bits: the dim states are level 1 and the bright ones
/// level 3.
///
/// Levels 0 and 2 are never chosen from a state. 0 is no colour (a packed byte's index 0
/// is black, `palette.ts`'s `decodePaletteByte`), and 2 is not a shade the glass has:
/// `jam-palette.ts` records that level 1 is dim and 2 and 3 look the same (rig,
/// 2026-10-27), so picking 2 for `LS_DIM_FLASH` would be the old `state - 1` bug — a
/// dim-flashing LED lit at full brightness.
pub fn state_level(state: i64) -> i64 {
    match state {
        ..=1 => 0,
        2 | 3 => 1,
        _ => 3,
    }
}

/// The packed palette byte of colour index `colour` (0..=16, 16 white) at `level`
/// (1 dim, 2 and 3 full): `(colour + 1) << 2 | level`, the index 1-based on the wire
/// because the palette's slot 0 is black. Level 0 is no colour at all —
/// `palette.ts`'s `decodePaletteByte` reads it as black whatever the index — so it is
/// [`PALETTE_OFF`] here and not a byte with an index on it.
///
/// Both ranges come from the reference. Its colour ids are 1..=17 with 17 white:
/// `jam-led.ts`'s `NI_PALETTE` has 17 entries (1 Red … 16 Crimson, 17 White), and its
/// own dim and bright bytes for an indexed or strip LED are `(17 << 2) | 1` and
/// `(17 << 2) | 3`, the white ones (`window.PALETTE_DIM`/`PALETTE_BRIGHT`). The scripts'
/// `LEDColors` index is the same 17 colours 0-based (0 Red … 16 White), which is why
/// colour 16 is white here and not `jam-led.ts`'s id 16, crimson.
///
/// A colour index outside 0..=16 lights nothing rather than clamping to the top of the
/// range: 16 is the top *because* it is white, so a clamp turns every colour the host
/// cannot name into a silent white LED.
pub fn palette(colour: i64, level: i64) -> u8 {
    if !(0..=PALETTE_WHITE).contains(&colour) || level <= 0 {
        return PALETTE_OFF;
    }
    let level = level.clamp(0, 3) as u8;
    ((colour as u8 + 1) << 2) | level
}

/// A brightness 0..1 on a palette bank: white, because a level-only LED names no colour,
/// and white is what both references use for an uncoloured palette LED — `jam-led.ts`
/// writes the white bytes 0x45/0x47 for a Dim or Bright indexed or strip LED, and
/// `jam-palette.ts` gives the Jam's uncoloured codes (68..127) the white tiers.
///
/// This is a stated choice and not the old clamp of colour 16 at the top of its range:
/// the colour is named here as [`PALETTE_WHITE`]. The split is at three quarters of full
/// brightness, `jam-palette.ts`'s 75% step — the first step a note-path code calls full.
///
/// UNVERIFIED for HIL: MJ1 sets a level alone only through `setLEDState`, which also
/// sets the LUT, so a palette LED with a level and no colour is a rare path; the probe
/// (`examples/jam_colours.rs`) is how the glass settles it.
pub fn palette_level(level: f64) -> u8 {
    if level <= 0.0 {
        return PALETTE_OFF;
    }
    palette(PALETTE_WHITE, if level >= 0.75 { 3 } else { 1 })
}

/// The packed palette byte nearest an RGB colour, 0..=127 a channel: the hue picks one
/// of NI's 17 colours, the brightest channel the level. All channels 0 is
/// [`PALETTE_OFF`].
///
/// The hue table is `jam-led.ts`'s `NI_PALETTE` and the search is its `niPaletteByte`:
/// every channel scaled so the brightest is full, then nearest by squared distance.
/// The threshold is rescaled rather than copied. The reference's intensity steps (31,
/// 95 and 191 of 255) are fractions of full brightness, and the host's channels stop at
/// 127, so taken literally they would cap every RGB LED at a level the glass barely
/// shows. Three quarters of full is level 3 and the rest level 1, the same two-tier
/// collapse [`state_level`] makes.
///
/// UNVERIFIED for HIL: no reference value exists for an RGB-set matrix cell on the Jam,
/// and MJ1 sets no LED this way today (it always calls `setLEDColorWithLUT`).
pub fn palette_rgb(r: u8, g: u8, b: u8) -> u8 {
    /// NI's 17 hardware colours, 1-based on the wire: red round to white.
    const PALETTE: [(u8, u8, u8); 17] = [
        (255, 0, 0),
        (255, 63, 0),
        (255, 127, 0),
        (255, 207, 0),
        (255, 255, 0),
        (127, 255, 0),
        (0, 255, 0),
        (0, 255, 127),
        (0, 255, 255),
        (0, 127, 255),
        (0, 0, 255),
        (63, 0, 255),
        (127, 0, 255),
        (255, 0, 255),
        (255, 0, 127),
        (255, 0, 63),
        (255, 255, 255),
    ];
    let max = r.max(g).max(b);
    if max == 0 {
        return PALETTE_OFF;
    }
    let level = if u16::from(max) * 4 >= 127 * 3 { 3 } else { 1 };
    // The hue alone: every channel scaled so the brightest is full.
    let scale = |c: u8| (u16::from(c) * 255 / u16::from(max)) as u8;
    let (r, g, b) = (scale(r), scale(g), scale(b));
    let mut best = 0;
    let mut best_dist = u32::MAX;
    for (i, &(pr, pg, pb)) in PALETTE.iter().enumerate() {
        let d = |a: u8, b: u8| u32::from(a.abs_diff(b)).pow(2);
        let dist = d(r, pr) + d(g, pg) + d(b, pb);
        if dist < best_dist {
            best_dist = dist;
            best = i;
        }
    }
    palette(best as i64, level)
}

/// A script LED's bank 0x80 byte: 7-bit linear brightness, 0..=127.
///
/// A colour request cannot show its hue on this bank (one brightness per button, the
/// reference's `linear_7bit`), so it shows the state's own shade: [`DIM`] for the dim
/// states and [`BRIGHT`] for the bright ones, which are the reference's dim and bright
/// bytes for that protocol (38 and 127, `jam-led.ts`'s `protocolDimByte`/`BrightByte`).
/// A level request shows the level, and RGB its brightest channel.
pub fn button_byte(lit: Lit) -> u8 {
    match lit {
        Lit::Off => OFF,
        Lit::Level(level) => brightness(level),
        Lit::Colour { state, .. } => match state_level(state) {
            0 => OFF,
            1 => DIM,
            _ => BRIGHT,
        },
        Lit::Rgb(r, g, b) => brightness(f64::from(r.max(g).max(b)) / 127.0),
    }
}

/// A script LED's byte on the palette banks (0x81's tops, matrix and groups, 0x82's strip
/// segments): NI's packed palette, as [`palette`] builds it.
pub fn palette_byte(lit: Lit) -> u8 {
    match lit {
        Lit::Off => PALETTE_OFF,
        Lit::Level(level) => palette_level(level),
        Lit::Colour { colour, state } => palette(colour, state_level(state)),
        Lit::Rgb(r, g, b) => palette_rgb(r, g, b),
    }
}

/// Every LED bank, with what a [`Leds::set`] has changed since the last flush.
#[derive(Clone, PartialEq, Eq)]
pub struct Leds {
    /// Report 0x80: the prefix byte, then the button LEDs.
    pub buttons: [u8; BUTTON_BANK],
    /// Report 0x81: the prefix byte, then the tops, the matrix and the groups.
    pub matrix: [u8; MATRIX_BANK],
    /// Report 0x82: the prefix byte, then the eight strips' meters.
    pub strips: [u8; STRIP_BANK],
    /// Which report changed since the last flush: bank 0x80 first.
    dirty: [bool; BANKS],
}

impl Default for Leds {
    fn default() -> Leds {
        let mut l = Leds { buttons: [0; BUTTON_BANK], matrix: [0; MATRIX_BANK], strips: [0; STRIP_BANK], dirty: [false; BANKS] };
        l.buttons[0] = 0x80;
        l.matrix[0] = 0x81;
        l.strips[0] = 0x82;
        l
    }
}

impl Leds {
    /// Set an LED by name (its byte: a brightness in bank 0x80, a palette byte in banks
    /// 0x81 and 0x82). A bank 0x82 name is MJ1's own `LED_TS_<A..H><01..11>` id. An unknown
    /// name changes nothing.
    pub fn set(&mut self, name: &str, byte: u8) -> bool {
        let Some((bank, at)) = find(name) else {
            return false;
        };
        match bank {
            BANK_BUTTONS => self.buttons[1 + at] = byte,
            BANK_MATRIX => self.matrix[1 + at] = byte,
            _ => self.strips[1 + at] = byte,
        }
        self.dirty[bank] = true;
        true
    }

    /// Light an LED by name from what a script asked for ([`Lit`]): the bank the name
    /// lives in decides the byte, so a caller never needs to know which bank that is
    /// (0x80's buttons are 7-bit linear, 0x81's and 0x82's LEDs the packed palette). An
    /// unknown name changes nothing and answers false.
    pub fn set_lit(&mut self, name: &str, lit: Lit) -> bool {
        let Some((bank, _)) = find(name) else {
            return false;
        };
        let byte = if bank == BANK_BUTTONS { button_byte(lit) } else { palette_byte(lit) };
        self.set(name, byte)
    }

    /// An LED's byte by name.
    pub fn get(&self, name: &str) -> Option<u8> {
        let (bank, at) = find(name)?;
        Some(match bank {
            BANK_BUTTONS => self.buttons[1 + at],
            BANK_MATRIX => self.matrix[1 + at],
            _ => self.strips[1 + at],
        })
    }

    /// Set a strip's meter: `segments` are the palette bytes of segments 1, 2, ... of `strip`
    /// (0-based, the payload's own row numbering: MJ1's strip 1 is 0). A short slice sets a
    /// prefix of the meter and leaves the rest as it was; a strip that is not there, or a
    /// slice longer than one meter, changes nothing and answers false.
    pub fn set_strip(&mut self, strip: usize, segments: &[u8]) -> bool {
        if strip >= STRIPS || segments.len() > SEGMENTS {
            return false;
        }
        let base = 1 + strip * SEGMENTS;
        self.strips[base..base + segments.len()].copy_from_slice(segments);
        self.dirty[BANK_STRIPS] = true;
        true
    }

    /// Set one segment of one strip's meter: `strip` 0-based as [`Leds::set_strip`], `segment`
    /// 1-based as MJ1 numbers `LED_TS_*` (1..=11). Off either end changes nothing and answers
    /// false.
    pub fn set_strip_segment(&mut self, strip: usize, segment: usize, byte: u8) -> bool {
        let Some(at) = strip_at(strip, segment) else {
            return false;
        };
        self.strips[1 + at] = byte;
        self.dirty[BANK_STRIPS] = true;
        true
    }

    /// A strip's whole meter, segment 1 first.
    pub fn strip(&self, strip: usize) -> Option<[u8; SEGMENTS]> {
        if strip >= STRIPS {
            return None;
        }
        let mut meter = [0u8; SEGMENTS];
        let base = 1 + strip * SEGMENTS;
        meter.copy_from_slice(&self.strips[base..base + SEGMENTS]);
        Some(meter)
    }

    /// One segment of one strip's meter.
    pub fn strip_segment(&self, strip: usize, segment: usize) -> Option<u8> {
        strip_at(strip, segment).map(|at| self.strips[1 + at])
    }

    /// The reports to write for what changed since the last flush: bank 0x80 first, then
    /// 0x81, then the strips' 0x82, and nothing for a bank that did not change. The flush
    /// clears every dirty flag, so take every report it yields (there are at most three).
    pub fn flush(&mut self) -> Flush<'_> {
        let dirty = self.dirty;
        self.dirty = [false; BANKS];
        Flush { leds: self, dirty, next: 0 }
    }
}

/// A name's bank (0 for report 0x80, 1 for 0x81, 2 for the strips' 0x82) and its 0-based
/// offset past the prefix byte.
fn find(name: &str) -> Option<(usize, usize)> {
    if let Some(&(_, at)) = BUTTON_LEDS.iter().find(|(n, _)| *n == name) {
        return Some((BANK_BUTTONS, at));
    }
    if let Some(&(_, at)) = MATRIX_LEDS.iter().find(|(n, _)| *n == name) {
        return Some((BANK_MATRIX, at));
    }
    strip_slot(name).map(|at| (BANK_STRIPS, at))
}

/// A bank 0x82 segment's payload offset from its MJ1 id, `LED_TS_<A..H><01..11>`: the strip's
/// letter picks the row, the two-digit segment number the slot in it. Any other shape is no
/// known id.
fn strip_slot(name: &str) -> Option<usize> {
    let [b'L', b'E', b'D', b'_', b'T', b'S', b'_', letter, tens, ones] = name.as_bytes() else {
        return None;
    };
    let strip = match letter {
        b'A'..=b'H' => usize::from(letter - b'A'),
        _ => return None,
    };
    if !tens.is_ascii_digit() || !ones.is_ascii_digit() {
        return None;
    }
    strip_at(strip, usize::from(tens - b'0') * 10 + usize::from(ones - b'0'))
}

/// A segment's payload offset: `strip` 0-based (the payload's own row numbering), `segment`
/// 1-based (MJ1's `LED_TS_*` numbering, 01..11).
fn strip_at(strip: usize, segment: usize) -> Option<usize> {
    if strip >= STRIPS || !(1..=SEGMENTS).contains(&segment) {
        return None;
    }
    Some(strip * SEGMENTS + segment - 1)
}

/// The reports a [`Leds::flush`] owes, in write order.
pub struct Flush<'a> {
    leds: &'a Leds,
    /// Which banks were dirty when the flush started.
    dirty: [bool; BANKS],
    /// The next bank to consider.
    next: usize,
}

impl<'a> Iterator for Flush<'a> {
    type Item = &'a [u8];

    fn next(&mut self) -> Option<&'a [u8]> {
        let leds: &'a Leds = self.leds;
        while self.next < BANKS {
            let bank = self.next;
            self.next += 1;
            if self.dirty[bank] {
                return Some(match bank {
                    BANK_BUTTONS => &leds.buttons,
                    BANK_MATRIX => &leds.matrix,
                    _ => &leds.strips,
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reports a flush yields, in order.
    fn flush(leds: &mut Leds) -> Vec<Vec<u8>> {
        leds.flush().map(|report| report.to_vec()).collect()
    }

    #[test]
    fn fresh_leds_is_clean_and_play_flushes_bank_0x80() {
        let mut leds = Leds::default();
        assert!(flush(&mut leds).is_empty(), "a fresh Leds has nothing to send");
        assert!(leds.set("play", BRIGHT));
        let reports = flush(&mut leds);
        assert_eq!(reports.len(), 1);
        let bank = &reports[0];
        assert_eq!(bank.len(), 67, "bank 0x80 is a 66-byte payload behind its prefix");
        assert_eq!(bank[0], 0x80);
        assert_eq!(bank[29], BRIGHT, "play is offset 28, one byte past the prefix");
        assert_eq!(bank[66], 0, "the payload's last byte is sent, not truncated");
    }

    #[test]
    fn matrix_cells_flush_bank_0x81() {
        let mut leds = Leds::default();
        assert!(leds.set("matrix_1_1", palette(6, 3)), "matrix_1_1 is offset 8");
        assert!(leds.set("group_h", palette(16, 3)), "group_h is offset 79, the last named LED");
        let first = flush(&mut leds);
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].len(), 82, "bank 0x81 is an 81-byte payload behind its prefix");
        assert_eq!(first[0][0], 0x81);
        assert_eq!(first[0][9], palette(6, 3));
        assert_eq!(first[0][80], palette(16, 3), "group_h is the payload's byte 79");
        assert_eq!(first[0][81], 0, "payload byte 80 is sent, not truncated");
        assert!(leds.set("matrix_8_8", palette(0, 3)), "matrix_8_8 is offset 71");
        let last = flush(&mut leds);
        assert_eq!(last[0][72], palette(0, 3));
    }

    #[test]
    fn both_banks_flush_in_byte_order_then_nothing() {
        let mut leds = Leds::default();
        assert!(leds.set("matrix_1_1", palette(6, 3)));
        assert!(leds.set("play", BRIGHT));
        let prefixes: Vec<u8> = flush(&mut leds).iter().map(|report| report[0]).collect();
        assert_eq!(prefixes, vec![0x80, 0x81], "bank 0x80 first");
        assert!(flush(&mut leds).is_empty(), "a flush clears the dirty flags");
    }

    #[test]
    fn unknown_names_are_refused_and_change_nothing() {
        let mut leds = Leds::default();
        assert!(leds.set("play", BRIGHT));
        let _ = flush(&mut leds);
        assert!(!leds.set("LED_NOPE", 1));
        assert_eq!(leds.get("LED_NOPE"), None);
        assert_eq!(leds.get("play"), Some(BRIGHT), "the known LED is untouched");
        assert!(flush(&mut leds).is_empty(), "an unknown name dirties nothing");
    }

    #[test]
    fn palette_constants_round_trip() {
        // The scales are the reference's (`jam-led.ts`): bank 0x80 is `linear_7bit`, so
        // dim is 0x26 and bright 0x7f; a bank 0x81 colour byte is
        // `(colour + 1) << 2 | level` over 17 colours (16 white), level 0 no colour, 1 dim,
        // and 2 and 3 both full on the glass (`jam-palette.ts`), with 0x00 the off byte.
        // The colour bytes are structural only: the probe is where the rig promotes them.
        assert_eq!((OFF, DIM, BRIGHT), (0, 0x26, 0x7f));
        assert_eq!((PALETTE_OFF, PALETTE_DIM, PALETTE_BRIGHT), (0, 0x45, 0x47));
        assert_eq!(palette(0, 0), PALETTE_OFF, "level 0 is no colour, whatever the index");
        assert_eq!(palette(0, 3), 0x07, "red, bright");
        assert_eq!(palette(16, 3), PALETTE_BRIGHT, "white, bright");
        assert_eq!(palette(16, 1), PALETTE_DIM, "white, dim");
        assert_eq!(palette(9, 2), 0x2a, "cyan, shade 2");
        assert_eq!(brightness(1.0), BRIGHT);
        assert_eq!(brightness(0.0), OFF);
        assert_eq!(palette_rgb(255, 0, 0), palette(0, 3));
        assert_eq!(palette_rgb(32, 32, 32), PALETTE_DIM, "grey reads as white dim");
        // A packed colour byte survives a set/get round trip.
        let mut leds = Leds::default();
        let packed = palette(9, 2);
        assert!(leds.set("group_a", packed));
        assert_eq!(leds.get("group_a"), Some(packed));
        assert_eq!(leds.get("group_h"), Some(PALETTE_OFF), "an untouched LED reads off");
    }

    #[test]
    fn the_same_script_led_is_a_different_byte_on_each_bank() {
        // The bug in one assertion: before, one palette function served both banks, so a
        // button and a matrix cell could not help but agree.
        let lit = Lit::Colour { colour: 6, state: 4 };
        assert_eq!(button_byte(lit), BRIGHT, "bank 0x80 is 7-bit brightness: full");
        assert_eq!(palette_byte(lit), palette(6, 3), "bank 0x81 is the packed palette: green, full");
        assert_ne!(button_byte(lit), palette_byte(lit));

        // The same through the names, which is what the app calls.
        let mut leds = Leds::default();
        assert!(leds.set_lit("play", lit));
        assert!(leds.set_lit("matrix_1_1", lit));
        assert_eq!(leds.get("play"), Some(BRIGHT), "play is a bank 0x80 button");
        assert_eq!(leds.get("matrix_1_1"), Some(palette(6, 3)), "matrix_1_1 is a bank 0x81 cell");
    }

    #[test]
    fn a_script_state_is_dim_or_full_never_between() {
        // `LEDHelper.LS_*`: 1 off, 2 dim, 3 dim flash, 4 bright, 5 flash.
        let cell = |state| palette_byte(Lit::Colour { colour: 6, state });
        assert_eq!(cell(1), PALETTE_OFF, "LS_OFF");
        assert_eq!(cell(2), palette(6, 1), "LS_DIM is the dim level");
        assert_eq!(cell(3), palette(6, 1), "LS_DIM_FLASH is dim too: the old state - 1 lit it full");
        assert_eq!(cell(4), palette(6, 3), "LS_BRIGHT is the full level");
        assert_eq!(cell(5), palette(6, 3), "LS_FLASH is full");
        assert_eq!(cell(0), PALETTE_OFF, "an unset state lights nothing");

        let button = |state| button_byte(Lit::Colour { colour: 6, state });
        assert_eq!(button(1), OFF, "LS_OFF");
        assert_eq!(button(2), DIM, "LS_DIM is the protocol's dim byte, not full");
        assert_eq!(button(3), DIM, "LS_DIM_FLASH is dim");
        assert_eq!(button(4), BRIGHT, "LS_BRIGHT");
        assert_eq!(button(5), BRIGHT, "LS_FLASH");
        assert_eq!(state_level(9), 3, "a state past the five is a bright one");
    }

    #[test]
    fn a_level_only_led_is_white_at_the_two_levels_the_glass_shows() {
        assert_eq!(palette_byte(Lit::Level(1.0)), PALETTE_BRIGHT, "full brightness is white full");
        assert_eq!(palette_byte(Lit::Level(0.8)), PALETTE_BRIGHT, "three quarters of full is the full tier");
        assert_eq!(palette_byte(Lit::Level(0.5)), PALETTE_DIM, "half brightness is white dim");
        assert_eq!(palette_byte(Lit::Level(0.0)), PALETTE_OFF, "no brightness is off, not white dim");
        assert_eq!(button_byte(Lit::Level(0.5)), brightness(0.5), "a button keeps its own scale");
    }

    #[test]
    fn a_colour_the_palette_cannot_name_lights_nothing() {
        // No silent white: 16 is the top of the range *because* it is white.
        assert_eq!(palette(17, 3), PALETTE_OFF, "one past white");
        assert_eq!(palette(-1, 3), PALETTE_OFF, "-1 is the scripts' `ColorIndex` for no colour");
        assert_eq!(palette_byte(Lit::Colour { colour: 20, state: 4 }), PALETTE_OFF);
        assert_eq!(palette(16, 3), PALETTE_BRIGHT, "white itself is still white");
    }

    #[test]
    fn an_rgb_colour_at_full_brightness_reaches_the_top_level() {
        // `setLEDColor` clamps a channel at 127, so a threshold read off 0..=255 would
        // never reach level 3 and every RGB LED would be dim.
        assert_eq!(palette_rgb(0, 127, 0), palette(6, 3), "green, full");
        assert_eq!(palette_rgb(0, 40, 0), palette(6, 1), "green, dim");
        assert_eq!(palette_rgb(0, 0, 0), PALETTE_OFF);
        assert_eq!(button_byte(Lit::Rgb(0, 127, 0)), BRIGHT, "a button shows the brightest channel");
    }

    #[test]
    fn distinct_colour_indices_stay_distinct_bytes() {
        // The group row is eight buttons, each with the project's own colour: if the byte
        // lost the index they would all light alike. Eight adjacent indices, one byte each.
        let bytes: Vec<u8> = (0..8).map(|colour| palette_byte(Lit::Colour { colour, state: 4 })).collect();
        let mut distinct = bytes.clone();
        distinct.sort_unstable();
        distinct.dedup();
        assert_eq!(distinct.len(), 8, "eight script colours, eight bytes: {bytes:#04x?}");
    }

    #[test]
    fn set_lit_writes_through_the_bank_a_name_lives_in() {
        let mut leds = Leds::default();
        assert!(leds.set_lit("LED_TS_C03", Lit::Colour { colour: 9, state: 4 }));
        assert_eq!(leds.get("LED_TS_C03"), Some(palette(9, 3)), "a strip segment is the packed palette");
        assert!(flush(&mut leds).iter().any(|report| report[0] == 0x82), "it dirties the strips' bank");
        assert!(!leds.set_lit("LED_NOPE", Lit::Off), "an unknown name changes nothing");
        assert_eq!(leds.get("LED_NOPE"), None);
        assert!(flush(&mut leds).is_empty(), "and dirties nothing");
    }

    #[test]
    fn strip_segments_flush_bank_0x82() {
        let mut leds = Leds::default();
        // MJ1's strip 3 (row C) is payload strip 2, so its meter starts at payload offset
        // 2 * 11 = 22 and wire index 23. Its first five segments are lit.
        let lit = [PALETTE_DIM, PALETTE_BRIGHT, PALETTE_DIM, PALETTE_BRIGHT, PALETTE_DIM];
        assert!(leds.set_strip(2, &lit));
        let reports = flush(&mut leds);
        assert_eq!(reports.len(), 1);
        let bank = &reports[0];
        assert_eq!(bank.len(), 91, "bank 0x82 is a 90-byte payload behind its prefix");
        assert_eq!(bank[0], 0x82, "the prefix is wire byte 0");
        assert_eq!(&bank[23..28], &lit, "segments 1..=5 of strip C: payload 22..=26");
        let elsewhere: Vec<u8> = bank[1..23].iter().chain(&bank[28..]).copied().collect();
        assert_eq!(elsewhere, vec![0u8; 90 - 5], "every other segment of every strip is off");
    }

    #[test]
    fn the_last_strip_payload_byte_is_sent() {
        let mut leds = Leds::default();
        // Strip 8 (row H), segment 11: payload offset 7 * 11 + 10 = 87, so wire index 88.
        assert!(leds.set_strip_segment(7, 11, PALETTE_BRIGHT));
        let reports = flush(&mut leds);
        assert_eq!(reports.len(), 1);
        let bank = &reports[0];
        assert_eq!(bank.len(), 91);
        assert_eq!(bank[88], PALETTE_BRIGHT, "the last segment is at wire 88, not truncated");
        assert_eq!(bank[89], 0, "payload byte 88 is spare, and still sent");
        assert_eq!(bank[90], 0, "payload byte 89 is spare, and the report's last byte");
    }

    #[test]
    fn strip_meters_flush_only_when_dirty() {
        let mut leds = Leds::default();
        assert!(flush(&mut leds).is_empty(), "a fresh Leds has nothing to send");
        assert!(leds.set_strip_segment(0, 1, PALETTE_BRIGHT));
        assert_eq!(flush(&mut leds).len(), 1);
        assert!(flush(&mut leds).is_empty(), "a flush clears the dirty flag: no repeat report");
        // A second set of the same value dirties the bank again: the flush is not a diff.
        assert!(leds.set_strip_segment(0, 1, PALETTE_BRIGHT));
        assert_eq!(flush(&mut leds).len(), 1);
    }

    #[test]
    fn all_three_banks_flush_in_prefix_order_with_their_own_lengths() {
        let mut leds = Leds::default();
        assert!(leds.set_strip_segment(5, 6, PALETTE_DIM));
        assert!(leds.set("matrix_1_1", palette(6, 3)));
        assert!(leds.set("play", BRIGHT));
        let reports = flush(&mut leds);
        let prefixes: Vec<u8> = reports.iter().map(|report| report[0]).collect();
        let lengths: Vec<usize> = reports.iter().map(Vec::len).collect();
        assert_eq!(prefixes, vec![0x80, 0x81, 0x82], "the strips go last");
        assert_eq!(lengths, vec![67, 82, 91]);
        assert!(flush(&mut leds).is_empty(), "a flush clears every dirty flag");
    }

    #[test]
    fn out_of_range_strips_and_segments_change_nothing() {
        let mut leds = Leds::default();
        assert!(!leds.set_strip(8, &[PALETTE_BRIGHT]), "there are 8 strips: 0..=7");
        assert!(!leds.set_strip(0, &[PALETTE_BRIGHT; 12]), "a meter is 11 segments");
        assert!(!leds.set_strip_segment(8, 1, PALETTE_BRIGHT));
        assert!(!leds.set_strip_segment(0, 0, PALETTE_BRIGHT), "segments are 1-based: 1..=11");
        assert!(!leds.set_strip_segment(0, 12, PALETTE_BRIGHT));
        assert_eq!(leds.strip(8), None);
        assert_eq!(leds.strip_segment(0, 0), None);
        assert_eq!(leds.strip_segment(0, 12), None);
        assert!(flush(&mut leds).is_empty(), "a refused index dirties nothing");
    }

    #[test]
    fn a_strip_meter_reads_back_by_segment_and_whole() {
        let mut leds = Leds::default();
        assert!(leds.set_strip(1, &[PALETTE_BRIGHT, PALETTE_DIM]));
        assert_eq!(leds.strip_segment(1, 1), Some(PALETTE_BRIGHT));
        assert_eq!(leds.strip_segment(1, 2), Some(PALETTE_DIM));
        assert_eq!(leds.strip_segment(1, 3), Some(PALETTE_OFF), "an untouched segment is off");
        let mut want = [PALETTE_OFF; 11];
        want[0] = PALETTE_BRIGHT;
        want[1] = PALETTE_DIM;
        assert_eq!(leds.strip(1), Some(want), "a short set leaves the rest of the meter off");
        assert_eq!(leds.strip(2), Some([PALETTE_OFF; 11]), "another strip is untouched");
    }

    #[test]
    fn strip_names_round_trip_to_their_segment() {
        let mut leds = Leds::default();
        // MJ1's own ids are `LED_TS_<A..H><01..11>`: letter A first, segment 01 first.
        let packed = palette(9, 3);
        assert!(leds.set("LED_TS_C03", packed), "row C is payload strip 2, segment 3");
        assert_eq!(leds.get("LED_TS_C03"), Some(packed));
        assert_eq!(leds.strip_segment(2, 3), Some(packed), "the same cell by strip and segment");
        assert_eq!(leds.strip_segment(2, 2), Some(PALETTE_OFF), "its neighbour is untouched");
        assert!(!leds.set("LED_TS_I01", packed), "letter I is not a strip");
        assert!(!leds.set("LED_TS_C12", packed), "segment 12 is past the meter");
        assert!(!leds.set("LED_TS_C00", packed), "segments start at 01");
        assert!(!leds.set("LED_TS_C3", packed), "MJ1 writes the segment as two digits");
        assert!(!leds.set("LED_TS_C03x", packed));
        assert_eq!(leds.get("LED_TS_C12"), None);
    }
}
