//! One geometry table for every MK3 surface, and nothing else.
//!
//! The on-screen egui panel and the browser page paint the *same* surface, so
//! neither may carry a rectangle of its own: both read this table. A moved
//! control moves here, once.
//!
//! The geometry is the jamulator fork's `controller-mk3` stage, transcribed
//! from `~/jamini-jamulator/css/jamulator.scss` lines ~1201-1522: the stage is
//! `1518 x 1382`, and every control below is placed by the fork's own
//! percentages of that stage (`pct(left, top, w, h)` keeps the fork's numbers
//! literally, so a typo'd percentage reads as a wrong number, not a wrong
//! formula). There is no grid arithmetic and no margin/gap constant anywhere:
//! the fork has none. Do not re-derive these numbers and do not "improve"
//! them — where a value looks odd, it is a measurement.
//!
//! Relationships (the fork's, kept):
//! - the display bezel (`mk3-display-box`: 23.059%, 1.882%, 74.048%, 30.391%)
//!   sits behind the two screens; the eight display buttons run above them;
//! - the eight knobs run under the screens; the jog sits left of the pads with
//!   its four detent dots around it, and the wheel's push and four directions sit
//!   ON the jog and its pips, as the hardware builds one 4-D wheel. The four
//!   directions paint their own caps; the press paints none ([`Cap::Bare`]), so the
//!   jog's disc is the chrome and the press's rect is the disc's middle;
//! - the pads are a 4 x 4 grid with pad 1 at the bottom left, numbered upward, four
//!   to a row, as the hardware numbers them;
//! - the touch strip is the fork's placeholder bar with its dot row above it;
//! - the wheel's four-way push has no fork counterpart: the fork's jog has no
//!   ring. The four directions are centred on the jog's own detent pips, which is
//!   why they are the one documented overlap in the table (with the push itself).
//!
//! Decoration that is not a control has no id and lives outside this table:
//! the display bezel, the MASCHINE logo, the four jog dots and the strip's dot
//! row. Each painter carries those few rectangles as named constants citing
//! the fork's selector, and the served page carries them as static HTML/CSS.
//!
//! Button ids are the `NI.HW` names the MK3 reports (`deckard_mk3::Event::Button`),
//! so no painter needs a translation table. They come from what the repo already
//! names: the driver's `BUTTONS` table where an LED (`BUTTON_LEDS`, via
//! `names::light`) or a script name exists. Left out, and why: the knobs'
//! touches (`BUTTON_CAP_1..8`) ride with their knob control, and the jog's touch
//! (`BUTTON_WHEEL_TOUCH`) rides with the jog — `Kind` covers what a painter
//! draws differently, and neither touch draws on its own.
//!
//! Labels are the fork's own silkscreen (`index.html` lines 162-340), uppercased
//! by the painters the way the fork's CSS does: pads, knobs, the jog and the
//! display buttons carry no text in the fork, so their labels are empty.
//!
//! The table is ordered back-to-front (screens first, pads last), so `at` reads
//! it reversed: the control drawn on top wins the hit test. This module only
//! names `egui::Rect`/`Pos2` as geometry types; it never draws and needs no window.

use eframe::egui;

/// The panel's width in surface units: the fork's `width: 950px` stage is 1518 wide.
pub const WIDTH: f32 = 1518.0;
/// The panel's height in surface units: the fork's `aspect-ratio: 1518 / 1382`.
pub const HEIGHT: f32 = 1382.0;
/// A cap label's size in surface units: the silkscreen's own height. The on-screen
/// painter and the served page both read this — shrink-to-fit starts here.
pub const LABEL_SIZE: f32 = 15.5;

/// A rect from the fork's percentages of the stage, so the table keeps the
/// fork's numbers literally and paints nothing.
const fn pct(left: f32, top: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect {
        min: egui::Pos2 { x: left * WIDTH / 100.0, y: top * HEIGHT / 100.0 },
        max: egui::Pos2 { x: (left + w) * WIDTH / 100.0, y: (top + h) * HEIGHT / 100.0 },
    }
}

/// What a painter draws differently: one variant per drawn shape, no more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Pad,
    Button,
    Knob,
    Jog,
    Strip,
    Screen,
}

impl Kind {
    /// The lowercase name the browser page reads from `as_json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Pad => "pad",
            Kind::Button => "button",
            Kind::Knob => "knob",
            Kind::Jog => "jog",
            Kind::Strip => "strip",
            Kind::Screen => "screen",
        }
    }
}

/// The cap under the silkscreen: the fork's `btn-rgb` (dark translucent caps:
/// pads, display buttons, group buttons) versus the default silicon `btn-onoff`.
/// Only pads and buttons have a cap, and one button has none: the wheel's press sits on
/// the jog, which is the moulding you see there. Every other kind ignores this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Silicon,
    Rgb,
    /// No cap at all: the control is a touch target on a control that is already drawn.
    Bare,
}

impl Cap {
    /// The lowercase name the browser page reads from `as_json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Cap::Silicon => "silicon",
            Cap::Rgb => "rgb",
            Cap::Bare => "bare",
        }
    }
}

/// The cap the fork gives the named control: `Rgb` is the fork's `btn-rgb`
/// class (pads, `Mk3Mute1..8`, `Mk3GroupA..H` in `index.html`); everything
/// else is the default silicon `btn-onoff`, and the wheel's press is no cap at all.
/// Both painters read this, so the rule lives here once, never as a second list elsewhere.
pub fn cap(id: &str) -> Cap {
    if id.starts_with("pad") {
        return Cap::Rgb;
    }
    if let Some(rest) = id.strip_prefix("BUTTON_")
        && (rest.starts_with("SCREEN_") || rest.starts_with("GROUP_"))
    {
        return Cap::Rgb;
    }
    // The hardware has no button in the middle of the wheel: pushing it is pushing the jog, and the
    // core decides that from the gesture (a touch that turned nothing) rather than from a rect in
    // the middle of the disc — a rect there would swallow every drag that started on the wheel.
    if id == "BUTTON_WHEEL" {
        return Cap::Bare;
    }
    // The wheel's four directions are the ring itself: the reference panel draws no cap and no
    // arrow on them, only the jog's own detent dots around the chrome. They stay hit targets.
    if matches!(id, "BUTTON_WHEEL_UP" | "BUTTON_WHEEL_DOWN" | "BUTTON_WHEEL_LEFT" | "BUTTON_WHEEL_RIGHT") {
        return Cap::Bare;
    }
    Cap::Silicon
}

/// The small glyph NI prints to the left of a transport cap's word: the play triangle, the record
/// dot and the stop square. `None` on every cap whose print is words alone.
///
/// Both painters read this, so the three marks live here once rather than in each of them — and
/// the served page gets them through `as_json`, so the two surfaces cannot disagree about which
/// button carries which mark.
pub fn glyph(id: &str) -> Option<&'static str> {
    match id {
        "BUTTON_TRANSPORT_PLAY" => Some("▶"),
        "BUTTON_TRANSPORT_RECORD" => Some("●"),
        "BUTTON_TRANSPORT_STOP" => Some("■"),
        _ => None,
    }
}

/// One control both painters draw: its driver id, its drawn shape, its label, its rect.
#[derive(Debug, Clone, Copy)]
pub struct Control {
    pub id: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    /// The line printed under the label: what the control does when the shift layer is holding it,
    /// or the function NI's silkscreen names beside the main one (`CHANNEL` over `MIDI`,
    /// `VOLUME` over `(Velocity)`). Empty where the print carries one line only.
    pub sub: &'static str,
    pub rect: egui::Rect,
}

/// The whole surface, back-to-front: screens first, pads last, so the topmost
/// control wins [`at`]. Every percentage is the fork's (`jamulator.scss`
/// `#controller-mk3`); the comment per row names the fork's control or class.
static TABLE: [Control; 90] = [
    // The displays: the fork's `.mk3-screen-l/r` (30.567% x 17.077% at top 12.301%)
    // widened to the wells' own 34% x 20.2%, because the fork's inset image boxes left
    // the displays floating in their frame with a border on every side. They hang from
    // the display box's lower edge by the fork's own margin — `.mk3-display-box` ends at
    // 32.273%, the fork's screens at 29.378% — so the screens sit centred between the
    // mute row above (bottom 5.934%) and the box's edge. Taking the box's bottom instead
    // (top 11.6%) left 0.473% of bezel below the glass and 5.666% above it: the screens
    // read as sunk, which is the misplacement this row fixes.
    Control { id: "screen_left", kind: Kind::Screen, label: "Left screen", sub: "", rect: pct(24.600, 9.178, 34.000, 20.200) },
    Control { id: "screen_right", kind: Kind::Screen, label: "Right screen", sub: "", rect: pct(61.600, 9.178, 34.000, 20.200) },
    // The touch strip: the fork's `.mk3-strip-ph` bar (the dot row above it is
    // decoration, drawn by each painter, not a control).
    Control { id: "strip", kind: Kind::Strip, label: "Touch strip", sub: "", rect: pct(3.031, 64.256, 34.059, 3.618) },
    // The left column: Channel/Plugin/ArrowLeft/ArrowRight/File/Settings/Auto/
    // Macro are 7.642% x 2.750%; Arranger/Mixer/Browser/Sampling are double tall.
    Control { id: "BUTTON_CHANNEL", kind: Kind::Button, label: "Channel", sub: "MIDI", rect: pct(3.096, 3.256, 7.642, 2.750) },
    Control { id: "BUTTON_PLUGIN", kind: Kind::Button, label: "Plug-in", sub: "Instance", rect: pct(11.925, 3.256, 7.642, 2.750) },
    Control { id: "BUTTON_ARRANGE", kind: Kind::Button, label: "Arranger", sub: "Song", rect: pct(3.096, 8.756, 7.642, 4.920) },
    Control { id: "BUTTON_MIX", kind: Kind::Button, label: "Mixer", sub: "", rect: pct(11.925, 8.756, 7.642, 4.920) },
    Control { id: "BUTTON_BROWSE", kind: Kind::Button, label: "Browser", sub: "+Plug-In", rect: pct(3.096, 14.979, 7.642, 4.920) },
    Control { id: "BUTTON_SAMPLE", kind: Kind::Button, label: "Sampling", sub: "", rect: pct(11.925, 14.979, 7.642, 4.920) },
    Control { id: "BUTTON_LEFT", kind: Kind::Button, label: "◀", sub: "", rect: pct(3.096, 21.202, 7.642, 2.750) },
    Control { id: "BUTTON_RIGHT", kind: Kind::Button, label: "▶", sub: "", rect: pct(11.925, 21.202, 7.642, 2.750) },
    Control { id: "BUTTON_FILE", kind: Kind::Button, label: "File", sub: "Save", rect: pct(3.096, 25.326, 7.642, 2.750) },
    Control { id: "BUTTON_SETTINGS", kind: Kind::Button, label: "Settings", sub: "", rect: pct(11.925, 25.326, 7.642, 2.750) },
    Control { id: "BUTTON_AUTO", kind: Kind::Button, label: "Auto", sub: "", rect: pct(3.096, 29.450, 7.642, 2.750) },
    Control { id: "BUTTON_MACRO", kind: Kind::Button, label: "Macro", sub: "Sel", rect: pct(11.925, 29.450, 7.642, 2.750) },
    // Display buttons 1-8: the fork's `Mk3Mute1..8`, empty labels, `btn-rgb`.
    Control { id: "BUTTON_SCREEN_1", kind: Kind::Button, label: "", sub: "", rect: pct(25.693, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_2", kind: Kind::Button, label: "", sub: "", rect: pct(34.455, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_3", kind: Kind::Button, label: "", sub: "", rect: pct(43.216, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_4", kind: Kind::Button, label: "", sub: "", rect: pct(51.978, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_5", kind: Kind::Button, label: "", sub: "", rect: pct(60.739, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_6", kind: Kind::Button, label: "", sub: "", rect: pct(69.507, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_7", kind: Kind::Button, label: "", sub: "", rect: pct(78.334, 3.329, 7.510, 2.605) },
    Control { id: "BUTTON_SCREEN_8", kind: Kind::Button, label: "", sub: "", rect: pct(87.096, 3.329, 7.510, 2.605) },
    // The eight knobs: the fork's `.encoder.mk3-knob` (5.007% x 5.499%), no text.
    Control { id: "knob1", kind: Kind::Knob, label: "", sub: "", rect: pct(26.879, 34.298, 5.007, 5.499) },
    Control { id: "knob2", kind: Kind::Knob, label: "", sub: "", rect: pct(35.640, 34.298, 5.007, 5.499) },
    Control { id: "knob3", kind: Kind::Knob, label: "", sub: "", rect: pct(44.402, 34.298, 5.007, 5.499) },
    Control { id: "knob4", kind: Kind::Knob, label: "", sub: "", rect: pct(53.163, 34.298, 5.007, 5.499) },
    Control { id: "knob5", kind: Kind::Knob, label: "", sub: "", rect: pct(61.992, 34.298, 5.007, 5.499) },
    Control { id: "knob6", kind: Kind::Knob, label: "", sub: "", rect: pct(70.754, 34.298, 5.007, 5.499) },
    Control { id: "knob7", kind: Kind::Knob, label: "", sub: "", rect: pct(79.516, 34.298, 5.007, 5.499) },
    Control { id: "knob8", kind: Kind::Knob, label: "", sub: "", rect: pct(88.279, 34.298, 5.007, 5.499) },
    // Volume/Swing/Tempo down the fork's column (20.686%, 7.642% x 2.750%).
    Control { id: "BUTTON_VOLUME", kind: Kind::Button, label: "Volume", sub: "(Velocity)", rect: pct(20.686, 43.416, 7.642, 2.750) },
    Control { id: "BUTTON_SWING", kind: Kind::Button, label: "Swing", sub: "(Position)", rect: pct(20.686, 47.614, 7.642, 2.750) },
    Control { id: "BUTTON_TEMPO", kind: Kind::Button, label: "Tempo", sub: "(Tune)", rect: pct(20.686, 51.738, 7.642, 2.750) },
    // Note Repeat (double tall) and Lock.
    Control { id: "BUTTON_NOTE_REPEAT", kind: Kind::Button, label: "Note Repeat", sub: "Arp", rect: pct(29.448, 43.416, 7.642, 6.947) },
    Control { id: "BUTTON_LOCK", kind: Kind::Button, label: "Lock", sub: "Ext Lock", rect: pct(29.448, 51.738, 7.642, 2.750) },
    Control { id: "BUTTON_FIX_VELOCITY", kind: Kind::Button, label: "Fixed Vel", sub: "16 Vel", rect: pct(43.151, 43.416, 7.642, 2.750) },
    Control { id: "BUTTON_PAD_MODE", kind: Kind::Button, label: "Pad Mode", sub: "", rect: pct(53.232, 43.416, 10.079, 2.750) },
    Control { id: "BUTTON_KEYBOARD", kind: Kind::Button, label: "Keyboard", sub: "", rect: pct(64.495, 43.416, 10.079, 2.750) },
    Control { id: "BUTTON_CHORDS", kind: Kind::Button, label: "Chords", sub: "", rect: pct(75.757, 43.416, 10.079, 2.750) },
    Control { id: "BUTTON_STEP", kind: Kind::Button, label: "Step", sub: "", rect: pct(87.024, 43.416, 10.079, 2.750) },
    // The Scene column down the middle (43.151%, 7.642% x 4.920%).
    Control { id: "BUTTON_SCENE", kind: Kind::Button, label: "Scene", sub: "Section", rect: pct(43.151, 48.917, 7.642, 4.920) },
    Control { id: "BUTTON_PATTERN", kind: Kind::Button, label: "Pattern", sub: "", rect: pct(43.151, 55.140, 7.642, 4.920) },
    Control { id: "BUTTON_EVENTS", kind: Kind::Button, label: "Events", sub: "", rect: pct(43.151, 61.363, 7.642, 4.920) },
    Control { id: "BUTTON_VARIATION", kind: Kind::Button, label: "Variation", sub: "", rect: pct(43.151, 67.586, 7.642, 4.920) },
    Control { id: "BUTTON_DUPLICATE", kind: Kind::Button, label: "Duplicate", sub: "Double", rect: pct(43.151, 73.809, 7.642, 4.920) },
    Control { id: "BUTTON_SELECT", kind: Kind::Button, label: "Select", sub: "", rect: pct(43.151, 80.032, 7.642, 4.920) },
    Control { id: "BUTTON_SOLO", kind: Kind::Button, label: "Solo", sub: "", rect: pct(43.151, 86.255, 7.642, 4.920) },
    Control { id: "BUTTON_MUTE", kind: Kind::Button, label: "Mute", sub: "Choke", rect: pct(43.151, 92.478, 7.642, 4.920) },
    // Pitch/Mod/Perform/Notes across the fork's row (top 58.537%, 7.642% x 2.750%).
    Control { id: "BUTTON_PITCH", kind: Kind::Button, label: "Pitch", sub: "", rect: pct(3.096, 58.537, 7.642, 2.750) },
    Control { id: "BUTTON_MOD", kind: Kind::Button, label: "Mod", sub: "", rect: pct(11.925, 58.537, 7.642, 2.750) },
    Control { id: "BUTTON_PERFORM", kind: Kind::Button, label: "Perform", sub: "FX Select", rect: pct(20.686, 58.537, 7.642, 2.750) },
    Control { id: "BUTTON_NOTES", kind: Kind::Button, label: "Notes", sub: "", rect: pct(29.448, 58.537, 7.642, 2.750) },
    // Group buttons A-H: the fork's `btn-rgb` (7.576% x 4.920%), two rows of four.
    Control { id: "BUTTON_GROUP_A", kind: Kind::Button, label: "A", sub: "", rect: pct(3.096, 73.009, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_B", kind: Kind::Button, label: "B", sub: "", rect: pct(11.878, 73.009, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_C", kind: Kind::Button, label: "C", sub: "", rect: pct(20.660, 73.009, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_D", kind: Kind::Button, label: "D", sub: "", rect: pct(29.442, 73.009, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_E", kind: Kind::Button, label: "E", sub: "", rect: pct(3.096, 79.232, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_F", kind: Kind::Button, label: "F", sub: "", rect: pct(11.878, 79.232, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_G", kind: Kind::Button, label: "G", sub: "", rect: pct(20.660, 79.232, 7.576, 4.920) },
    Control { id: "BUTTON_GROUP_H", kind: Kind::Button, label: "H", sub: "", rect: pct(29.442, 79.232, 7.576, 4.920) },
    // Transport: Restart/Erase/Tap/Follow, then Play/Stop/Rec/Shift.
    Control { id: "BUTTON_TRANSPORT_LOOP", kind: Kind::Button, label: "Restart", sub: "Loop", rect: pct(3.096, 88.133, 7.642, 2.750) },
    Control { id: "BUTTON_TRANSPORT_ERASE", kind: Kind::Button, label: "Erase", sub: "Replace", rect: pct(11.925, 88.133, 7.642, 2.750) },
    Control { id: "BUTTON_TAP", kind: Kind::Button, label: "Tap", sub: "Metro", rect: pct(20.686, 88.133, 7.642, 2.750) },
    Control { id: "BUTTON_FOLLOW", kind: Kind::Button, label: "Follow", sub: "Grid", rect: pct(29.448, 88.133, 7.642, 2.750) },
    Control { id: "BUTTON_TRANSPORT_PLAY", kind: Kind::Button, label: "Play", sub: "", rect: pct(3.096, 92.330, 7.642, 4.920) },
    Control { id: "BUTTON_TRANSPORT_RECORD", kind: Kind::Button, label: "Rec", sub: "Count-In", rect: pct(11.925, 92.330, 7.642, 4.920) },
    Control { id: "BUTTON_TRANSPORT_STOP", kind: Kind::Button, label: "Stop", sub: "", rect: pct(20.686, 92.330, 7.642, 4.920) },
    Control { id: "BUTTON_SHIFT", kind: Kind::Button, label: "Shift", sub: "", rect: pct(29.448, 92.330, 7.642, 4.920) },
    // The jog: the fork's `.encoder.mk3-jog` (7.115%, 44.356%, 8.301%, 9.117%).
    Control { id: "jog", kind: Kind::Jog, label: "", sub: "", rect: pct(7.115, 44.356, 8.301, 9.117) },
    // The wheel's push: the fork's `Mk3JogPush`, except the fork parks a labelled button
    // beside the jog and the hardware has no button anywhere on the wheel. The press and
    // its four directions therefore sit ON the jog and its pips as one 4-D wheel, and the
    // press paints no cap of its own (`cap`): the jog's disc is the chrome, its middle is
    // the press, and the label is empty because the fork's "Push" is not printed on the
    // hardware. The directions are unlabelled too — at this size the words do not fit and
    // the hardware prints nothing there either, so the pips are the legend.
    // The four directions are the wheel's LED dots, and pressing one is clicking that dot. The dot is
    // painted at the strip row's size (nothing is drawn here that the hardware does not have), but its
    // *target* is an arm of the wheel: from half a radius out to a radius and a third, and half a
    // radius wide. A dot's own box is three pixels on a docked panel — the user could not find it, and
    // a target nobody can find is a target that is not there. Each arm reaches past the disc so the
    // direction is where a hand goes looking for it, and stops short of the controls beyond: the right
    // arm ends at the VOLUME column, the left one inside the panel's margin.
    Control { id: "BUTTON_WHEEL_UP", kind: Kind::Button, label: "", sub: "", rect: pct(9.356, 43.075, 3.820, 3.332) },
    Control { id: "BUTTON_WHEEL_DOWN", kind: Kind::Button, label: "", sub: "", rect: pct(9.356, 51.422, 3.820, 3.332) },
    Control { id: "BUTTON_WHEEL_LEFT", kind: Kind::Button, label: "", sub: "", rect: pct(5.953, 46.817, 3.029, 4.096) },
    Control { id: "BUTTON_WHEEL_RIGHT", kind: Kind::Button, label: "", sub: "", rect: pct(13.549, 46.817, 3.029, 4.096) },
    // The pads, four to a row with pad 1 at the BOTTOM left, as the hardware numbers them:
    // the user plays them against a real MK3, and the fork's mirroring (Mk3Pad1..4 on the
    // top row) is the reference's error, not a measurement to keep. Drawn last so they win
    // ties.
    Control { id: "pad1", kind: Kind::Pad, label: "1 Undo", sub: "", rect: pct(53.232, 86.179, 10.013, 10.999) },
    Control { id: "pad2", kind: Kind::Pad, label: "2 Redo", sub: "", rect: pct(64.561, 86.179, 10.013, 10.999) },
    Control { id: "pad3", kind: Kind::Pad, label: "3 Step Undo", sub: "", rect: pct(75.757, 86.179, 10.013, 10.999) },
    Control { id: "pad4", kind: Kind::Pad, label: "4 Step Redo", sub: "", rect: pct(87.024, 86.179, 10.013, 10.999) },
    Control { id: "pad5", kind: Kind::Pad, label: "5 Quantize", sub: "", rect: pct(53.232, 73.732, 10.013, 10.999) },
    Control { id: "pad6", kind: Kind::Pad, label: "6 Quantize 50%", sub: "", rect: pct(64.561, 73.732, 10.013, 10.999) },
    Control { id: "pad7", kind: Kind::Pad, label: "7 Nudge <", sub: "", rect: pct(75.757, 73.732, 10.013, 10.999) },
    Control { id: "pad8", kind: Kind::Pad, label: "8 Nudge >", sub: "", rect: pct(87.024, 73.732, 10.013, 10.999) },
    Control { id: "pad9", kind: Kind::Pad, label: "9 Clear", sub: "", rect: pct(53.232, 61.358, 10.013, 10.999) },
    Control { id: "pad10", kind: Kind::Pad, label: "10 Clear Auto", sub: "", rect: pct(64.561, 61.358, 10.013, 10.999) },
    Control { id: "pad11", kind: Kind::Pad, label: "11 Copy", sub: "", rect: pct(75.757, 61.358, 10.013, 10.999) },
    Control { id: "pad12", kind: Kind::Pad, label: "12 Paste", sub: "", rect: pct(87.024, 61.358, 10.013, 10.999) },
    Control { id: "pad13", kind: Kind::Pad, label: "13 Semitone-", sub: "", rect: pct(53.232, 48.989, 10.013, 10.999) },
    Control { id: "pad14", kind: Kind::Pad, label: "14 Semitone+", sub: "", rect: pct(64.561, 48.989, 10.013, 10.999) },
    Control { id: "pad15", kind: Kind::Pad, label: "15 Octave-", sub: "", rect: pct(75.757, 48.989, 10.013, 10.999) },
    Control { id: "pad16", kind: Kind::Pad, label: "16 Octave+", sub: "", rect: pct(87.024, 48.989, 10.013, 10.999) },
];

/// Every control on the panel, back-to-front: screens first, pads last.
pub fn controls() -> &'static [Control] {
    &TABLE
}

/// The LED a control's light comes from, for `deckard_mk3::leds::Leds::get`, if one
/// control is one light: pads are `padN`, buttons swap `BUTTON_` for `LED_`, except the
/// display buttons (`BUTTON_SCREEN_N` → `LED_SCREEN_BUTTON_N`), the wheel's arrows
/// (`BUTTON_WHEEL_UP` → `LED_WHEEL_BUTTON_UP`) and AUTO (`BUTTON_AUTO` →
/// `LED_AUTO_WRITE`) — the way the scripts name them. The strip paints 25 segments, and
/// the knobs, the jog, the screens and the wheel's press have no light: [`None`].
pub fn led(id: &str) -> Option<String> {
    if let Some(n) = id.strip_prefix("pad") {
        if n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        return Some(format!("LED_PAD_{n}"));
    }
    let rest = id.strip_prefix("BUTTON_")?;
    if rest == "WHEEL" {
        return None;
    }
    if rest == "AUTO" {
        return Some("LED_AUTO_WRITE".to_string());
    }
    if let Some(n) = rest.strip_prefix("SCREEN_") {
        return Some(format!("LED_SCREEN_BUTTON_{n}"));
    }
    if let Some(arrow) = rest.strip_prefix("WHEEL_") {
        return Some(format!("LED_WHEEL_BUTTON_{arrow}"));
    }
    Some(format!("LED_{rest}"))
}

/// The control called `id`, if there is one.
pub fn control(id: &str) -> Option<&'static Control> {
    TABLE.iter().find(|c| c.id == id)
}

/// The topmost control containing `p`: the table reads back-to-front, so the first hit
/// from the back is what the painter draws there.
pub fn at(p: egui::Pos2) -> Option<&'static Control> {
    TABLE.iter().rev().find(|c| c.rect.contains(p))
}

/// The painter's style for the browser page, transcribed from the numbers in
/// `crate::onscreen_mk3_paint`: every value the panel paints with, so the page reads
/// them instead of owning its own. Colours are `[r, g, b]`; lengths are table units
/// unless named `*_px` or `*_pct`. Tasks 2-4 of the parity plan consume these keys;
/// nothing renames them without all three.
///
/// Unknown kinds fall back to the `rgb` finish: a flat matte cap, never a gradient.
///
/// The same table for the browser page: `{width, height, controls:
/// [{id, kind, cap, label, rect: {x, y, w, h}}], style}`. Built from [`controls`],
/// never a second list.
pub fn as_json() -> serde_json::Value {
    serde_json::json!({
        "width": WIDTH,
        "height": HEIGHT,
        "controls": controls()
            .iter()
            .map(|c| serde_json::json!({
                "id": c.id,
                "kind": c.kind.as_str(),
                "cap": cap(c.id).as_str(),
                "label": c.label,
                "sub": c.sub,
                "glyph": glyph(c.id),
                "rect": {"x": c.rect.min.x, "y": c.rect.min.y, "w": c.rect.width(), "h": c.rect.height()},
            }))
            .collect::<Vec<_>>(),
        "style": style(),
    })
}

/// The encoder's machined face, shared with the Jam's wheel: one part across both
/// panels, so both tables read these shares from here. Face, inner and centre are
/// shares of the radius; the disc carries its own wall, edge, metal and light.
pub(crate) fn knob_json() -> serde_json::Value {
    serde_json::json!({"face": 0.86, "inner": 0.86, "centre": 0.58, "rim": 0.90,
        "disc": {"wall": [11, 11, 10], "edge": [44, 44, 42],
            "metal": [29, 29, 28], "light": [37, 37, 35]}})
}

/// How far out the jog's four detent dots sit, as a multiple of the wheel's half-size: past the
/// disc's rim, so they read as the ring the wheel sits inside rather than as marks on its face.
/// Served as `style.wheel.ring`, so the served page draws them where the panel does.
pub(crate) const JOG_DOTS_RING: f32 = 1.15;

/// The [`as_json`] style block: `{finishes, ink, knob, wheel, trail, strip}`.
fn style() -> serde_json::Value {
    serde_json::json!({
        "finishes": {
            // paint_cap: drop shadow 2 px down, half black; rounding 1.6; glow expands 2 at
            // 0.30; top highlight 1.6 px pinched to 2% of height, capped at 2.5, white at
            // 76 lit / 24 unlit. Silicon mixes the LED into its base at 0.20 x level.
            "silicon": {"base": [43, 42, 40], "lit_mix": 0.20, "rounding": 1.6,
                "shadow": {"dy": 2.0, "alpha": 110}, "glow": {"expand": 2.0, "alpha": 0.30},
                "lip": {"px": 1.6, "of_height": 0.02, "max_px": 2.5},
                "hi": {"lit": 76, "unlit": 24}},
            // paint_cap with silicon false: the cap IS the light, no mix; unlit the flat base.
            "rgb": {"base": [110, 110, 110], "lit_mix": 0.0, "rounding": 1.6,
                "shadow": {"dy": 2.0, "alpha": 110}, "glow": {"expand": 2.0, "alpha": 0.30},
                "lip": {"px": 1.6, "of_height": 0.02, "max_px": 2.5},
                "hi": {"lit": 76, "unlit": 24}},
            // Cap::Bare (the wheel's press and its four directions): no cap painted at all.
            "bare": null
        },
        // Silkscreen: dim print, bright print, the turn light's own ink, the pads'
        // dark print, and the white a backlit legend mixes toward.
        "ink": {"silk_dim": [125, 123, 120], "bright": [230, 226, 221],
            "turn": [217, 217, 211], "print": [26, 26, 26], "white": [255, 255, 255]},
        // The machined face lives in `knob_json`: one part across both panels.
        "knob": knob_json(),
        "labelSize": LABEL_SIZE,
        // jog_dots: four detent dots around the wheel at JOG_DOTS_RING of its half-size —
        // past the rim, not on the disc — at the strip's own dot size (percentages of the
        // stage); the wheel's turn light orbits at `rim`, inside the dots' ring. The page's
        // dots read larger than the strip's, and keep a moulding grey of their own: direction
        // indicators the eye finds without a lit LED behind them.
        "wheel": {"dots": 4, "ring": JOG_DOTS_RING, "rim": 0.76, "dot_w_pct": 0.82, "dot_h_pct": 0.9,
            "dot_off": [122, 122, 120]},
        // paint_turn/turn_trail: speed x 0.085 s of persistence, 16-130 degrees, 0.18
        // dots per degree kept to 8-26, dot 0.15 of radius, head glow 2.4 x at 0.18,
        // trail dots 0.85 x decaying with power 1.2, cut below 0.03, all gone by 320 ms.
        "trail": {"show_ms": 320, "persistence": 0.085, "min_deg": 16.0, "max_deg": 130.0,
            "dots_per_degree": 0.18, "dots_min": 8, "dots_max": 26,
            "dot_of_radius": 0.15, "head_glow": 2.4, "head_alpha": 0.18,
            "decay": 1.2, "cutoff": 0.03},
        // led_dot/strip: 25 segments in the row above the slot (strip_dots' centre,
        // 63.3515% down the stage), each a pitch-wide dot; unlit dots sit in the
        // moulding, lit ones glow.
        "strip": {"segments": 25, "dots_y": 63.3515 * HEIGHT / 100.0, "dot_off": [58, 58, 56],
            "glow": {"expand": 1.2, "alpha": 0.28}}
    })
}
