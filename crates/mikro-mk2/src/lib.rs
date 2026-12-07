//! Maschine Mikro MK2 over USB HID (community protocol, verified on hardware 2026-12-07).
//!
//! VID 0x17cc, PID 0x1200. HID-only device: buttons, encoder, pads, LEDs, and
//! 128x64 monochrome display all go through the same HID interface.
//!
//! No Native Instruments code. Protocol confirmed by descriptor/read captures; see
//! `research/captures/notes-2026-12-07.md`.

pub mod leds;
pub mod screen;

pub use screen::Screen;

/// Native Instruments USB vendor id.
pub const VENDOR: u16 = 0x17cc;
/// Maschine Mikro MK2 USB product id.
pub const PRODUCT: u16 = 0x1200;

/// Report 0x01 button bit-index -> name pairs.
/// Bit positions are within the 32-bit little-endian field in bytes 1..5.
/// Confirmed by physical press capture (2026-12-07).
pub const BUTTONS: &[(usize, &str)] = &[
    (0, "BUTTON_SHIFT"),
    (1, "BUTTON_ERASE"),
    (2, "BUTTON_REC"),
    (3, "BUTTON_PLAY"),
    (4, "BUTTON_GRID"),
    (5, "BUTTON_TRANSPORT_RIGHT"),
    (6, "BUTTON_TRANSPORT_LEFT"),
    (7, "BUTTON_RESTART"),
    (11, "BUTTON_ENCODER_PRESS"),
    (12, "BUTTON_NOTE_REPEAT"),
    (13, "BUTTON_SAMPLING"),
    (14, "BUTTON_BROWSE"),
    (15, "BUTTON_GROUP"),
    (16, "BUTTON_MAIN"),
    (17, "BUTTON_RIGHT"),
    (18, "BUTTON_LEFT"),
    (19, "BUTTON_NAV"),
    (20, "BUTTON_CONTROL"),
    (21, "BUTTON_F3"),
    (22, "BUTTON_F2"),
    (23, "BUTTON_F1"),
    (24, "BUTTON_MUTE"),
    (25, "BUTTON_SOLO"),
    (26, "BUTTON_SELECT"),
    (27, "BUTTON_DUPLICATE"),
    (28, "BUTTON_NAVIGATE"), // VIEW button label on MK2
    (29, "BUTTON_PAD_MODE"),
    (30, "BUTTON_PATTERN"),
    (31, "BUTTON_SCENE"),
];

/// Convert a HID pad index (0-15, top-left row-by-row) to printed pad number (1=bottom-left).
pub fn pad_number(hid_index: u8) -> usize {
    let row_from_top = hid_index as usize / 4;
    let col = hid_index as usize % 4;
    (3 - row_from_top) * 4 + col + 1
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Button changed. `name` is from [`BUTTONS`].
    Button(&'static str, bool),
    /// Encoder turned. Positive = clockwise.
    EncoderTurn(i8),
    /// Pad pressed. `pad` is printed number 1-16, `pressure` 0.0-1.0.
    PadOn(usize, f64),
    /// Pressure update on held pad.
    PadPressure(usize, f64),
    /// Pad released.
    PadOff(usize),
}

/// Stateful decoder for MK2 HID reports.
#[derive(Default)]
pub struct Decoder {
    buttons: u32,
    encoder: Option<u8>,
    held: [bool; 16],
    /// Last seen pressure per pad index for change detection.
    pressure: [u16; 16],
    seen_pads: bool,
}

impl Decoder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn decode(&mut self, r: &[u8], out: &mut Vec<Event>) {
        match r.first() {
            Some(0x01) if r.len() >= 6 => self.controls(r, out),
            Some(0x20) if r.len() >= 65 => self.pads(r, out),
            _ => {}
        }
    }

    fn controls(&mut self, r: &[u8], out: &mut Vec<Event>) {
        let bits = u32::from_le_bytes([r[1], r[2], r[3], r[4]]);
        let old = self.buttons;
        for &(bit, name) in BUTTONS {
            let was = (old >> bit) & 1;
            let is = (bits >> bit) & 1;
            if was != is {
                out.push(Event::Button(name, is == 1));
            }
        }
        self.buttons = bits;

        let raw = r[5] & 0x0f;
        if let Some(prev) = self.encoder {
            let delta = (raw as i8 - prev as i8 + 8).rem_euclid(16) - 8;
            if delta != 0 {
                out.push(Event::EncoderTurn(delta));
            }
        }
        self.encoder = Some(raw);
    }

    fn pads(&mut self, r: &[u8], out: &mut Vec<Event>) {
        // 32 little-endian u16 values: two banks of 16. Bank A is [0..16].
        // Value encoding confirmed: (pad_index << 12) | pressure_12bit.
        if !self.seen_pads {
            for i in 0..16 {
                let off = 1 + i * 2;
                let raw = u16::from_le_bytes([r[off], r[off + 1]]);
                self.pressure[i] = raw & 0x0fff;
            }
            self.seen_pads = true;
            return;
        }
        for i in 0..16 {
            let off = 1 + i * 2;
            let raw = u16::from_le_bytes([r[off], r[off + 1]]);
            let slot = i; // bank A position is pad index 0-15 (top-left row by row)
            let p = raw & 0x0fff;
            let prev = self.pressure[slot];
            if p == prev { continue; }
            let pad = pad_number(slot as u8);
            let p_norm = p as f64 / 4095.0;
            const ON: u16 = 256;
            const OFF: u16 = 128;
            match (self.held[slot], p >= ON, p <= OFF) {
                (false, true, _) => {
                    self.held[slot] = true;
                    self.pressure[slot] = p;
                    out.push(Event::PadOn(pad, p_norm));
                }
                (true, _, true) => {
                    self.held[slot] = false;
                    self.pressure[slot] = p;
                    out.push(Event::PadOff(pad));
                }
                (true, _, false) => {
                    self.pressure[slot] = p;
                    out.push(Event::PadPressure(pad, p_norm));
                }
                _ => {
                    self.pressure[slot] = p;
                }
            }
        }
    }
}

pub struct MikroMk2 {
    dev: hidapi::HidDevice,
    decoder: Decoder,
    shown: Option<leds::Leds>,
}

impl MikroMk2 {
    pub fn open() -> Option<Self> {
        let api = hidapi::HidApi::new().ok()?;
        for dev in api.device_list() {
            if dev.vendor_id() == VENDOR && dev.product_id() == PRODUCT {
                let Ok(dev) = dev.open_device(&api) else { continue };
                let _ = dev.set_blocking_mode(false);
                return Some(Self {
                    dev,
                    decoder: Decoder::new(),
                    shown: None,
                });
            }
        }
        None
    }

    pub fn drain(&mut self) -> Vec<Event> {
        let mut buf = [0u8; 128];
        let mut out = Vec::new();
        loop {
            match self.dev.read(&mut buf) {
                Ok(n) if n > 0 => self.decoder.decode(&buf[..n], &mut out),
                _ => break,
            }
        }
        out
    }

    pub fn send_leds(&mut self, leds: &leds::Leds) -> hidapi::HidResult<()> {
        if self.shown.as_ref() == Some(leds) {
            return Ok(());
        }
        let mut b = [0u8; 79];
        b[0] = 0x80;
        b[1..].copy_from_slice(&leds.bytes);
        self.dev.write(&b)?;
        self.shown = Some(*leds);
        Ok(())
    }

    pub fn send_screen(&mut self, screen: &Screen) -> hidapi::HidResult<()> {
        for chunk in 0..4 {
            let page = (chunk * 2) as u16;
            let mut b = [0u8; 265];
            b[0] = 0xE0;
            // 4x16-bit LE header: [0, page, 128, 2]
            b[1..3].copy_from_slice(&0u16.to_le_bytes());
            b[3..5].copy_from_slice(&page.to_le_bytes());
            b[5..7].copy_from_slice(&128u16.to_le_bytes());
            b[7..9].copy_from_slice(&2u16.to_le_bytes());
            let src = chunk * 256;
            b[9..].copy_from_slice(&screen.bytes[src..src + 256]);
            self.dev.write(&b)?;
        }
        Ok(())
    }
}
