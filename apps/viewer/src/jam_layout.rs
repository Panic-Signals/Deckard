//! One geometry table for every Jam surface, and nothing else.
//!
//! The on-screen panel and the served page paint the *same* surface, so neither
//! may carry a rectangle of its own: both read this table. A moved control moves
//! here, once.
//!
//! The numbers are transcribed from the design, `Jamini.figcraft` (`designs/` in the Jamini
//! repository): its frame `Jam` → `Group 1` → `Controller` is the panel, 559 x 497 units, with
//! control is a child frame or instance of it. The stage here is that frame at 1518 wide
//! ([`WIDTH`]), so one design unit is 2.716 surface units and the percentages below are the
//! designer's own measurements at this scale. Nothing was re-derived: a control whose number
//! looks odd is transcribed, not computed.
//! looks odd is transcribed, not computed.
//!
//! The stage is 1518 x 1349.5 — the panel's own box, border and padding included, so a control's
//! percentage is a percentage of the whole panel and no painter has to know the padding. Every
//! control is placed by an explicit `pct(left, top, width, height)`. What the design says about
//! the arrangement, and this table with it:
//!
//! - **Every column is one width.** The left column (SONG…DUPLICATE, the four-way pad, MACRO…AUTO,
//!   SHIFT), the eight grid columns and the right column (MST/GRP, the encoder, BROWSE,
//!   PERFORM…SWING, SELECT) are 7.514% of the width — 42 design units, 114.05 surface units — and
//!   columns stand 4.47% off it); the columns do not.
//! - **The eight grid columns share one pitch** with the scene row, the matrix, the group bank,
//!   the strips and the transport row: 9.055%, from column A at 15.063% to column H at 78.447%.
//! - **The group bank runs A to H left to right**, on the matrix's own track: group A stands
//!   over column A. The order is the hardware's, not a reading of the design: MJ1's
//!   `GROUP_BUTTONS` is the array `BUTTON_GROUP_A` … `BUTTON_GROUP_H` (`JamControllerBase.lua`
//!   `:46-55`), its index is the group the button selects (`:232-235` → `PageJam.lua:168-178`,
//!   `GroupIndex = Index + getGroupOffset()`), so index 1 — the leftmost button — is group A.
//!   The design agrees once its own mirror is read (its `Group Buttons` frame carries a -1 x
//!   scale), and the HIL round with the Jam on the desk settled it.
//! - the eight scene buttons run 1 to 8 across the grid's track; the 64 matrix cells sit under
//!   them in one block, column letters A-H left to right and row numbers 1-8 top to bottom;
//! - the left column stacks SONG, STEP, PAD MODE, CLEAR, DUPLICATE, then the four-way pad, then
//!   Note Repeat, then MACRO, LEVEL, AUX, CONTROL, AUTO, then SHIFT in the bottom bar; the right
//!   column stacks the meter pair with Mst/Grp and In1/Cue under it, the encoder, Browse, then
//!   PERFORM, NOTES, LOCK, TUNE, SWING, then SELECT in the bottom bar;
//! - the lower left and lower right columns hold five buttons each with a gap in the middle of
//!   the stack, so the middle row of buttons sits opposite the strips rather than beside their
//!   tops;
//! - the bottom bar runs Shift at the left column, eight transport buttons across the grid's
//!   track, and Select at the right column's width.
//!
//! Decoration that is not a control has no id and lives outside this table: the level-meter
//! segment columns, each strip's eleven-segment row (which sits inside the strip's own right
//! edge, as the design draws it), and the logo text. Each painter carries those few rectangles
//! as its own named constants, and the served page carries them as static markup.
//!
//! Button ids are the `NI.HW` names the Jam reports, exactly as
//! [`crate::jam_map`] already spells them, so no painter needs a translation
//! table. The eight strips are the exception and are named `strip_a`..`strip_h`
//! in the same lowercase hid style as the rest of the decoded names: the
//! hardware addresses a strip only by its `TouchID` (0-7), so there is no
//! `NI.HW` constant for one to borrow, and `strip_a` is `TouchID` 0.
//! A control's *press* comes from the same table: [`input`] says what the hardware's decoder
//! reports for it, so the panel and the device cannot name one control two ways, and [`pressed`]
//! finds the control an event names. `NI.HW` is the scripts' vocabulary and the wire name the
//! decoder's; one table holds both, and no consumer carries a second list.
//!
//! Labels are the panel's own silkscreen. The matrix cells, the strips and the
//! encoder carry no text, so their labels are empty.
//!
//! The table is ordered back-to-front (buttons first, strips last), so `at`
//! reads it reversed: the control drawn on top wins the hit test. This module
//! only names `egui::Rect`/`Pos2` as geometry types; it never draws and needs no
//! window.

use eframe::egui;

/// The panel's width in surface units, border and padding included: the design's 559-unit frame
/// at 1518 wide, so every percentage below is the designer's own number.
///
/// 1518 is the MK3 table's width on purpose: both enclosures are 320mm wide, so both tables
/// share one density and a Jam point is an MK3 point. The design's proportions are kept — the
/// stage is still the 559-unit frame, only denser — so controls keep their shapes and every
/// affordance in shared scale-space draws the same size on both panels.
pub const WIDTH: f32 = 1518.0;
/// The panel's height in surface units, border and padding included: the design frame's 613.4
/// units at the same 2.2x density, so the stage keeps the design's own proportions.
pub const HEIGHT: f32 = 613.4 * DENSITY;
/// The canvas both panels are drawn on: the MK3's stage, so the two windows are one shape and
/// the two pages can be shown side by side at one scale. The Jam's own stage is shorter than
/// this; the difference is moulding below it, never a stretch of anything drawn.
pub const CANVAS_HEIGHT: f32 = crate::mk3_layout::HEIGHT;
/// The stage the percentages below were transcribed at: the design's 559-unit frame at 690
/// wide. Kept so the painter's absolute constants can name their transcribed numbers literally
/// and scale them, instead of carrying pre-multiplied mysteries.
const DESIGN_WIDTH: f32 = 690.0;
/// Surface units per transcribed unit: the Jam renders at the MK3 table's density.
pub const DENSITY: f32 = WIDTH / DESIGN_WIDTH;
/// A cap label's size in surface units: the silkscreen's 7.4 transcribed units. The
/// on-screen painter and the served page both read this — shrink-to-fit starts here.
pub const LABEL_SIZE: f32 = 7.4 * DENSITY;
/// A shift-function label's size in surface units: 15.5 transcribed units at the
/// panel density, set a step under the main face.
pub const SUB_SIZE: f32 = 15.5 * DENSITY * 0.52;
/// The dressing sizes the painters share, in surface units: meter bars and strip rows are built
/// from the table's own rectangles plus these sizes, on the on-screen panel and on the served
/// page alike. The numbers are the design's, transcribed once at [`DESIGN_WIDTH`] and scaled by
/// [`DENSITY`] — the page reads them from `layout.json`, never from a copy of its own.
pub const SEGMENT_W: f32 = 3.35 * DENSITY;
pub const SEGMENT_GAP: f32 = 3.09 * DENSITY;
pub const METER_HEIGHT: f32 = 111.2 * DENSITY;
pub const METER_GAP: f32 = 28.9 * DENSITY;
pub const METER_FOOT: f32 = 10.7 * DENSITY;
pub const STRIP_BAR_GAP: f32 = 3.0 * DENSITY;
pub const STRIP_RULE_PITCH: f32 = 7.4 * DENSITY;
pub const STRIP_RULE_HEIGHT: f32 = 1.2 * DENSITY;

/// A rect from percentages of the stage, so the table keeps the design's
/// measured numbers literally and paints nothing.
const fn pct(left: f32, top: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect {
        min: egui::Pos2 { x: left * WIDTH / 100.0, y: top * HEIGHT / 100.0 },
        max: egui::Pos2 { x: (left + w) * WIDTH / 100.0, y: (top + h) * HEIGHT / 100.0 },
    }
}

/// What a painter draws differently: one variant per drawn shape, no more. The
/// set matches [`crate::mk3_layout::Kind`] so a painter can treat either table
/// the same way; this panel draws buttons, matrix cells, one encoder and eight
/// strips. A matrix cell is a [`Kind::Pad`] and not a button because that is
/// what a press on one is: the decoder reports it as a column and a row
/// ([`Input::Pad`]), never as a named button.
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

/// The cap under the silkscreen: the dark translucent caps on the eight scene
/// buttons, the matrix and the group bank, versus the default silicon cap
/// everywhere else. Only pads and buttons have a cap; every other kind ignores
/// this.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cap {
    Silicon,
    Rgb,
}

impl Cap {
    /// The lowercase name the browser page reads from `as_json`.
    pub fn as_str(self) -> &'static str {
        match self {
            Cap::Silicon => "silicon",
            Cap::Rgb => "rgb",
        }
    }
}

/// The cap the panel gives the named control: the scene row, the matrix and the
/// group bank carry the dark cap; everything else the default silicon one. Both
/// painters read this, so the rule lives here once, never as a second list
/// elsewhere.
pub fn cap(id: &str) -> Cap {
    let Some(rest) = id.strip_prefix("BUTTON_") else {
        return Cap::Silicon;
    };
    let group = rest.len() == 1 && matches!(rest.as_bytes()[0], b'A'..=b'H');
    if rest.starts_with("SCENE_") || rest.starts_with("GROUP_") || group {
        return Cap::Rgb;
    }
    // A matrix cell is one column letter and one row digit, `A1`..`H8`.
    if matrix(rest).is_some() {
        return Cap::Rgb;
    }
    Cap::Silicon
}

/// One control both painters draw: its driver id, its drawn shape, its label, its rect.
#[derive(Debug, Clone, Copy)]
pub struct Control {
    pub id: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    pub rect: egui::Rect,
}

/// The whole surface, back-to-front: buttons first, strips last, so the topmost
/// control wins [`at`]. Every percentage is a measurement of the panel.
static TABLE: [Control; 124] = [
    // The left column: SONG, the mode buttons, then the four-way pad.
    Control { id: "BUTTON_SONG", kind: Kind::Button, label: "SONG", rect: pct(3.077, 3.478, 7.514, 3.22) },
    Control { id: "BUTTON_STEP", kind: Kind::Button, label: "STEP", rect: pct(3.077, 9.69, 7.514, 3.22) },
    Control { id: "BUTTON_PAD_MODE", kind: Kind::Button, label: "PAD MODE", rect: pct(3.077, 15.145, 7.514, 3.22) },
    Control { id: "BUTTON_CLEAR", kind: Kind::Button, label: "CLEAR", rect: pct(3.077, 20.359, 7.514, 3.22) },
    Control { id: "BUTTON_DUPLICATE", kind: Kind::Button, label: "DUPLICATE", rect: pct(3.077, 25.571, 7.514, 3.22) },
    // The four-way pad: a 3 x 3 track with the middle cell empty, sitting on the left column's own
    // axis so the group reads as that column's next control rather than as a shape beside it.
    // (The print's frame is hand-measured and its four cells are 0.48 short of centred, with two
    // different gaps; a test pins the track to the column, so this cannot drift again.)
    // The four-way pad: four black keys meeting in a diamond, each with its own LED bar rather than
    // a print — so no label, and the painter draws the bar from the light. The rects are the keys'
    // hit boxes (square, so a corner still presses the key it looks like).
    // (Up and down stand taller than they are wide; left and right lie wider than they are tall. All
    // four are squares on a stage whose x and y percentages are not the same length, so the numbers
    // differ even where the shape does not.)
    Control { id: "BUTTON_DPAD_UP", kind: Kind::Button, label: "", rect: pct(4.885, 36.950, 3.898, 3.717) },
    Control { id: "BUTTON_DPAD_LEFT", kind: Kind::Button, label: "", rect: pct(1.464, 40.730, 3.364, 4.307) },
    Control { id: "BUTTON_DPAD_RIGHT", kind: Kind::Button, label: "", rect: pct(8.840, 40.730, 3.364, 4.307) },
    Control { id: "BUTTON_DPAD_DOWN", kind: Kind::Button, label: "", rect: pct(4.885, 45.100, 3.898, 3.717) },
    // The scene row, 1 to 8 left to right across the centre column.
    Control { id: "BUTTON_SCENE_1", kind: Kind::Button, label: "1", rect: pct(15.063, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_2", kind: Kind::Button, label: "2", rect: pct(24.118, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_3", kind: Kind::Button, label: "3", rect: pct(33.173, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_4", kind: Kind::Button, label: "4", rect: pct(42.227, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_5", kind: Kind::Button, label: "5", rect: pct(51.282, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_6", kind: Kind::Button, label: "6", rect: pct(60.337, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_7", kind: Kind::Button, label: "7", rect: pct(69.392, 3.421, 7.514, 3.22) },
    Control { id: "BUTTON_SCENE_8", kind: Kind::Button, label: "8", rect: pct(78.447, 3.421, 7.514, 3.22) },
    // The 8 x 8 matrix under the scene row: column A-H left to right, row 1-8 top to bottom,
    // one block. The cells carry no text, and each is a `Kind::Pad`: a press on a cell is a
    // column and a row to the decoder, not a named button.
    Control { id: "BUTTON_A1", kind: Kind::Pad, label: "", rect: pct(15.063, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_A2", kind: Kind::Pad, label: "", rect: pct(15.063, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_A3", kind: Kind::Pad, label: "", rect: pct(15.063, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_A4", kind: Kind::Pad, label: "", rect: pct(15.063, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_A5", kind: Kind::Pad, label: "", rect: pct(15.063, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_A6", kind: Kind::Pad, label: "", rect: pct(15.063, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_A7", kind: Kind::Pad, label: "", rect: pct(15.063, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_A8", kind: Kind::Pad, label: "", rect: pct(15.063, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_B1", kind: Kind::Pad, label: "", rect: pct(24.118, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_B2", kind: Kind::Pad, label: "", rect: pct(24.118, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_B3", kind: Kind::Pad, label: "", rect: pct(24.118, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_B4", kind: Kind::Pad, label: "", rect: pct(24.118, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_B5", kind: Kind::Pad, label: "", rect: pct(24.118, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_B6", kind: Kind::Pad, label: "", rect: pct(24.118, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_B7", kind: Kind::Pad, label: "", rect: pct(24.118, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_B8", kind: Kind::Pad, label: "", rect: pct(24.118, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_C1", kind: Kind::Pad, label: "", rect: pct(33.173, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_C2", kind: Kind::Pad, label: "", rect: pct(33.173, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_C3", kind: Kind::Pad, label: "", rect: pct(33.173, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_C4", kind: Kind::Pad, label: "", rect: pct(33.173, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_C5", kind: Kind::Pad, label: "", rect: pct(33.173, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_C6", kind: Kind::Pad, label: "", rect: pct(33.173, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_C7", kind: Kind::Pad, label: "", rect: pct(33.173, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_C8", kind: Kind::Pad, label: "", rect: pct(33.173, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_D1", kind: Kind::Pad, label: "", rect: pct(42.227, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_D2", kind: Kind::Pad, label: "", rect: pct(42.227, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_D3", kind: Kind::Pad, label: "", rect: pct(42.227, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_D4", kind: Kind::Pad, label: "", rect: pct(42.227, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_D5", kind: Kind::Pad, label: "", rect: pct(42.227, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_D6", kind: Kind::Pad, label: "", rect: pct(42.227, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_D7", kind: Kind::Pad, label: "", rect: pct(42.227, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_D8", kind: Kind::Pad, label: "", rect: pct(42.227, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_E1", kind: Kind::Pad, label: "", rect: pct(51.282, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_E2", kind: Kind::Pad, label: "", rect: pct(51.282, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_E3", kind: Kind::Pad, label: "", rect: pct(51.282, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_E4", kind: Kind::Pad, label: "", rect: pct(51.282, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_E5", kind: Kind::Pad, label: "13", rect: pct(51.282, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_E6", kind: Kind::Pad, label: "9", rect: pct(51.282, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_E7", kind: Kind::Pad, label: "5", rect: pct(51.282, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_E8", kind: Kind::Pad, label: "1", rect: pct(51.282, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_F1", kind: Kind::Pad, label: "", rect: pct(60.337, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_F2", kind: Kind::Pad, label: "", rect: pct(60.337, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_F3", kind: Kind::Pad, label: "", rect: pct(60.337, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_F4", kind: Kind::Pad, label: "", rect: pct(60.337, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_F5", kind: Kind::Pad, label: "14", rect: pct(60.337, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_F6", kind: Kind::Pad, label: "10", rect: pct(60.337, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_F7", kind: Kind::Pad, label: "6", rect: pct(60.337, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_F8", kind: Kind::Pad, label: "2", rect: pct(60.337, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_G1", kind: Kind::Pad, label: "", rect: pct(69.392, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_G2", kind: Kind::Pad, label: "", rect: pct(69.392, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_G3", kind: Kind::Pad, label: "", rect: pct(69.392, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_G4", kind: Kind::Pad, label: "", rect: pct(69.392, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_G5", kind: Kind::Pad, label: "15", rect: pct(69.392, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_G6", kind: Kind::Pad, label: "11", rect: pct(69.392, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_G7", kind: Kind::Pad, label: "7", rect: pct(69.392, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_G8", kind: Kind::Pad, label: "3", rect: pct(69.392, 45.827, 7.514, 3.22) },
    Control { id: "BUTTON_H1", kind: Kind::Pad, label: "", rect: pct(78.447, 9.621, 7.514, 3.22) },
    Control { id: "BUTTON_H2", kind: Kind::Pad, label: "", rect: pct(78.447, 14.793, 7.514, 3.22) },
    Control { id: "BUTTON_H3", kind: Kind::Pad, label: "", rect: pct(78.447, 19.966, 7.514, 3.22) },
    Control { id: "BUTTON_H4", kind: Kind::Pad, label: "", rect: pct(78.447, 25.138, 7.514, 3.22) },
    Control { id: "BUTTON_H5", kind: Kind::Pad, label: "16", rect: pct(78.447, 30.31, 7.514, 3.22) },
    Control { id: "BUTTON_H6", kind: Kind::Pad, label: "12", rect: pct(78.447, 35.482, 7.514, 3.22) },
    Control { id: "BUTTON_H7", kind: Kind::Pad, label: "8", rect: pct(78.447, 40.655, 7.514, 3.22) },
    Control { id: "BUTTON_H8", kind: Kind::Pad, label: "4", rect: pct(78.447, 45.827, 7.514, 3.22) },
    // The right column above the mid row: Mst/Grp and In1/Cue as two pairs of half-width
    // buttons, then the encoder with its push as one control.
    Control { id: "BUTTON_MST", kind: Kind::Button, label: "MST", rect: pct(90.111, 25.579, 3.423, 3.22) },
    Control { id: "BUTTON_GRP", kind: Kind::Button, label: "GRP", rect: pct(95.078, 25.579, 3.423, 3.22) },
    Control { id: "BUTTON_IN1", kind: Kind::Button, label: "IN 1", rect: pct(90.111, 30.793, 3.423, 3.216) },
    Control { id: "BUTTON_CUE", kind: Kind::Button, label: "CUE", rect: pct(95.078, 30.793, 3.423, 3.22) },
    // The encoder with its push as one control, and it is the MK3 jog's size: one wheel across
    // both panels, so a hand that turns one turns the other the same distance. The width is the
    // jog's own 8.301% of the stage; the height share differs only because the stages differ.
    Control { id: "BUTTON_WHEEL", kind: Kind::Knob, label: "", rect: pct(90.156, 38.038, 8.301, 9.337) },
    // The mid row: Note Repeat, the eight group buttons on the matrix track, Browse. The bank
    // runs A to H left to right — MJ1's `GROUP_BUTTONS` order, its index being the group — so
    // group A stands over matrix column A.
    Control { id: "BUTTON_ARP_REPEAT", kind: Kind::Button, label: "NOTE REPEAT", rect: pct(3.077, 52.724, 7.514, 3.22) },
    Control { id: "BUTTON_GROUP_A", kind: Kind::Button, label: "A", rect: pct(15.063, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_B", kind: Kind::Button, label: "B", rect: pct(24.118, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_C", kind: Kind::Button, label: "C", rect: pct(33.173, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_D", kind: Kind::Button, label: "D", rect: pct(42.227, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_E", kind: Kind::Button, label: "E", rect: pct(51.282, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_F", kind: Kind::Button, label: "F", rect: pct(60.337, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_G", kind: Kind::Button, label: "G", rect: pct(69.392, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_GROUP_H", kind: Kind::Button, label: "H", rect: pct(78.447, 52.724, 7.514, 3.475) },
    Control { id: "BUTTON_BROWSE", kind: Kind::Button, label: "BROWSE", rect: pct(90.109, 52.724, 7.514, 3.475) },
    // The lower side columns, five buttons each with the stack split in the middle.
    Control { id: "BUTTON_MACRO", kind: Kind::Button, label: "MACRO", rect: pct(3.077, 60.169, 7.514, 3.22) },
    Control { id: "BUTTON_LEVEL", kind: Kind::Button, label: "LEVEL", rect: pct(3.077, 65.383, 7.514, 3.22) },
    Control { id: "BUTTON_AUX", kind: Kind::Button, label: "AUX", rect: pct(3.077, 70.595, 7.514, 3.22) },
    Control { id: "BUTTON_CONTROL", kind: Kind::Button, label: "CONTROL", rect: pct(3.077, 79.035, 7.514, 3.22) },
    Control { id: "BUTTON_AUTO", kind: Kind::Button, label: "AUTO", rect: pct(3.077, 84.249, 7.514, 3.22) },
    Control { id: "BUTTON_PERFORM", kind: Kind::Button, label: "PERFORM", rect: pct(90.109, 59.968, 7.514, 3.22) },
    Control { id: "BUTTON_NOTES", kind: Kind::Button, label: "NOTES", rect: pct(90.109, 65.182, 7.514, 3.22) },
    Control { id: "BUTTON_LOCK", kind: Kind::Button, label: "LOCK", rect: pct(90.109, 70.394, 7.514, 3.22) },
    Control { id: "BUTTON_TUNE", kind: Kind::Button, label: "TUNE", rect: pct(90.109, 78.834, 7.514, 3.22) },
    Control { id: "BUTTON_SWING", kind: Kind::Button, label: "SWING", rect: pct(90.109, 84.048, 7.514, 3.22) },
    // The bottom bar: Shift, then eight transport buttons across the centre track, then Select.
    Control { id: "BUTTON_SHIFT", kind: Kind::Button, label: "SHIFT", rect: pct(3.077, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_PLAY", kind: Kind::Button, label: "PLAY", rect: pct(15.063, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_RECORD", kind: Kind::Button, label: "REC", rect: pct(24.118, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_ARROW_LEFT", kind: Kind::Button, label: "◀", rect: pct(33.173, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_ARROW_RIGHT", kind: Kind::Button, label: "▶", rect: pct(42.227, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_TEMPO", kind: Kind::Button, label: "TEMPO", rect: pct(51.282, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_GRID", kind: Kind::Button, label: "GRID", rect: pct(60.337, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_SOLO", kind: Kind::Button, label: "SOLO", rect: pct(69.392, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_MUTE", kind: Kind::Button, label: "MUTE", rect: pct(78.447, 90.719, 7.514, 4.427) },
    Control { id: "BUTTON_SELECT", kind: Kind::Button, label: "SELECT", rect: pct(90.109, 90.719, 7.514, 4.427) },
    // The eight strips: the touch surface only, drawn last. Each strip is a column wide and
    // carries its eleven-segment row inside its own right edge (decoration, outside this table).
    Control { id: "strip_a", kind: Kind::Strip, label: "", rect: pct(15.063, 60.169, 7.514, 27.322) },
    Control { id: "strip_b", kind: Kind::Strip, label: "", rect: pct(24.118, 60.169, 7.514, 27.322) },
    Control { id: "strip_c", kind: Kind::Strip, label: "", rect: pct(33.173, 60.169, 7.514, 27.322) },
    Control { id: "strip_d", kind: Kind::Strip, label: "", rect: pct(42.227, 60.169, 7.514, 27.322) },
    Control { id: "strip_e", kind: Kind::Strip, label: "", rect: pct(51.282, 60.169, 7.514, 27.322) },
    Control { id: "strip_f", kind: Kind::Strip, label: "", rect: pct(60.337, 60.169, 7.514, 27.322) },
    Control { id: "strip_g", kind: Kind::Strip, label: "", rect: pct(69.392, 60.169, 7.514, 27.322) },
    Control { id: "strip_h", kind: Kind::Strip, label: "", rect: pct(78.447, 60.169, 7.514, 27.322) },
];

/// Every control on the panel, back-to-front: buttons first, strips last.
pub fn controls() -> &'static [Control] {
    &TABLE
}

/// The small print above a button: what SHIFT + it does, read off the hardware (a Maschine Jam top
/// view) rather than guessed from the script. NI prints it above the cap, in the gap, in a smaller
/// face than the label — so a panel that follows the script's *names* but not the hardware's *words*
/// still looks like a different device.
///
/// Empty where the glass prints nothing: the middle of the matrix, the strip modes, the transport-adjacent
/// buttons and the pages whose second function is contextual. Also empty on the two buttons whose
/// whole face is an icon.
pub fn sub(id: &str) -> &'static str {
    match id {
        // The left column.
        "BUTTON_SONG" => "PIN",
        "BUTTON_STEP" => "PIANO ROLL",
        "BUTTON_PAD_MODE" => "KEYBOARD",
        "BUTTON_CLEAR" => "CLR AUTO",
        "BUTTON_DUPLICATE" => "DOUBLE",
        "BUTTON_ARP_REPEAT" => "ARP",
        // The matrix's top row: the eight edit functions, printed above it.
        "BUTTON_A1" => "UNDO",
        "BUTTON_B1" => "REDO",
        "BUTTON_C1" => "QUANT",
        "BUTTON_D1" => "QUANT 50%",
        "BUTTON_E1" => "SEMI-",
        "BUTTON_F1" => "SEMI+",
        "BUTTON_G1" => "OCT-",
        "BUTTON_H1" => "OCT+",
        // The group row prints only on its second half.
        "BUTTON_GROUP_E" => "VARIATION",
        "BUTTON_GROUP_F" => "TS EDIT",
        "BUTTON_GROUP_G" => "SAVE",
        "BUTTON_GROUP_H" => "INSTANCE",
        // The right column and the meter pair.
        "BUTTON_IN1" => "IN 2",
        "BUTTON_CUE" => "MIX",
        "BUTTON_PERFORM" => "FX SELECT",
        // The bottom row.
        "BUTTON_PLAY" => "RESTART",
        "BUTTON_RECORD" => "COUNT-IN",
        "BUTTON_ARROW_LEFT" => "METRO",
        "BUTTON_ARROW_RIGHT" => "LOOP",
        "BUTTON_TEMPO" => "TAP",
        "BUTTON_GRID" => "REC MODE",
        "BUTTON_SOLO" => "PAT LENGTH",
        "BUTTON_MUTE" => "CHOKE",
        "BUTTON_SELECT" => "ACCENT",
        _ => "",
    }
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

/// What a matrix cell's id says: its column letter and row digit, `A1` being column 0 row 0.
fn matrix(rest: &str) -> Option<(u8, u8)> {
    let bytes = rest.as_bytes();
    let cell = bytes.len() == 2 && matches!(bytes[0], b'A'..=b'H') && matches!(bytes[1], b'1'..=b'8');
    cell.then(|| (bytes[0] - b'A', bytes[1] - b'1'))
}

/// What a press on a control is, in the event vocabulary the panel, the page and the hardware's
/// decoder all speak: one control, one event, named once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// A button or the encoder's push, by the wire name [`deckard_jam::map`] decodes it to.
    Button(&'static str),
    /// A matrix cell: column and row from 0, the top left first.
    Pad { column: u8, row: u8 },
}

/// What the hardware's report of a press on `control` is, so the panel and the device cannot name
/// one control two ways. `None` for a control no press reports — the eight strips, whose only
/// address is their `TouchID` — and for a kind this table does not draw.
///
/// The names are `deckard_jam::map`'s, not `NI.HW`'s: that is the vocabulary the decoder, the
/// panel and the served page share, and [`crate::jam_map`] is what turns one into the other. A
/// matrix cell is [`Input::Pad`] rather than a button because the decoder reports it as a column
/// and a row; the encoder's push is the button `ENCODER`; and the eight arms below are the
/// constants whose `NI.HW` name and wire name differ at all.
pub fn input(control: &Control) -> Option<Input> {
    match control.kind {
        Kind::Pad => {
            let (column, row) = matrix(control.id.strip_prefix("BUTTON_")?)?;
            Some(Input::Pad { column, row })
        }
        Kind::Button | Kind::Knob => Some(Input::Button(match control.id {
            "BUTTON_DPAD_UP" => "UP",
            "BUTTON_DPAD_DOWN" => "DOWN",
            "BUTTON_DPAD_LEFT" => "LEFT",
            "BUTTON_DPAD_RIGHT" => "RIGHT",
            "BUTTON_WHEEL" => "ENCODER",
            "BUTTON_ARP_REPEAT" => "NOTE_REPEAT",
            "BUTTON_RECORD" => "REC",
            "BUTTON_ARROW_LEFT" => "PAGE_LEFT",
            "BUTTON_ARROW_RIGHT" => "PAGE_RIGHT",
            other => other.strip_prefix("BUTTON_")?,
        })),
        Kind::Jog | Kind::Strip | Kind::Screen => None,
    }
}

/// The control a press named by `press` is, if the table draws one: [`input`] read the other way,
/// so a consumer handed an event asks one table which control it names.
pub fn pressed(press: Input) -> Option<&'static Control> {
    TABLE.iter().find(|c| input(c) == Some(press))
}

/// The same table for the browser page: `{width, height, dressing, controls:
/// [{id, kind, cap, label, rect: {x, y, w, h}}]}`. Built from [`controls`] and the shared
/// dressing sizes, never a second list — the page owns no geometry of its own.
pub fn as_json() -> serde_json::Value {
    serde_json::json!({
        "width": WIDTH,
        "height": HEIGHT,
        // The box the stage is drawn in: one canvas for both panels, so a page is the same shape
        // whichever panel it serves. The stage is top-aligned in it, and the rest is moulding.
        "canvas": {"width": WIDTH, "height": CANVAS_HEIGHT},
        "dressing": {
            "segW": SEGMENT_W,
            "segGap": SEGMENT_GAP,
            "meterH": METER_HEIGHT,
            "meterGap": METER_GAP,
            "meterFoot": METER_FOOT,
            "stripBarGap": STRIP_BAR_GAP,
            "rulePitch": STRIP_RULE_PITCH,
            "ruleHeight": STRIP_RULE_HEIGHT,
            "meterSegments": deckard_jam::map::METER_HEIGHT,
            "stripSegments": deckard_jam::deckard::leds::SEGMENTS,
            // The wheel is the MK3's encoder, one part across both panels: the same
            // shares the MK3 table serves (see `mk3_layout::knob_json`).
            "knob": crate::mk3_layout::knob_json(),
            // The encoder's travelling light: the same persistence, length and fade as the
            // MK3's rims, so one gesture reads the same on both panels (see `mk3_layout`).
            "trail": {"show_ms": 320, "persistence": 0.085, "min_deg": 16.0, "max_deg": 130.0,
                "dots_per_degree": 0.18, "dots_min": 8, "dots_max": 26,
                "dot_of_radius": 0.15, "head_glow": 2.4, "head_alpha": 0.18,
                "decay": 1.2, "cutoff": 0.03},
            // The trail's ink: the MK3's warm white, one travelling light across both panels.
            "ink": {"turn": [217, 217, 211]},
            "subSize": SUB_SIZE,
            "labelSize": LABEL_SIZE,
        },
        "controls": controls()
            .iter()
            .map(|c| serde_json::json!({
                "id": c.id,
                "kind": c.kind.as_str(),
                "cap": cap(c.id).as_str(),
                "label": c.label,
                "sub": sub(c.id),
                "rect": {"x": c.rect.min.x, "y": c.rect.min.y, "w": c.rect.width(), "h": c.rect.height()},
            }))
            .collect::<Vec<_>>(),
    })
}
