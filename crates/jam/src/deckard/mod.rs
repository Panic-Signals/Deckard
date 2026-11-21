//! DECKARD's own Jam driver, kept because the viewer's Jam layer is built on it: it decodes
//! the HID reports into the names NI's controller scripts take and lights the LEDs by those
//! same names. It is the pre-merge `deckard-jam` (`lib.rs` + `leds.rs` of `263dd27`) moved
//! here whole, so the viewer keeps the behaviour it was written and HIL-tested against.
//!
//! The crate's root module is upstream's newer driver — same hardware, different shape
//! (`decode`, `map`, `leds::Leds`, `jam_io.rs` drives it). The two are deliberately separate:
//! nothing here is reachable from the root, and nothing here drives `apps/viewer/src/jam_io.rs`.
//! Move the viewer's Jam layer over, then this module goes.
//!
//! The paths below are the pre-merge ones with one prefix: `crate::leds` is now
//! [`leds`](self::leds), and [`BUTTONS`], [`Event`], [`Device`] and the rest keep their names.
//!
//! Maschine Jam over USB: the controller's HID report decoded into the events NI's
//! controller scripts take (`onSwitchEvent`).
//!
//! Report 0x01 (17 bytes): byte 0 the report id, byte 1 low nibble the encoder's position,
//! bytes 2..17 the buttons and the 8x8 matrix. A report carries every button's state, and the
//! Jam sends one whenever that state changes: the decoder keeps the last report's bits and
//! reports each button or cell whose bit differs. The encoder's nibble is a wrapping 4-bit
//! count, so the change between two reports is the clicks it turned ([`Event::Wheel`]).
//!
//! Report 0x02 (49 bytes): the eight Smart Strips, one 6-byte slot each from byte 1. A slot's
//! primary position is ten bits, which the decoder normalises to 0..1 because that is the scale
//! the scripts take (`onTouchEvent` maps it with `Value * 2 - 1`). The packet carries no touch
//! flag, so a strip is held while that position is not zero and its return to zero is the
//! release ([`Event::Touch`]). The two reports are separate arms and keep separate state: a
//! strip report never clears or re-emits a button, and a button report never touches a strip.
//!
//! [`Device`] owns the HID interface: [`Device::poll`] reads report 0x01, [`Device::write_leds`]
//! sends the LED banks, and [`Device::close`] releases what the decoder still holds held.

pub mod leds;

/// Native Instruments' USB vendor id.
pub const VENDOR: u16 = 0x17cc;

/// The Maschine Jam.
pub const PRODUCT: u16 = 0x1500;

/// The HID interface the reports travel: interface 0, interrupt IN `0x81`, OUT `0x01`.
pub const INTERFACE: i32 = 0;

/// Report 0x01's length: the report id, the encoder nibble, then the button bits.
pub const REPORT_LEN: usize = 17;

/// The first byte of [`BUTTONS`]: report byte 2 (byte 1 is the encoder, byte 0 the id).
const FIRST_BYTE: usize = 2;

/// Report byte 1: the encoder's position in its low nibble, a wrapping 4-bit count of clicks.
const ENCODER_BYTE: usize = 1;

/// The encoder's bits in that byte: the low nibble. The high nibble is unused.
const ENCODER_MASK: u8 = 0x0f;

/// Report 0x02's length: the report id, then the eight strips' slots. The descriptor's strip
/// packet declares no id, so the length is the signal this arm keys on and `0x02` corroborates.
pub const STRIP_LEN: usize = 49;

/// Report 0x02's id: corroboration for [`STRIP_LEN`], and the report id itself.
const STRIP_ID: u8 = 0x02;

/// The strips in that report: one slot each, in strip order.
const STRIPS: usize = 8;

/// One strip's slot: two unclaimed bytes, the primary position, then the dual-touch position.
const STRIP_SLOT: usize = 6;

/// Report byte 1: the first strip's slot (byte 0 is the report id).
const STRIP_FIRST: usize = 1;

/// A slot's primary position: ten bits, little-endian, at this offset in the slot.
const STRIP_POSITION: usize = 2;

/// A slot's second finger (dual touch): the same width, at this offset in the slot.
const STRIP_DUAL: usize = 4;

/// The ten bits a position occupies in its 16-bit pair: the descriptor declares no mask, so the
/// top six are unknown and are masked away rather than assumed zero.
const STRIP_MASK: u16 = 0x03ff;

/// The largest raw position: the 1.0 the scripts take.
const STRIP_MAX: f64 = 1023.0;

/// Every button bit and the scripts' names for them, in report order: `(byte, mask, name)`.
///
/// The matrix is `matrix_<row>_<col>`, rows and columns 1..=8, row-major from byte 4 mask
/// `0x04`. Rows are as the packet numbers them: which side of the glass is row 1 is a
/// hardware question (the HIL step settles it).
///
/// Byte 16's top two bits (`0x40`, `0x80`) are the report's only unused ones: a bit not in
/// this table decodes to nothing.
pub const BUTTONS: &[(usize, u8, &str)] = &[
    (2, 0x01, "song"),
    (2, 0x02, "top_1"),
    (2, 0x04, "top_2"),
    (2, 0x08, "top_3"),
    (2, 0x10, "top_4"),
    (2, 0x20, "top_5"),
    (2, 0x40, "top_6"),
    (2, 0x80, "top_7"),
    (3, 0x01, "top_8"),
    (3, 0x02, "step"),
    (3, 0x04, "pad_mode"),
    (3, 0x08, "clear"),
    (3, 0x10, "duplicate"),
    (3, 0x20, "dpad_up"),
    (3, 0x40, "dpad_left"),
    (3, 0x80, "dpad_right"),
    (4, 0x01, "dpad_down"),
    (4, 0x02, "note_repeat"),
    (4, 0x04, "matrix_1_1"),
    (4, 0x08, "matrix_1_2"),
    (4, 0x10, "matrix_1_3"),
    (4, 0x20, "matrix_1_4"),
    (4, 0x40, "matrix_1_5"),
    (4, 0x80, "matrix_1_6"),
    (5, 0x01, "matrix_1_7"),
    (5, 0x02, "matrix_1_8"),
    (5, 0x04, "matrix_2_1"),
    (5, 0x08, "matrix_2_2"),
    (5, 0x10, "matrix_2_3"),
    (5, 0x20, "matrix_2_4"),
    (5, 0x40, "matrix_2_5"),
    (5, 0x80, "matrix_2_6"),
    (6, 0x01, "matrix_2_7"),
    (6, 0x02, "matrix_2_8"),
    (6, 0x04, "matrix_3_1"),
    (6, 0x08, "matrix_3_2"),
    (6, 0x10, "matrix_3_3"),
    (6, 0x20, "matrix_3_4"),
    (6, 0x40, "matrix_3_5"),
    (6, 0x80, "matrix_3_6"),
    (7, 0x01, "matrix_3_7"),
    (7, 0x02, "matrix_3_8"),
    (7, 0x04, "matrix_4_1"),
    (7, 0x08, "matrix_4_2"),
    (7, 0x10, "matrix_4_3"),
    (7, 0x20, "matrix_4_4"),
    (7, 0x40, "matrix_4_5"),
    (7, 0x80, "matrix_4_6"),
    (8, 0x01, "matrix_4_7"),
    (8, 0x02, "matrix_4_8"),
    (8, 0x04, "matrix_5_1"),
    (8, 0x08, "matrix_5_2"),
    (8, 0x10, "matrix_5_3"),
    (8, 0x20, "matrix_5_4"),
    (8, 0x40, "matrix_5_5"),
    (8, 0x80, "matrix_5_6"),
    (9, 0x01, "matrix_5_7"),
    (9, 0x02, "matrix_5_8"),
    (9, 0x04, "matrix_6_1"),
    (9, 0x08, "matrix_6_2"),
    (9, 0x10, "matrix_6_3"),
    (9, 0x20, "matrix_6_4"),
    (9, 0x40, "matrix_6_5"),
    (9, 0x80, "matrix_6_6"),
    (10, 0x01, "matrix_6_7"),
    (10, 0x02, "matrix_6_8"),
    (10, 0x04, "matrix_7_1"),
    (10, 0x08, "matrix_7_2"),
    (10, 0x10, "matrix_7_3"),
    (10, 0x20, "matrix_7_4"),
    (10, 0x40, "matrix_7_5"),
    (10, 0x80, "matrix_7_6"),
    (11, 0x01, "matrix_7_7"),
    (11, 0x02, "matrix_7_8"),
    (11, 0x04, "matrix_8_1"),
    (11, 0x08, "matrix_8_2"),
    (11, 0x10, "matrix_8_3"),
    (11, 0x20, "matrix_8_4"),
    (11, 0x40, "matrix_8_5"),
    (11, 0x80, "matrix_8_6"),
    (12, 0x01, "matrix_8_7"),
    (12, 0x02, "matrix_8_8"),
    (12, 0x04, "group_a"),
    (12, 0x08, "group_b"),
    (12, 0x10, "group_c"),
    (12, 0x20, "group_d"),
    (12, 0x40, "group_e"),
    (12, 0x80, "group_f"),
    (13, 0x01, "group_g"),
    (13, 0x02, "group_h"),
    (13, 0x04, "master"),
    (13, 0x08, "group"),
    (13, 0x10, "in"),
    (13, 0x20, "headphones"),
    (13, 0x40, "browse"),
    (13, 0x80, "macro"),
    (14, 0x01, "level"),
    (14, 0x02, "aux"),
    (14, 0x04, "control"),
    (14, 0x08, "auto"),
    (14, 0x10, "perform"),
    (14, 0x20, "notes"),
    (14, 0x40, "lock"),
    (14, 0x80, "tune"),
    (15, 0x01, "swing"),
    (15, 0x02, "shift"),
    (15, 0x04, "play"),
    (15, 0x08, "rec"),
    (15, 0x10, "left"),
    (15, 0x20, "right"),
    (15, 0x40, "tempo"),
    (15, 0x80, "grid"),
    (16, 0x01, "solo"),
    (16, 0x02, "mute"),
    (16, 0x04, "select"),
    (16, 0x08, "encoder_touch"),
    (16, 0x10, "encoder_press"),
    (16, 0x20, "footswitch"),
];

/// What a finger did on a strip, in MJ1's own `TouchType` numbers: the scripts branch on these
/// and anything else falls through as a release, so the driver invents no fourth kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TouchKind {
    /// `TouchType` 0: the finger arrived on the strip.
    Touched,
    /// `TouchType` 1: the finger is still down, at a fresh or unchanged position.
    Moved,
    /// `TouchType` 2: the finger left, and the strip is up.
    Released,
}

impl TouchKind {
    /// The `TouchType` number the scripts receive.
    pub fn touch_type(self) -> u8 {
        match self {
            TouchKind::Touched => 0,
            TouchKind::Moved => 1,
            TouchKind::Released => 2,
        }
    }
}

/// What the controller did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// A button or matrix cell (`matrix_<row>_<col>`) went down or up.
    Button(&'static str, bool),
    /// The encoder turned `i32` clicks since the last report: positive clockwise, negative
    /// anticlockwise. One report carries at most a signed 4-bit count, `-8..=+7`, and the
    /// magnitude is kept because the scripts scale parameters by it.
    Wheel(i32),
    /// A Smart Strip: `strip` is 0..=7 (MJ1's own `TouchID` numbering), `kind` what the finger
    /// did, and `pos` where it is as 0..1 — the normalised scale the scripts take.
    ///
    /// `dual` is a second finger's position when the strip reports one. The frame carries it, so
    /// it is carried here, but it is not an event of its own: the scripts key on the strip alone
    /// (`TouchID`), so a second event would read as a phantom finger.
    Touch { strip: u8, kind: TouchKind, pos: f64, dual: Option<f64> },
}

/// The buttons held, one byte per report byte from [`FIRST_BYTE`] on.
const HELD_BYTES: usize = REPORT_LEN - FIRST_BYTE;

/// Turns reports into [`Event`]s, keeping the last state.
#[derive(Default)]
pub struct Decoder {
    /// The buttons held, as the last report had them (all released to begin with: a press
    /// already down when the device opens still reads as a press).
    held: [u8; HELD_BYTES],
    /// The encoder's position in the last report, or [`None`] before the first one: a turn is
    /// the change between two reports, so the first is a baseline and turns nothing.
    encoder: Option<u8>,
    /// The strips a finger is on, as the last strip report had them: a strip whose position is
    /// zero is up. All up to begin with, so a stream that opens at zero reports nothing rather
    /// than eight releases.
    touched: [bool; STRIPS],
}

impl Decoder {
    pub fn new() -> Decoder {
        Decoder::default()
    }

    /// The events in one HID input report (report id first): the encoder's turn, then the
    /// buttons, in report order (byte 1 before bytes 2..17).
    pub fn decode(&mut self, report: &[u8], out: &mut Vec<Event>) {
        match report.first() {
            Some(1) if report.len() >= REPORT_LEN => {
                self.encoder(report, out);
                self.buttons(report, out);
            }
            // Keyed on the length first: the descriptor's strip packet declares no id, so 49
            // bytes is the signal and `0x02` corroborates it. Any other shape is not one.
            Some(id) if *id == STRIP_ID && report.len() == STRIP_LEN => self.strips(report, out),
            _ => {}
        }
    }

    /// The encoder's turn: report byte 1's low nibble is a wrapping 4-bit count, so the change
    /// since the last report is the clicks turned, `-8..=+7`, positive clockwise. The counter is
    /// taken to rise on a clockwise turn, which matches the rig-verified sign the host already
    /// sends for the two directions (left `-1`, right `+1`); slice 2's HIL step confirms the pair
    /// on the device.
    fn encoder(&mut self, report: &[u8], out: &mut Vec<Event>) {
        let position = report[ENCODER_BYTE] & ENCODER_MASK;
        if let Some(was) = self.encoder {
            let clicks = turn(was, position);
            if clicks != 0 {
                out.push(Event::Wheel(clicks));
            }
        }
        self.encoder = Some(position);
    }

    fn buttons(&mut self, report: &[u8], out: &mut Vec<Event>) {
        let bits: [u8; HELD_BYTES] = report[FIRST_BYTE..REPORT_LEN].try_into().unwrap();
        let held = self.held;
        for &(byte, mask, name) in BUTTONS {
            let i = byte - FIRST_BYTE;
            let (was, is) = (held[i] & mask, bits[i] & mask);
            if was != is {
                out.push(Event::Button(name, is != 0));
            }
        }
        self.held = bits;
    }

    /// The strips' frame: every slot's primary position, read in strip order, so two fingers
    /// arrive ascending. A slot's second finger is carried with the event, not decoded apart.
    fn strips(&mut self, report: &[u8], out: &mut Vec<Event>) {
        for (strip, touched) in self.touched.iter_mut().enumerate() {
            let slot = STRIP_FIRST + STRIP_SLOT * strip;
            let primary = position(report, slot + STRIP_POSITION);
            let second = position(report, slot + STRIP_DUAL);
            let kind = touch_kind(*touched, primary);
            *touched = primary != 0;
            if let Some(kind) = kind {
                out.push(Event::Touch {
                    strip: strip as u8,
                    kind,
                    pos: f64::from(primary) / STRIP_MAX,
                    dual: (second != 0).then(|| f64::from(second) / STRIP_MAX),
                });
            }
        }
    }

    /// Release everything still held, for a device that is gone (unplugged or closed): no
    /// button may stay stuck down.
    pub fn flush(&mut self, out: &mut Vec<Event>) {
        for &(byte, mask, name) in BUTTONS {
            let bits = &mut self.held[byte - FIRST_BYTE];
            if *bits & mask != 0 {
                *bits &= !mask;
                out.push(Event::Button(name, false));
            }
        }
        // A finger still on a strip when the device goes is released too: no strip may stay
        // stuck touched (unplugging mid-slide is the case that matters).
        for (strip, touched) in self.touched.iter_mut().enumerate() {
            if *touched {
                *touched = false;
                out.push(Event::Touch { strip: strip as u8, kind: TouchKind::Released, pos: 0.0, dual: None });
            }
        }
    }
}

/// The clicks between two encoder positions: the 4-bit count's shortest signed reading, `-8..=+7`.
/// A counter four bits wide cannot say how far past half a turn a report went, so eight steps
/// reads as `-8`, never `+8`.
fn turn(was: u8, now: u8) -> i32 {
    let steps = i32::from(now.wrapping_sub(was) & ENCODER_MASK);
    if steps > 7 { steps - 16 } else { steps }
}

/// A slot's position field at `at`: ten bits of a 16-bit little-endian pair, the other six
/// masked away because the descriptor says nothing about them.
fn position(report: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([report[at], report[at + 1]]) & STRIP_MASK
}

/// What a strip's frame means, in one place so the rig can overturn it.
///
/// The 49-byte report carries no touch flag: the descriptor declares a `touch` item on the
/// position bytes without naming a bit, and the document instead says the position is zero when
/// released (inventory §5 item 1). The inference taken here is that second reading, with one
/// condition the document does not state: a strip that was already up is not being released, so
/// a stream that opens at zero, or a strip that stays at zero, says nothing.
///
/// The cost is a finger resting at the very bottom of a strip, which reads as zero and produces
/// no [`TouchKind::Touched`] until it moves. If the rig shows a real flag, this function is the
/// only thing that has to change.
fn touch_kind(touched: bool, position: u16) -> Option<TouchKind> {
    match (touched, position != 0) {
        (false, false) => None,
        (false, true) => Some(TouchKind::Touched),
        (true, true) => Some(TouchKind::Moved),
        (true, false) => Some(TouchKind::Released),
    }
}

/// Why a [`Device`] could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// No Jam on the bus.
    NotConnected,
    /// The interface is held by another program: NI's agent, the Maschine app, or another
    /// Deckard. Not fatal: report it and keep running, and try again on the next scan.
    Busy,
    /// Anything else: no HID backend, no permission, no usable interface.
    Io(String),
}

impl std::fmt::Display for OpenError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OpenError::NotConnected => write!(f, "no Maschine Jam connected"),
            OpenError::Busy => write!(f, "the Maschine Jam's HID interface is held by another program"),
            OpenError::Io(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for OpenError {}

/// An open HID interface's reports: all a [`Device`] needs of it, so a fake can stand in
/// for the hardware in tests.
pub trait Transport {
    /// Fill `buf` with one input report, waiting up to `timeout_ms` for one (0 does not
    /// wait). 0 means no report came.
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, String>;

    /// Send one output report.
    fn write(&self, report: &[u8]) -> Result<(), String>;
}

/// Where a [`Device`]'s interface comes from: the HID backend, or a test's fake.
pub trait Opener {
    /// The interface, or why it could not be had.
    fn open(&mut self) -> Result<Box<dyn Transport>, OpenError>;
}

/// How much one read can carry. A report is 17 bytes for the buttons and 49 for the strips; the
/// buffer is larger than either so a longer report arrives whole and is refused by the decoder,
/// rather than truncated into something that looks like a real one.
const READ_BUF: usize = 64;

/// An open Jam: its HID interface, shared with NI's agents if they run.
pub struct Device {
    /// The interface; [`None`] once closed, which is what drops writes.
    transport: Option<Box<dyn Transport>>,
    decoder: Decoder,
}

impl Device {
    /// The first Jam connected: interface 0, interrupt IN `0x81` / OUT `0x01`.
    ///
    /// Nothing is written on open: the Jam has no init sequence, and LED state is pushed
    /// by [`Device::write_leds`] when the caller has some. One attempt, no retry loop: a
    /// held or absent interface answers at once so the caller can keep running.
    pub fn open() -> Result<Device, OpenError> {
        Device::open_with(&mut HidOpener)
    }

    /// The same over an injected interface (a test's fake).
    pub fn open_with(opener: &mut dyn Opener) -> Result<Device, OpenError> {
        let transport = opener.open()?;
        Ok(Device { transport: Some(transport), decoder: Decoder::new() })
    }

    /// Is the interface open? A closed device drops writes and reads nothing.
    pub fn is_open(&self) -> bool {
        self.transport.is_some()
    }

    /// Wait up to `timeout_ms` for input; the events of every report that came.
    ///
    /// A short, foreign or wrong-id report decodes to nothing (the [`Decoder`] refuses
    /// it): reports are never treated as a release for having the wrong shape.
    pub fn poll(&mut self, timeout_ms: i32, out: &mut Vec<Event>) -> Result<(), String> {
        let Some(transport) = self.transport.as_mut() else { return Ok(()) };
        let mut buf = [0u8; READ_BUF];
        let mut wait = timeout_ms;
        loop {
            let n = transport.read_timeout(&mut buf, wait)?;
            if n == 0 {
                return Ok(());
            }
            self.decoder.decode(&buf[..n], out);
            wait = 0;
        }
    }

    /// Send an output report (LEDs: 0x80 the buttons, 0x81 the tops, matrix and groups, 0x82
    /// the Smart Strips' meters).
    /// A closed device drops it silently.
    pub fn write(&self, report: &[u8]) -> Result<(), String> {
        match &self.transport {
            Some(transport) => transport.write(report),
            None => Ok(()),
        }
    }

    /// Show these LEDs: the banks that changed since the last flush, in bank order (0x80,
    /// 0x81, 0x82) and whole (67, 82 and 91 bytes). A closed device drops the write and leaves
    /// the banks dirty, so they go out when the device comes back.
    pub fn write_leds(&self, leds: &mut leds::Leds) -> Result<(), String> {
        if !self.is_open() {
            return Ok(());
        }
        for report in leds.flush() {
            self.write(report)?;
        }
        Ok(())
    }

    /// Release the interface, and return every release the caller still has to deliver:
    /// no button may stay stuck down and no strip may stay touched (unplugging mid-press or
    /// mid-slide is the case that matters).
    ///
    /// All three LED banks are darkened best-effort, so the hardware keeps no stale lights
    /// (nor a strip meter left lit). The
    /// `Leds` the caller kept still holds the state: reconnect and call
    /// [`Device::write_leds`] to light the device again.
    pub fn close(&mut self) -> Vec<Event> {
        let mut released = Vec::new();
        self.decoder.flush(&mut released);
        if let Some(transport) = self.transport.take() {
            // Best effort by design: this runs after an unplug as often as not, and a
            // device that is already gone cannot be darkened.
            let _ = transport.write(&dark::<{ leds::BUTTON_BANK }>(0x80));
            let _ = transport.write(&dark::<{ leds::MATRIX_BANK }>(0x81));
            let _ = transport.write(&dark::<{ leds::STRIP_BANK }>(0x82));
            // Dropping the transport releases the interface.
        }
        released
    }
}

/// A whole LED bank with every LED off: the prefix byte, then zeros.
fn dark<const N: usize>(prefix: u8) -> [u8; N] {
    let mut report = [0u8; N];
    report[0] = prefix;
    report
}

/// The real HID backend's opener.
pub struct HidOpener;

impl Opener for HidOpener {
    fn open(&mut self) -> Result<Box<dyn Transport>, OpenError> {
        let api = hidapi::HidApi::new().map_err(|error| OpenError::Io(error.to_string()))?;
        // Shared with NI's agent (macOS; elsewhere HID devices open shared).
        #[cfg(target_os = "macos")]
        api.set_open_exclusive(false);
        let mut interfaces = Vec::new();
        for info in api.device_list() {
            if info.vendor_id() != VENDOR || info.product_id() != PRODUCT {
                continue;
            }
            // Some backends do not report an interface (-1): the one they list is it.
            if info.interface_number() == INTERFACE || info.interface_number() < 0 {
                return open_at(&api, info);
            }
            interfaces.push(info.interface_number());
        }
        if interfaces.is_empty() {
            return Err(OpenError::NotConnected);
        }
        Err(OpenError::Io(format!("Maschine Jam: no HID interface {INTERFACE} (found {interfaces:?})")))
    }
}

/// Open one interface of the Jam.
fn open_at(api: &hidapi::HidApi, info: &hidapi::DeviceInfo) -> Result<Box<dyn Transport>, OpenError> {
    let hid = api.open_path(info.path()).map_err(classify)?;
    Ok(Box::new(Hid { hid }))
}

/// Map the backend's open error: an interface another program holds is [`OpenError::Busy`],
/// an absent device [`OpenError::NotConnected`], the rest an IO error.
///
/// The words are the backends' own (IOKit's exclusive access, Windows' access denied,
/// hidraw's EBUSY) and are unverified against hardware until the HIL step: a wrong guess
/// costs a typed error, never an open device.
fn classify(error: hidapi::HidError) -> OpenError {
    const HELD: [&str; 4] = ["exclusive access", "busy", "access is denied", "not permitted"];
    let message = error.to_string();
    let lower = message.to_ascii_lowercase();
    if HELD.iter().any(|held| lower.contains(held)) {
        return OpenError::Busy;
    }
    if lower.contains("not found") || lower.contains("no such device") {
        return OpenError::NotConnected;
    }
    OpenError::Io(message)
}

/// The HID backend's interface.
struct Hid {
    hid: hidapi::HidDevice,
}

impl Transport for Hid {
    fn read_timeout(&mut self, buf: &mut [u8], timeout_ms: i32) -> Result<usize, String> {
        self.hid.read_timeout(buf, timeout_ms).map_err(|error| error.to_string())
    }

    fn write(&self, report: &[u8]) -> Result<(), String> {
        self.hid.write(report).map(|_| ()).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// Report 0x01 with the given `(byte, mask)` bits set: 17 bytes, report id first, and
    /// every other bit clear (byte 1 is the encoder, byte 0 the report id).
    fn report(bits: &[(usize, u8)]) -> [u8; 17] {
        let mut r = [0u8; 17];
        r[0] = 0x01;
        for &(byte, mask) in bits {
            r[byte] |= mask;
        }
        r
    }

    /// The events one report decodes to.
    fn decode(decoder: &mut Decoder, report: &[u8]) -> Vec<Event> {
        let mut out = Vec::new();
        decoder.decode(report, &mut out);
        out
    }

    /// Report 0x01 with the encoder's low nibble at `position` and every button up.
    fn at(position: u8) -> [u8; REPORT_LEN] {
        report(&[(1, position & 0x0f)])
    }

    /// A decoder whose last report left the encoder at `position`: the baseline a turn is
    /// measured from.
    fn turned_to(position: u8) -> Decoder {
        let mut decoder = Decoder::new();
        decode(&mut decoder, &at(position));
        decoder
    }

    #[test]
    fn matrix_press_and_release() {
        let mut decoder = Decoder::new();
        let press = [0x01, 0, 0, 0, 0x04, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let release = [0x01, 0, 0, 0, 0x00, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        assert_eq!(decode(&mut decoder, &press), vec![Event::Button("matrix_1_1", true)]);
        assert_eq!(decode(&mut decoder, &release), vec![Event::Button("matrix_1_1", false)]);
    }

    #[test]
    fn group_a_and_play_decode_by_name() {
        let mut decoder = Decoder::new();
        // A report carries every button's state: a byte left clear is a release, not a
        // silence, so the two must be pressed together to be held together.
        assert_eq!(
            decode(&mut decoder, &report(&[(12, 0x04), (15, 0x04)])),
            vec![Event::Button("group_a", true), Event::Button("play", true)]
        );
        assert_eq!(decode(&mut decoder, &report(&[])), vec![Event::Button("group_a", false), Event::Button("play", false)]);
    }

    #[test]
    fn reserved_bits_are_ignored() {
        // Byte 2 is not reserved on the Jam: all eight of its bits are known buttons, so the
        // plan's "byte 2 = 0xFF" case is those eight presses and nothing else.
        let byte_2_full = decode(&mut Decoder::new(), &report(&[(2, 0xff)]));
        assert_eq!(byte_2_full.len(), 8, "{byte_2_full:?}");
        assert_eq!(byte_2_full[0], Event::Button("song", true));
        // Byte 16's top two bits are the report's only unused ones: they decode to nothing.
        assert!(decode(&mut Decoder::new(), &report(&[(16, 0xc0)])).is_empty());
        // Byte 1's high nibble is unused beside the encoder's low nibble.
        assert!(decode(&mut Decoder::new(), &report(&[(1, 0xf0)])).is_empty());
        // An unknown bit beside a known one only loses itself.
        assert_eq!(decode(&mut Decoder::new(), &report(&[(16, 0xc4)])), vec![Event::Button("select", true)]);
        // A short or foreign report decodes to nothing: no panic, no release storm.
        assert!(decode(&mut Decoder::new(), &[]).is_empty());
        assert!(decode(&mut Decoder::new(), &[0x01, 0x00]).is_empty());
        assert!(decode(&mut Decoder::new(), &[0x02; 17]).is_empty());
    }

    #[test]
    fn roll_keeps_exact_order() {
        let mut decoder = Decoder::new();
        let mut out = Vec::new();
        decoder.decode(&report(&[(4, 0x04)]), &mut out);
        decoder.decode(&report(&[(4, 0x04), (4, 0x08)]), &mut out);
        decoder.decode(&report(&[(4, 0x08)]), &mut out);
        decoder.decode(&report(&[]), &mut out);
        assert_eq!(
            out,
            vec![
                Event::Button("matrix_1_1", true),
                Event::Button("matrix_1_2", true),
                Event::Button("matrix_1_1", false),
                Event::Button("matrix_1_2", false),
            ]
        );
    }

    #[test]
    fn a_notch_each_way_is_one_click() {
        let mut decoder = turned_to(0x0);
        assert_eq!(decode(&mut decoder, &at(0x1)), vec![Event::Wheel(1)]);
        assert_eq!(decode(&mut decoder, &at(0x0)), vec![Event::Wheel(-1)]);
    }

    #[test]
    fn the_first_report_is_a_baseline_not_a_turn() {
        // A device opened mid-rotation has no previous position: its first report says where
        // the encoder is, so it cannot say how far it went.
        assert!(decode(&mut Decoder::new(), &at(0x7)).is_empty());
    }

    #[test]
    fn a_turn_down_wraps_onto_the_last_click() {
        // 0x0 less one click is 0xF: one click anticlockwise, not fifteen clockwise.
        let mut decoder = turned_to(0x0);
        assert_eq!(decode(&mut decoder, &at(0xf)), vec![Event::Wheel(-1)]);
    }

    #[test]
    fn a_turn_up_wraps_onto_the_first_click() {
        let mut decoder = turned_to(0xf);
        assert_eq!(decode(&mut decoder, &at(0x0)), vec![Event::Wheel(1)]);
    }

    #[test]
    fn a_fast_spin_keeps_its_magnitude() {
        // One report carries up to a signed 4-bit count, and MJ1 keeps the magnitude
        // (ParameterHandlerJam scales it, the arranger moves loop points by it): a spin must
        // arrive as one `Wheel(3)`, neither three events nor a flattened `+1`.
        let mut decoder = turned_to(0x0);
        assert_eq!(decode(&mut decoder, &at(0x3)), vec![Event::Wheel(3)]);
        // Half a turn away is read as the shorter way round: eight steps reads as `-8`, the
        // counter's own bound (a signed 4-bit wire count cannot say `+8`).
        assert_eq!(decode(&mut decoder, &at(0xb)), vec![Event::Wheel(-8)]);
    }

    #[test]
    fn a_still_encoder_is_no_event() {
        let mut decoder = turned_to(0x5);
        assert!(decode(&mut decoder, &at(0x5)).is_empty());
        // Byte 1's high nibble is not the encoder: it never turns it.
        assert!(decode(&mut decoder, &report(&[(1, 0xf5)])).is_empty());
    }

    #[test]
    fn a_press_or_a_touch_is_not_a_turn() {
        // Three separate signals: the tap and the capacitive touch are switches, so neither
        // can produce a wheel event, and only a change of nibble produces one.
        let mut decoder = turned_to(0x0);
        assert_eq!(decode(&mut decoder, &report(&[(16, 0x10)])), vec![Event::Button("encoder_press", true)]);
        assert_eq!(decode(&mut decoder, &report(&[])), vec![Event::Button("encoder_press", false)]);
        assert_eq!(decode(&mut decoder, &report(&[(16, 0x08)])), vec![Event::Button("encoder_touch", true)]);
        assert_eq!(decode(&mut decoder, &report(&[])), vec![Event::Button("encoder_touch", false)]);
        // A press landing while the encoder stands still: the nibble is unchanged, so the
        // report carries the press alone.
        let mut decoder = turned_to(0x6);
        assert_eq!(decode(&mut decoder, &report(&[(1, 0x06), (16, 0x10)])), vec![Event::Button("encoder_press", true)]);
    }

    #[test]
    fn a_button_and_a_turn_in_one_report_arrive_turn_first() {
        // One report can change both. The events come in report order: the encoder at byte 1
        // before the buttons at byte 2 on.
        let mut decoder = turned_to(0x0);
        assert_eq!(decode(&mut decoder, &report(&[(1, 0x02), (15, 0x04)])), vec![Event::Wheel(2), Event::Button("play", true)]);
    }

    #[test]
    fn flush_releases_what_is_held() {
        let mut decoder = Decoder::new();
        let mut out = Vec::new();
        decoder.decode(&report(&[(4, 0x04), (15, 0x04)]), &mut out);
        out.clear();
        decoder.flush(&mut out);
        assert_eq!(out, vec![Event::Button("matrix_1_1", false), Event::Button("play", false)]);
        // Nothing left to release, and the next press still reports as a press.
        out.clear();
        decoder.flush(&mut out);
        assert!(out.is_empty());
        assert_eq!(decode(&mut decoder, &report(&[(4, 0x04)])), vec![Event::Button("matrix_1_1", true)]);
    }

    #[test]
    fn table_covers_slice_one_names() {
        let mut names: Vec<&str> = BUTTONS.iter().map(|&(_, _, name)| name).collect();
        names.sort_unstable();
        let unique = names.len();
        names.dedup();
        assert_eq!(names.len(), unique, "duplicate hid name");
        for transport in ["shift", "play", "rec", "left", "right", "tempo", "grid", "solo", "mute", "select"] {
            assert!(names.contains(&transport), "{transport}");
        }
        for row in 1..=8 {
            for col in 1..=8 {
                let name = format!("matrix_{row}_{col}");
                assert!(names.contains(&name.as_str()), "{name}");
            }
        }
    }
    /// A HID interface in memory: reports wait in a queue, writes are recorded. It is
    /// shared with the opener that hands it out, so a test keeps the log.
    #[derive(Clone, Default)]
    struct Fake(Arc<Mutex<FakeInner>>);

    #[derive(Default)]
    struct FakeInner {
        /// The reports the device would send, in order.
        reports: VecDeque<Vec<u8>>,
        /// The output reports written, in order.
        writes: Vec<Vec<u8>>,
    }

    impl Fake {
        /// Queue a report as if the device had sent it.
        fn send(&self, report: &[u8]) {
            self.0.lock().unwrap().reports.push_back(report.to_vec());
        }

        /// Every output report written so far, in order.
        fn writes(&self) -> Vec<Vec<u8>> {
            self.0.lock().unwrap().writes.clone()
        }
    }

    impl Transport for Fake {
        fn read_timeout(&mut self, buf: &mut [u8], _timeout_ms: i32) -> Result<usize, String> {
            let Some(report) = self.0.lock().unwrap().reports.pop_front() else { return Ok(0) };
            let n = report.len().min(buf.len());
            buf[..n].copy_from_slice(&report[..n]);
            Ok(n)
        }

        fn write(&self, report: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().writes.push(report.to_vec());
            Ok(())
        }
    }

    /// An opener with a [`Fake`] interface behind it, or the error it refuses with.
    struct FakeOpener {
        fake: Fake,
        /// What opening answers instead of a device, if anything.
        refusal: Option<OpenError>,
        /// How many times it was asked to open.
        attempts: usize,
    }

    impl FakeOpener {
        /// An opener whose Jam answers.
        fn new() -> FakeOpener {
            FakeOpener { fake: Fake::default(), refusal: None, attempts: 0 }
        }

        /// An opener that refuses every attempt with `error`.
        fn refusing(error: OpenError) -> FakeOpener {
            FakeOpener { fake: Fake::default(), refusal: Some(error), attempts: 0 }
        }
    }

    impl Opener for FakeOpener {
        fn open(&mut self) -> Result<Box<dyn Transport>, OpenError> {
            self.attempts += 1;
            match &self.refusal {
                Some(error) => Err(error.clone()),
                None => Ok(Box::new(self.fake.clone())),
            }
        }
    }

    #[test]
    fn close_releases_held_buttons_and_darkens_leds() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        fake.send(&report(&[(4, 0x04), (15, 0x04)]));
        let mut events = Vec::new();
        device.poll(0, &mut events).expect("the fake has reports to read");
        assert_eq!(events, vec![Event::Button("matrix_1_1", true), Event::Button("play", true)]);

        // Unplugging mid-press: close must hand back the releases, not leave them stuck.
        assert_eq!(device.close(), vec![Event::Button("matrix_1_1", false), Event::Button("play", false)]);
        let writes = fake.writes();
        assert_eq!(writes.len(), 3, "all three LED banks are darkened: {writes:?}");
        let mut dark_buttons = vec![0u8; leds::BUTTON_BANK];
        dark_buttons[0] = 0x80;
        assert_eq!(writes[0], dark_buttons, "every button LED off");
        let mut dark_matrix = vec![0u8; leds::MATRIX_BANK];
        dark_matrix[0] = 0x81;
        assert_eq!(writes[1], dark_matrix, "every matrix and group LED off");
        let mut dark_strips = vec![0u8; leds::STRIP_BANK];
        dark_strips[0] = 0x82;
        assert_eq!(writes[2], dark_strips, "every strip meter segment off");
        assert!(!device.is_open(), "close released the interface");

        // A second close releases nothing and writes nothing.
        assert!(device.close().is_empty());
        assert_eq!(fake.writes().len(), 3, "nothing more to darken");
    }

    #[test]
    fn close_darkens_the_strip_meters_too() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut leds = leds::Leds::default();
        // Strip 6 (row F), segment 11: payload 5 * 11 + 10 = 65, so wire index 66.
        assert!(leds.set_strip_segment(5, 11, leds::PALETTE_BRIGHT));
        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        device.write_leds(&mut leds).expect("bank 0x82 was dirty");
        let lit = fake.writes();
        assert_eq!(lit.len(), 1, "only the strip bank changed: {lit:?}");
        assert_eq!(lit[0].len(), leds::STRIP_BANK, "the whole meter, not the segment that changed");
        assert_eq!(lit[0][66], leds::PALETTE_BRIGHT, "the segment set before the close");

        // Unplugged: the meter goes dark like the other banks, so no strip stays lit.
        device.close();
        let writes = fake.writes();
        let prefixes: Vec<u8> = writes.iter().map(|report| report[0]).collect();
        assert_eq!(prefixes, vec![0x82, 0x80, 0x81, 0x82], "the lit meter, then every bank dark: {writes:?}");
        let mut dark_strips = vec![0u8; leds::STRIP_BANK];
        dark_strips[0] = 0x82;
        assert_eq!(writes[3], dark_strips, "every strip meter segment is off");
    }

    #[test]
    fn a_held_interface_opens_busy_without_hanging() {
        // NI's agent holds the Jam: open answers Busy once and returns at once.
        let mut opener = FakeOpener::refusing(OpenError::Busy);
        let started = Instant::now();
        let Err(error) = Device::open_with(&mut opener) else { panic!("a held interface must not open") };
        assert_eq!(error, OpenError::Busy);
        assert!(started.elapsed() < Duration::from_secs(1), "open waited {:?}: it must not block", started.elapsed());
        assert_eq!(opener.attempts, 1, "one attempt: no retry loop behind open");
    }

    #[test]
    fn an_absent_device_opens_not_connected() {
        let mut opener = FakeOpener::refusing(OpenError::NotConnected);
        let Err(error) = Device::open_with(&mut opener) else { panic!("an absent device must not open") };
        assert_eq!(error, OpenError::NotConnected);
        assert_eq!(opener.attempts, 1);
    }

    #[test]
    fn a_closed_device_drops_led_writes() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        let mut leds = leds::Leds::default();
        assert!(leds.set("play", leds::BRIGHT));
        device.close();
        assert_eq!(device.write_leds(&mut leds), Ok(()), "a closed device swallows the write");
        assert_eq!(fake.writes().len(), 3, "only close's own blackout was written");
    }

    #[test]
    fn reopening_sends_the_whole_led_bank() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut leds = leds::Leds::default();
        assert!(leds.set("play", leds::BRIGHT));
        assert!(leds.set("matrix_1_1", leds::palette(6, 3)));

        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        device.write_leds(&mut leds).expect("both banks were dirty");
        assert_eq!(fake.writes().len(), 2);
        device.close();
        let before = fake.writes().len();

        // Replugged: the bank goes out whole, with the state set before the close in it.
        assert!(leds.set("group_a", leds::palette(0, 3)));
        let device = Device::open_with(&mut opener).expect("the fake Jam reopens");
        device.write_leds(&mut leds).expect("one bank was dirty");
        let writes = fake.writes();
        assert_eq!(writes.len(), before + 1, "only bank 0x81 changed");
        let bank = &writes[before];
        assert_eq!(bank.len(), leds::MATRIX_BANK, "the whole payload, not the byte that changed");
        assert_eq!(bank[0], 0x81);
        assert_eq!(bank[9], leds::palette(6, 3), "matrix_1_1 kept its colour across the close");
        assert_eq!(bank[73], leds::palette(0, 3), "group_a is offset 72");
        assert_eq!(bank[81], 0, "the payload's last byte is sent, not truncated");
    }

    #[test]
    fn short_and_foreign_reports_decode_to_nothing() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        fake.send(&[0x01, 0x00, 0x00]);
        fake.send(&[0x02; REPORT_LEN]);
        fake.send(&[0x00; REPORT_LEN]);
        let mut events = Vec::new();
        device.poll(0, &mut events).expect("the fake has reports to read");
        assert!(events.is_empty(), "nothing to decode: {events:?}");

        // The device still decodes after the noise: nothing was left in a stuck state.
        fake.send(&report(&[(4, 0x04)]));
        device.poll(0, &mut events).expect("the fake has reports to read");
        assert_eq!(events, vec![Event::Button("matrix_1_1", true)]);
    }

    #[test]
    fn a_short_report_is_not_a_release() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        fake.send(&report(&[(4, 0x04)]));
        let mut events = Vec::new();
        device.poll(0, &mut events).expect("the fake has reports to read");
        assert_eq!(events, vec![Event::Button("matrix_1_1", true)]);
        events.clear();

        // A truncated report is not the all-clear: the cell stays held until a 17-byte one.
        fake.send(&[0x01, 0x00]);
        device.poll(0, &mut events).expect("the fake has reports to read");
        assert!(events.is_empty(), "a short report is no release: {events:?}");
    }

    /// Report 0x02 with each given strip's primary position at `1 + 6*strip + 2`, written
    /// little-endian 10-bit; every other byte zero. The offsets stay literal here so a wrong
    /// constant in the decoder cannot pass its own test.
    fn strips(positions: &[(usize, u16)]) -> [u8; 49] {
        let mut report = [0u8; 49];
        report[0] = 0x02;
        for &(strip, raw) in positions {
            let at = 1 + 6 * strip + 2;
            report[at..at + 2].copy_from_slice(&raw.to_le_bytes());
        }
        report
    }

    /// The same report with one strip's second finger (dual touch) set as well.
    fn dual(strip: usize, primary: u16, second: u16) -> [u8; 49] {
        let mut report = strips(&[(strip, primary)]);
        let at = 1 + 6 * strip + 4;
        report[at..at + 2].copy_from_slice(&second.to_le_bytes());
        report
    }

    /// The strip events of one report as `(strip, kind, position)`: what a caller sees.
    fn touches(decoder: &mut Decoder, report: &[u8]) -> Vec<(u8, TouchKind, f64)> {
        decode(decoder, report)
            .into_iter()
            .map(|event| match event {
                Event::Touch { strip, kind, pos, .. } => (strip, kind, pos),
                other => panic!("a strip report decoded to {other:?}"),
            })
            .collect()
    }

    /// A normalised position within f64 noise of `expected`.
    fn about(pos: f64, expected: f64) -> bool {
        (pos - expected).abs() < 1e-9
    }

    /// Exactly one strip event, for `strip` and `kind`, at `expected` (0..1).
    fn one_strip_event(events: &[(u8, TouchKind, f64)], strip: u8, kind: TouchKind, expected: f64) {
        assert_eq!(events.len(), 1, "one strip, one event: {events:?}");
        assert_eq!((events[0].0, events[0].1), (strip, kind), "{events:?}");
        assert!(about(events[0].2, expected), "position {} is not {expected}: {events:?}", events[0].2);
    }

    #[test]
    fn a_strip_touch_carries_its_index_kind_and_position() {
        let mut decoder = Decoder::new();
        // Strip 3's primary field is bytes 15-16, 10-bit little-endian: 512 of a 0..1023 travel.
        // The scripts take 0..1 (`JamControllerMK1:onTouchEvent` maps it with `Value * 2 - 1`),
        // so the raw is divided by 1023 here, once, and the scripts never see 0..1023.
        let events = touches(&mut decoder, &strips(&[(3, 512)]));
        one_strip_event(&events, 3, TouchKind::Touched, 512.0 / 1023.0);
        assert!((events[0].2 - 0.5005).abs() < 1e-4, "about half way up: {events:?}");
    }

    #[test]
    fn a_slide_is_a_move_not_a_second_touch() {
        let mut decoder = Decoder::new();
        one_strip_event(&touches(&mut decoder, &strips(&[(3, 512)])), 3, TouchKind::Touched, 512.0 / 1023.0);
        // The finger is still down, so the frame is a move: a script that counts a second
        // `touched` would arm its double-touch countdown on every slide frame.
        one_strip_event(&touches(&mut decoder, &strips(&[(3, 768)])), 3, TouchKind::Moved, 768.0 / 1023.0);
    }

    #[test]
    fn a_lift_comes_back_as_a_release() {
        let mut decoder = Decoder::new();
        touches(&mut decoder, &strips(&[(3, 900)]));
        // The lift is inferred from the position going to zero: the packet documents no touch
        // flag (inventory §5 item 1), so this reading is the rig's to overturn.
        one_strip_event(&touches(&mut decoder, &strips(&[])), 3, TouchKind::Released, 0.0);
        // Released once, not every frame: the strip is up from here on.
        assert!(touches(&mut decoder, &strips(&[])).is_empty());
    }

    #[test]
    fn two_strips_in_one_report_arrive_in_strip_order() {
        let mut decoder = Decoder::new();
        // The slots are read in order, so two fingers arrive ascending whatever order the
        // caller names them in.
        let events = touches(&mut decoder, &strips(&[(6, 900), (1, 100)]));
        assert_eq!(events.len(), 2, "{events:?}");
        assert_eq!((events[0].0, events[0].1), (1, TouchKind::Touched), "{events:?}");
        assert_eq!((events[1].0, events[1].1), (6, TouchKind::Touched), "{events:?}");
        assert!(about(events[0].2, 100.0 / 1023.0) && about(events[1].2, 900.0 / 1023.0), "{events:?}");
    }

    #[test]
    fn a_button_report_between_two_strip_reports_leaves_both_intact() {
        let mut decoder = Decoder::new();
        touches(&mut decoder, &strips(&[(3, 400)]));
        assert_eq!(decode(&mut decoder, &report(&[(15, 0x04)])), vec![Event::Button("play", true)]);
        // A strip report carries no button bits: it neither clears nor re-emits `play`.
        one_strip_event(&touches(&mut decoder, &strips(&[(3, 500)])), 3, TouchKind::Moved, 500.0 / 1023.0);
        assert!(decode(&mut decoder, &report(&[(15, 0x04)])).is_empty(), "play is still held, not re-emitted");
        one_strip_event(&touches(&mut decoder, &strips(&[(3, 0)])), 3, TouchKind::Released, 0.0);
    }

    #[test]
    fn a_strip_report_of_the_wrong_shape_decodes_to_nothing() {
        let mut decoder = Decoder::new();
        let full = strips(&[(3, 512)]);
        assert!(decode(&mut decoder, &full[..48]).is_empty(), "a byte short is no strip report");
        let mut long = full.to_vec();
        long.push(0);
        assert!(decode(&mut decoder, &long).is_empty(), "a byte over is no strip report");
        assert!(decode(&mut decoder, &[0x03; 49]).is_empty(), "a foreign id is no strip report");
        // Neither report left a strip held: the real one still opens with a touch.
        one_strip_event(&touches(&mut decoder, &full), 3, TouchKind::Touched, 512.0 / 1023.0);
    }

    #[test]
    fn a_stream_starting_at_zero_owes_no_releases() {
        let mut decoder = Decoder::new();
        // The first frame of a stream can show every strip at zero. No strip was touched yet,
        // so that is silence, not eight releases (the state starts all-released, as the
        // buttons' does).
        assert!(decode(&mut decoder, &strips(&[])).is_empty());
        let mut out = Vec::new();
        decoder.flush(&mut out);
        assert!(out.is_empty(), "nothing was held: {out:?}");
    }

    #[test]
    fn close_releases_a_strip_still_touched() {
        let mut opener = FakeOpener::new();
        let fake = opener.fake.clone();
        let mut device = Device::open_with(&mut opener).expect("the fake Jam opens");
        fake.send(&strips(&[(3, 700)]));
        let mut events = Vec::new();
        device.poll(0, &mut events).expect("the fake has reports to read");
        one_strip_event(
            &events
                .into_iter()
                .map(|event| match event {
                    Event::Touch { strip, kind, pos, .. } => (strip, kind, pos),
                    other => panic!("a strip report decoded to {other:?}"),
                })
                .collect::<Vec<_>>(),
            3,
            TouchKind::Touched,
            700.0 / 1023.0,
        );

        // Unplugging mid-slide: the strip comes back up, never stuck touched.
        let released = device.close();
        assert_eq!(released.len(), 1, "{released:?}");
        match released[0] {
            Event::Touch { strip: 3, kind: TouchKind::Released, pos, .. } => assert_eq!(pos, 0.0),
            other => panic!("close returned {other:?}"),
        }
    }

    #[test]
    fn a_second_finger_rides_along_and_is_not_a_third_event() {
        let mut decoder = Decoder::new();
        // The dual field is carried, not decoded into events: a second event for the same
        // strip would be a phantom finger to the scripts, which key on `TouchID` alone.
        let events = decode(&mut decoder, &dual(4, 100, 800));
        assert_eq!(events.len(), 1, "one strip is one event: {events:?}");
        match events[0] {
            Event::Touch { strip: 4, kind: TouchKind::Touched, pos, dual } => {
                assert!(about(pos, 100.0 / 1023.0), "the primary finger: {pos}");
                let second = dual.expect("the second finger is carried");
                assert!(about(second, 800.0 / 1023.0), "the second finger: {second}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_upper_bits_of_a_position_are_unknown_not_a_position() {
        let mut decoder = Decoder::new();
        // The descriptor declares no mask: ten bits sit in a 16-bit pair, so the top six are
        // unknown and must not leak into the position.
        let events = touches(&mut decoder, &strips(&[(2, 0xfc00 | 512)]));
        one_strip_event(&events, 2, TouchKind::Touched, 512.0 / 1023.0);
    }

    #[test]
    fn a_repeated_frame_is_delivered_not_coalesced() {
        let mut decoder = Decoder::new();
        touches(&mut decoder, &strips(&[(3, 512)]));
        // Repeated frames with an unchanged position are normal, and MJ1 recomputes `Delta`
        // itself: the driver delivers them rather than suppressing or inventing state.
        one_strip_event(&touches(&mut decoder, &strips(&[(3, 512)])), 3, TouchKind::Moved, 512.0 / 1023.0);
    }
}
