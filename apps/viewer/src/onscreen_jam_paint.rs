//! The on-screen Jam's painter: [`Host::ui`](crate::onscreen_jam::Host) draws the geometry
//! table docked in a right column, and forwards pointer contact back into the panel core.
//!
//! Every rectangle here is either the table's ([`crate::jam_layout::controls`]) or a piece of
//! decoration *derived from* the table's own rects — the two level-meter bars hang off the Mst
//! and Grp pair, each strip's segment row sits just right of the strip it meters. Nothing in
//! this file carries an independent control rect: if a control is in the wrong place, the
//! table is what is wrong.
//!
//! Which colour a control is lit *is* not this file's business either: [`crate::jam_lights`]
//! resolves every LED byte to a colour and a drive, so the panel and any served page agree on what
//! the glass shows, and this painter only mixes that colour into its own material.
//!
//! What a control is *made of* is not the table's business, so the finishes live here: an
//! unlit silicon cap is a warm grey moulding with a dark end; a lit one is the same silicon
//! with the LED shining through it and a glow behind; a dark translucent cap (the scene row,
//! the matrix, the group bank — [`crate::jam_layout::cap`] says which) has a much darker unlit
//! end; a few caps are a different moulding altogether, listed once in [`face`]. The encoder is
//! a stepped disc with a tick at twelve o'clock. Every colour and every size below is a
//! measurement of the panel, named rather than inlined.
//!
//! egui has no radial gradients and no condensed face, so a cap's highlight is a nested rect
//! and its type is the closest proportional face: both deliberate approximations, said so here
//! and nowhere else. No asset image is used.

use crate::jam_layout::{
    self, Cap, Kind, METER_FOOT, METER_GAP, METER_HEIGHT, SEGMENT_GAP, SEGMENT_W, STRIP_BAR_GAP, STRIP_RULE_HEIGHT, STRIP_RULE_PITCH,
};
use crate::jam_lights::Light;
use crate::onscreen_jam::{Host, surface_size};
use deckard_jam::deckard::leds::{self, Leds};
use eframe::egui;

/// The panel's housing: a near-black moulding, a hairline edge, and a lit top face.
const HOUSING: egui::Color32 = egui::Color32::from_rgb(0x1f, 0x1f, 0x1f);
const HOUSING_EDGE: egui::Color32 = egui::Color32::from_rgb(0x28, 0x28, 0x28);
/// The alpha of the lip along the housing's top face.
const HOUSING_LIP_ALPHA: u8 = 12;
/// The housing's corner radius, in surface units.
const HOUSING_RADIUS: f32 = 3.0;

/// An unlit silicon cap: the dark end of the moulding's own ramp, and the colour a lit one is mixed
/// *from* — an LED adds light to the cap it sits behind, it does not replace it.
const SILICON_BASE: egui::Color32 = egui::Color32::from_rgb(0x7c, 0x77, 0x72);
/// The rim of an inverted cap, which is likewise what it is lit from.
const INVERTED_BASE: egui::Color32 = egui::Color32::from_rgb(0x7e, 0x7a, 0x76);
/// An inverted cap's cut-out face, and the ink that reads as the cut-out.
const FACE_BASE: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);
const FACE_INK: egui::Color32 = egui::Color32::from_rgb(0xe8, 0xe8, 0xe8);
/// The four-way pad's recessed caps and their dim glyphs.
const RECESSED_BASE: egui::Color32 = egui::Color32::from_rgb(0x23, 0x23, 0x23);
const RECESSED_GLYPH: egui::Color32 = egui::Color32::from_rgb(0x55, 0x55, 0x55);
/// An unlit dark translucent cap: the scene row, the matrix, the group bank.
const RGB_BASE: egui::Color32 = egui::Color32::from_rgb(0x38, 0x37, 0x36);
/// The small print in the gaps between the caps: what SHIFT + a button does. It is printed on the
/// *panel*, not on the cap, so it is light grey whatever the button's face is — taking the cap's own
/// ink put dark print on a dark panel, which is why most of the SHIFT layer was invisible.
const SILK_DIM: egui::Color32 = egui::Color32::from_rgb(0x8e, 0x8b, 0x88);
/// Silkscreen ink, unlit and lit.
const INK: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);
const INK_LIT: egui::Color32 = egui::Color32::from_rgb(0x11, 0x11, 0x11);

/// The touch surface: a black well with a hairline border and faint rules across it.
const STRIP_WELL: egui::Color32 = egui::Color32::from_rgb(0x11, 0x11, 0x11);
const STRIP_RULE: egui::Color32 = egui::Color32::from_rgb(0x2a, 0x2a, 0x2a);
/// Strip rules, meter bars and strip rows are sized by the table's shared dressing sizes —
/// [`jam_layout::SEGMENT_W`] et al, one home for both painters, on the panel and the page.

/// The four-way pad: one body shade, and the wedge and neck that run into it in a second — the
/// drawing darkens the two keys the light comes from behind, so up and left are the near shade and
/// right and down the far one. Under the four keys lies one black plate, a plus with rounded corners,
/// and over their noses lies a black X: the plate is what the seams between the keys are made of, so
/// no key carries an outline of its own. The pill is dark until its LED lights.
const DPAD_KEY: egui::Color32 = egui::Color32::from_rgb(0x2c, 0x2c, 0x2c);
const DPAD_NEAR: egui::Color32 = egui::Color32::from_rgb(0x13, 0x13, 0x13);
const DPAD_FAR: egui::Color32 = egui::Color32::from_rgb(0x39, 0x39, 0x39);
const DPAD_PLATE: egui::Color32 = egui::Color32::BLACK;
const DPAD_BAR_OFF: egui::Color32 = egui::Color32::from_rgb(0x4a, 0x4a, 0x4a);

/// A meter or segment that is off; a lit one takes the colour the frame asked for.
const SEGMENT_OFF: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);

/// A cap's corner, in surface units, and its drop shadow's offset.
const CAP_RADIUS: f32 = 1.23 * crate::jam_layout::DENSITY;
const CAP_SHADOW: f32 = 1.23 * crate::jam_layout::DENSITY;
/// A label's face, in surface units: small caps on a 31-unit cap — see
/// [`crate::jam_layout::LABEL_SIZE`], the single source both painters read.
/// The most a label may shrink to fit its cap, as a fraction of [`crate::jam_layout::LABEL_SIZE`]: below this a
/// label is a smudge, and a cap too small for its silkscreen is the table's problem, not type's.
const LABEL_FLOOR: f32 = 0.55;

/// What a cap is moulded in, which the geometry table does not say: the table places controls
/// and shapes them, the painter finishes them. One variant per finish the panel actually has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Face {
    /// The default warm silicon cap.
    Steel,
    /// A black cut-out face in a silicon rim: the side-column and bottom-row buttons.
    Inverted,
    /// The four-way pad's dark recessed caps.
    Recessed,
}

/// The finish the named control is moulded in. The panel has exactly these exceptions; every
/// other cap is [`Face::Steel`]. A finish is not a rect and never becomes one.
fn face(id: &str) -> Face {
    match id {
        "BUTTON_DPAD_UP" | "BUTTON_DPAD_LEFT" | "BUTTON_DPAD_RIGHT" | "BUTTON_DPAD_DOWN" => Face::Recessed,
        "BUTTON_STEP" | "BUTTON_PAD_MODE" | "BUTTON_MACRO" | "BUTTON_LEVEL" | "BUTTON_AUX" | "BUTTON_CONTROL" | "BUTTON_AUTO"
        | "BUTTON_PERFORM" | "BUTTON_NOTES" | "BUTTON_LOCK" | "BUTTON_TUNE" | "BUTTON_SWING" | "BUTTON_SHIFT" => Face::Inverted,
        _ => Face::Steel,
    }
}

/// A palette byte as light, in the painter's own tuple shape: [`crate::jam_lights::from_palette`]
/// holds the resolution, and a strip row and this module's tests read it here.
pub(crate) fn palette_light(byte: u8) -> Option<([u8; 3], f32)> {
    crate::jam_lights::from_palette(byte).map(|light| (light.rgb, light.drive))
}

/// A control's light this frame, in the painter's own tuple shape. Which bank's byte it is, which
/// palette slot that lands in and how hard it drives are all [`crate::jam_lights::control`]'s, so
/// the panel and any served page read one function.
pub(crate) fn light(leds: &Leds, id: &str) -> Option<([u8; 3], f32)> {
    crate::jam_lights::control(leds, id).map(|light| (light.rgb, light.drive))
}

/// The colour a lit control's cap is mixed to: its own unlit moulding, plus the LED's light by as much
/// as the LED drives.
///
/// Two mistakes live behind that sentence, and both showed on the panel. Mixing toward the LED's *own
/// byte* is wrong when the byte is a grey — the white single is `0xdd`, darker than any cap, so a
/// bright light came out darker than a dim one. And mixing from a separate *lit* end is wrong when
/// that end is brighter than the byte — a dim light then came out brighter than a bright one, which is
/// what "resting looks lit and selected looks restful" was. So: the byte is a hue at full brightness
/// ([`hue_at_full`]), the drive is how much of it lands, and the cap is the base it lands on.
pub(crate) fn lit_cap(face: Face, cap: Cap, light: Option<Light>) -> egui::Color32 {
    let Some(light) = light else { return unlit_cap(face, cap) };
    let led = egui::Color32::from_rgb(light.rgb[0], light.rgb[1], light.rgb[2]);
    mix(unlit_cap(face, cap), hue_at_full(led), light.drive)
}

/// The LED's colour with its brightest channel full: the byte names a hue, the drive is the
/// brightness, and a byte whose brightest channel is 221 is not a dimmer white — it is a white seen at
/// a drive the byte does not carry. Scaling it up is what keeps brightness ordered by drive and
/// nothing else, so two lights of the same hue differ only by how hard they drive.
pub(crate) fn hue_at_full(led: egui::Color32) -> egui::Color32 {
    let top = led.r().max(led.g()).max(led.b());
    if top == 0 {
        return led;
    }
    let k = 255.0 / f32::from(top);
    let up = |c: u8| (f32::from(c) * k).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgb(up(led.r()), up(led.g()), up(led.b()))
}

/// The colour an unlit control's cap is moulded in.
fn unlit_cap(face: Face, cap: Cap) -> egui::Color32 {
    match (cap, face) {
        (Cap::Rgb, _) => RGB_BASE,
        (Cap::Silicon, Face::Inverted) => INVERTED_BASE,
        (Cap::Silicon, Face::Recessed) => RECESSED_BASE,
        (Cap::Silicon, Face::Steel) => SILICON_BASE,
    }
}

/// The ink a cap's label is written in: a cut-out face always reads light, a recessed glyph
/// stays dim whether or not its cap is lit, and everything else is dark silkscreen.
fn ink(face: Face, light: Option<Light>) -> egui::Color32 {
    match face {
        // A cut-out's print is backlit: grey on a dead cap, its own near-white when the LED is up,
        // and the level in between — so an inactive button's word reads grey and only a lit one
        // reads white. (Before this the ink was white either way, which made every button look on.)
        Face::Inverted => mix(SILK_DIM, FACE_INK, light.map_or(0.0, |l| l.drive.clamp(0.0, 1.0).sqrt())),
        Face::Recessed => RECESSED_GLYPH,
        Face::Steel => {
            if light.is_some() {
                INK_LIT
            } else {
                INK
            }
        }
    }
}

/// Channel-wise linear mix of two colours: lighting a cap mixes the LED into the moulding, and
/// a straight lerp reads the same on a 31-unit cap.
fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// Table coordinates of a pointer over the drawn surface: the surface rect's offset,
/// unscaled. The core hit-tests in table space, so the painter maps back into it.
pub(crate) fn table_point(rect: egui::Rect, scale: f32, p: egui::Pos2) -> egui::Pos2 {
    egui::pos2((p.x - rect.min.x) / scale, (p.y - rect.min.y) / scale)
}

/// The corner grip's mark: three ribs nested in an invisible right triangle, tucked into the
/// bottom-right corner — the size grip a textarea carries, borrowed rather than invented.
///
/// Each rib runs from the triangle's bottom leg to its right leg, so the rib ends land on the
/// legs and the triangle reads without being drawn: shortest rib at the corner, longest out.
/// It is the only place a drag resizes the panel, so it has to be seen without becoming a
/// control: brighter than the housing's hairline, brighter again while the pointer is in the
/// patch — which is also when the cursor becomes the resize arrow.
pub(crate) fn paint_grip(painter: &egui::Painter, surface: egui::Rect, scale: f32, hovered: bool, moulding: egui::Rect) {
    let ink = match hovered {
        true => egui::Color32::from_rgb(0xd6, 0xd1, 0xc5),
        false => egui::Color32::from_rgb(0xb5, 0xb0, 0xa6),
    };
    // The size grip everyone already knows: three short ribs nested in an invisible right triangle
    // in the bottom-right corner, the ribbed corner a textarea carries. Each rib runs from the
    // triangle's bottom leg to its right leg, so the ends land on the legs and the triangle reads
    // without being drawn — shortest rib at the corner, longest out. Only the ink is the panel's.
    //
    // The mark never draws on a control, whatever size the panel is: on a small window the housing
    // between the last button and the edge is thinner than the mark is tall, and a mark over a button
    // reads as part of the button. Clipped, it simply draws less of itself.
    let painter = painter.with_clip_rect(moulding);
    let leg = crate::jam_window::grip_size(scale).min(moulding.height() - 3.0).max(5.0);
    // Tucked into the corner the way the reference is: the window's rounding eats only the extreme
    // two or three points of the corner tip, so five points of clearance keeps every rib visible.
    let inset = egui::vec2(
        crate::jam_window::GRIP_INSET_RIGHT.min(moulding.width() * 0.35),
        crate::jam_window::GRIP_INSET_BOTTOM.min(moulding.height() * 0.30),
    );
    let corner = egui::pos2(moulding.right() - inset.x, moulding.bottom() - inset.y);
    // Thin ribs with clear air between them: the perpendicular gap is the leg spacing over root
    // two minus the stroke, so a 2-point stroke on a 3.6-point spacing leaves half a point and
    // the three ribs read as one smear. Spread the ribs and thin the stroke instead.
    let stroke = egui::Stroke::new((1.3 * scale).clamp(1.0, 1.8), ink);
    for f in [0.30f32, 0.60, 0.90] {
        painter.line_segment([egui::pos2(corner.x - f * leg, corner.y), egui::pos2(corner.x, corner.y - f * leg)], stroke);
    }
}

/// The bare housing across the bottom of a surface/// The bare housing across the bottom of a surface: from the lowest control's bottom edge down to the
/// panel's own edge. The band runs the full width — the corner's *column* is narrower than the band is
/// tall, and clipping to it would leave one arm of the mark visible.
pub(crate) fn bottom_moulding(surface: egui::Rect, scale: f32, below: f32) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(surface.left(), surface.max.y - below * scale), surface.max)
}

/// Where the surface sits in the space on offer/// Where the surface sits in the space on offer/// Where the surface sits in the space on offer: the same shape, the same scale on both axes, and
/// centred — so a window that is wider or taller than the panel gets equal bezel rather than a dead
/// strip on one side. The painter and the hit test both use this rectangle; nothing re-derives it.
pub(crate) fn centred(offered: egui::Rect, scale: f32, surface: egui::Vec2) -> egui::Rect {
    egui::Rect::from_center_size(offered.center(), egui::vec2(surface.x * scale, surface.y * scale))
}

/// The docked surface's scale for the space on offer: width and height both bind it, so a
/// window shorter than the panel's aspect shrinks the whole panel instead of pushing its
/// bottom row off-screen. The painter draws top-aligned inside its column; what is left over
/// letterboxes below.
pub(crate) fn docked_scale(avail: egui::Vec2, surface: egui::Vec2) -> f32 {
    (avail.x / surface.x).min(avail.y / surface.y)
}

/// One step of the down/move/up triple the core expects, from the pointer button's own held-state.
///
/// The gesture APIs cannot answer this: `drag_started` only fires once the pointer has moved, so a
/// click — press and release in place, which is how every pad and strip is tapped — reported
/// nothing and the on-screen Jam ignored the mouse entirely. The held-state turns true on the
/// press frame and false on the release frame whatever the travel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Contact {
    Down,
    Move,
    Release,
    None,
}

pub(crate) fn contact_step(held: bool, was_down: bool) -> Contact {
    match (was_down, held) {
        (false, true) => Contact::Down,
        (true, true) => Contact::Move,
        (true, false) => Contact::Release,
        (false, false) => Contact::None,
    }
}

/// The four-way pad's keys: which way each one points, away from the pad's centre. Every other
/// measurement of a key is derived from its rectangle — see [`paint_dpad_key`].
pub(crate) fn dpad(id: &str) -> Option<egui::Vec2> {
    match id {
        "BUTTON_DPAD_UP" => Some(egui::vec2(0.0, -1.0)),
        "BUTTON_DPAD_DOWN" => Some(egui::vec2(0.0, 1.0)),
        "BUTTON_DPAD_LEFT" => Some(egui::vec2(-1.0, 0.0)),
        "BUTTON_DPAD_RIGHT" => Some(egui::vec2(1.0, 0.0)),
        _ => None,
    }
}

/// The pad's plate: a plus of two black bars with rounded corners, lying under the four keys. It is
/// what the seams between the keys are made of — the drawing gives a key no outline of its own, so
/// every dark line in the pad is this plate showing through.
pub(crate) fn dpad_frame(up: egui::Rect, down: egui::Rect, left: egui::Rect, right: egui::Rect) -> (egui::Pos2, [egui::Pos2; 4], f32) {
    let centre = up.union(down).union(left).union(right).center();
    // The square the four noses tile is bounded by the keys' *inner* edges, so its corners are two
    // keys' edges crossing — which is exactly where the seams begin and end.
    let corners = [
        egui::pos2(left.max.x, up.max.y),
        egui::pos2(right.min.x, up.max.y),
        egui::pos2(left.max.x, down.min.y),
        egui::pos2(right.min.x, down.min.y),
    ];
    (centre, corners, up.width() / 90.0)
}

/// The plate's two bars: a plus lying under the four keys, and standing `0.0278` of a key — the
/// drawing's half stroke — proud of them on every edge. That margin is the whole point of the plate: it
/// is the pad's black rim, so nothing on a key draws an outline. The drawing's bars are 87 by 245 with a
/// 4-unit stroke laid *outside*, which paints 92 by 250; taking the rim from the keys' own edges instead
/// keeps it even on both axes, where a square plate on a pad a hair off square is not.
///
/// The rounded corners are the drawing's 2.5 plus the stroke it carries outside: 6.5.
pub(crate) fn dpad_plate(up: egui::Rect, down: egui::Rect, left: egui::Rect, right: egui::Rect, unit: f32) -> [egui::Rect; 2] {
    let pad = up.union(down).union(left).union(right);
    let margin = 2.5 * unit;
    [
        egui::Rect::from_min_max(egui::pos2(up.min.x - margin, pad.min.y - margin), egui::pos2(up.max.x + margin, pad.max.y + margin)),
        egui::Rect::from_min_max(egui::pos2(pad.min.x - margin, left.min.y - margin), egui::pos2(pad.max.x + margin, left.max.y + margin)),
    ]
}

fn paint_dpad_plate(painter: &egui::Painter, up: egui::Rect, down: egui::Rect, left: egui::Rect, right: egui::Rect, unit: f32) {
    for bar in dpad_plate(up, down, left, right, unit) {
        painter.rect_filled(bar, 6.5 * unit, DPAD_PLATE);
    }
}

/// The X the noses meet along: two black lines of 4 units, corner to corner of the square they make,
/// laid over their tips. Without it the four noses tile that square seamlessly and the pad reads as
/// one shape instead of four keys.
fn paint_dpad_seams(painter: &egui::Painter, corners: [egui::Pos2; 4], unit: f32) {
    let stroke = egui::Stroke::new(4.0 * unit, DPAD_PLATE);
    painter.line_segment([corners[0], corners[3]], stroke);
    painter.line_segment([corners[1], corners[2]], stroke);
}

/// One key of the four-way pad, as the moulding is drawn: a body with rounded corners, a nose from its
/// inner edge to the pad's centre, and a neck of the nose's shade running on into the body, so the key
/// is three steps of shade with the darkest at the centre. The four noses tile the square between the
/// bodies. The direction is a lit pill set in the body, its long axis on the travel axis — not a
/// printed arrow.
///
/// Every measurement is a fraction of the key, off the drawing's 248-unit square: each body 90 wide
/// across its travel by 77.687 deep along it, corner radius 3.181, the neck 19.67, and the pill 22.62
/// by 6.792 centred 55% of the way out. That the key is wider across than deep is the moulding's rule
/// for all four, not a portrait/landscape split.
fn paint_dpad_key(painter: &egui::Painter, r: egui::Rect, pad: egui::Pos2, away: egui::Vec2, light: Option<Light>, scale: f32) {
    let vertical = away.y != 0.0;
    let depth = if vertical { r.height() } else { r.width() };
    let across = if vertical { r.width() } else { r.height() };
    // `away` points out of the pad, so the inner edge is one depth back from the outer one.
    let outer = r.center() + away * (depth / 2.0);
    let inner = r.center() - away * (depth / 2.0);
    let side = egui::vec2(-away.y, away.x) * (across / 2.0);

    // The body, and no stroke: its edge is where it meets the plate, not a line of its own.
    painter.rect_filled(r, 0.0353 * across, DPAD_KEY);
    // The two keys on the light's far side are a shade darker than the two on its near side. The nose
    // and the neck share one shade, which is what reads as a single face turning inwards.
    let shade = if away.x < 0.0 || away.y < 0.0 { DPAD_NEAR } else { DPAD_FAR };
    // The nose is exactly the body's own width: one unit wider and it outgrows the key it belongs to,
    // which is a step the moulding does not have. The seams between noses are the plate's, drawn over
    // them, so nothing here has to reach past its key to close a corner.
    painter.add(egui::Shape::convex_polygon(vec![pad, inner - side, inner + side], shade, egui::Stroke::NONE));
    // The neck runs *into* the body from its inner edge — outward, the way `away` points — and not on
    // into the pad, where it would bury the neighbouring keys' noses.
    let neck = inner + away * (0.2532 * depth);
    painter.add(egui::Shape::convex_polygon(vec![inner - side, inner + side, neck + side, neck - side], shade, egui::Stroke::NONE));

    // The pill: a quarter of the key long, just past its middle.
    let length = 0.2912 * depth;
    let thickness = 0.0874 * depth;
    let at = outer - away * (0.55 * depth);
    let bar = egui::Rect::from_center_size(at, if vertical { egui::vec2(thickness, length) } else { egui::vec2(length, thickness) });
    let radius = 0.2209 * thickness;
    match light {
        Some(light) => {
            // The pill is a white diffuser, not a tinted one: mixed from its own grey, a palette colour
            // at this size reads as an off pill rather than a lit one — the grey is already brighter
            // than most of the palette. So the light goes through white, and the bleed is wider than
            // the pill's own edge, as a cap's bleed is wider than a cap.
            let led = egui::Color32::from_rgb(light.rgb[0], light.rgb[1], light.rgb[2]);
            let through_white = mix(egui::Color32::WHITE, led, 0.5);
            // The pill is a white diffuser, not a tinted one, and its *level* is the palette's shade:
            // a dim direction reads dim and the bright one reads white. Dropping the drive to make
            // every lit pill bright was wrong — it flattened three dim arrows and one bright into four.
            painter.rect_filled(bar.expand(3.0 * scale), radius, led.gamma_multiply(0.55 * light.drive));
            painter.rect_filled(bar.expand(0.7 * scale), radius, led.gamma_multiply(0.9 * light.drive));
            painter.rect_filled(bar, radius, mix(DPAD_BAR_OFF, through_white, light.drive));
        }
        None => {
            painter.rect_filled(bar, radius, DPAD_BAR_OFF);
        }
    }
}

/// The two level meters: segment bars standing over the Mst/Grp pair in the same column. Their
/// segments are the frame's own — [`crate::jam_lights::meter`] — so the bar fills with whatever the
/// scripts metered, which is what MST, GRP, IN 1, IN 2 and CUE choose between.
pub(crate) fn meter_bars(mst: egui::Rect, grp: egui::Rect) -> [egui::Rect; 2] {
    let centre = (mst.min.x + grp.max.x) / 2.0;
    let half = (SEGMENT_W * 2.0 + METER_GAP) / 2.0;
    let top = mst.min.y - METER_FOOT - METER_HEIGHT;
    [centre - half, centre - half + SEGMENT_W + METER_GAP]
        .map(|x| egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(SEGMENT_W, METER_HEIGHT)))
}

/// One meter bar's segments, top to bottom: the hardware's eight, one per LED — a strip's row has
/// eleven, which is a different bar.
pub(crate) fn meter_segments(bar: egui::Rect) -> [egui::Rect; deckard_jam::map::METER_HEIGHT] {
    let count = deckard_jam::map::METER_HEIGHT as f32;
    let height = (bar.height() - SEGMENT_GAP * (count - 1.0)) / count;
    std::array::from_fn(|i| {
        egui::Rect::from_min_size(egui::pos2(bar.min.x, bar.min.y + i as f32 * (height + SEGMENT_GAP)), egui::vec2(bar.width(), height))
    })
}

/// One bar's segments, top to bottom: a column of [`leds::SEGMENTS`] equal segments.
fn segments(bar: egui::Rect) -> [egui::Rect; leds::SEGMENTS] {
    let count = leds::SEGMENTS as f32;
    let height = (bar.height() - SEGMENT_GAP * (count - 1.0)) / count;
    std::array::from_fn(|i| {
        egui::Rect::from_min_size(egui::pos2(bar.min.x, bar.min.y + i as f32 * (height + SEGMENT_GAP)), egui::vec2(bar.width(), height))
    })
}

/// A strip's eleven-segment row: the column of segments inside the strip's own right edge, as
/// tall as the strip itself. Derived from the strip's own rect, so a moved strip takes its meter
/// with it — a strip is one column wide and its meter is part of that column, not a thing beside
/// it.
pub(crate) fn strip_row(strip: egui::Rect) -> [egui::Rect; leds::SEGMENTS] {
    let bar = egui::Rect::from_min_size(egui::pos2(strip.max.x - SEGMENT_W, strip.min.y), egui::vec2(SEGMENT_W, strip.height()));
    segments(bar)
}

/// The part of a strip a finger reads as its well: the column less the segment row's own strip
/// down the right edge, which is what the design draws.
fn strip_well(strip: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(strip.min, egui::pos2(strip.max.x - SEGMENT_W - STRIP_BAR_GAP, strip.max.y))
}

/// A button or pad cap: drop shadow, base, inset top highlight. Unlit the base is the cap's
/// moulding; lit the LED owns the base with a glow behind it, and an inverted cap keeps its
/// cut-out face black while its rim takes the light.
fn paint_cap(painter: &egui::Painter, r: egui::Rect, cap: Cap, face: Face, light: Option<Light>, scale: f32) {
    let radius = CAP_RADIUS * scale;
    painter.rect_filled(r.translate(egui::vec2(0.0, CAP_SHADOW * scale)), radius, egui::Color32::from_black_alpha(110));
    if let Some(light) = light {
        // The light behind the cap, as the LEDs on the glass bleed through the moulding.
        let led = egui::Color32::from_rgb(light.rgb[0], light.rgb[1], light.rgb[2]);
        painter.rect_filled(r.expand(2.0 * scale), radius + 2.0 * scale, hue_at_full(led).gamma_multiply(0.45 * light.drive));
    }
    painter.rect_filled(r, radius, lit_cap(face, cap, light));
    // The highlight: light from above, the cap's top edge catching it. A pixel's worth, as the
    // fork's `inset 0 1px` means — as a fraction of the cap it became a band above the label.
    let lip_height = (1.4 * scale).max(r.height() * 0.02).min(2.5 * scale);
    let lip = egui::Rect::from_min_max(r.min, egui::pos2(r.max.x, r.min.y + lip_height));
    painter.rect_filled(lip, radius, egui::Color32::from_white_alpha(if light.is_some() { 76 } else { 24 }));
    if face == Face::Inverted {
        // The cut-out: a black face inset in the moulding, its text written light.
        painter.rect_filled(r.shrink(2.0 * scale), radius, FACE_BASE);
    }
}

/// A cap's label at the largest size that fits inside it: the table's [`crate::jam_layout::LABEL_SIZE`] until the
/// silkscreen is wider than the cap, then smaller. "NOTE REPEAT" on a single column is the case
/// that forced it — the print ran past both edges of its cap, which reads as a printing fault —
/// and a label that shrinks a little is better than one that spills. The cap is the table's; only
/// the type shrinks, and only to [`LABEL_FLOOR`] of the print's size.
pub(crate) fn label_font(painter: &egui::Painter, text: &str, cap_width: f32, scale: f32, family: &egui::FontFamily) -> egui::FontId {
    let full = crate::jam_layout::LABEL_SIZE * scale;
    let floor = full * LABEL_FLOOR;
    // A hair of margin either side, so a label that exactly fits does not touch the cap's edge.
    let room = (cap_width - 2.0 * scale).max(full);
    let mut font = egui::FontId::new(full, family.clone());
    while font.size > floor {
        let width = painter.layout_no_wrap(text.to_owned(), font.clone(), INK).size().x;
        if width <= room {
            break;
        }
        let next = (font.size * room / width).max(floor);
        if (next - font.size).abs() < 1e-3 {
            break;
        }
        font = egui::FontId::new(next, family.clone());
    }
    font
}

/// The touch surface: a black well, its hairline border, and the faint rules a finger reads
/// its place between.
fn paint_strip(painter: &egui::Painter, r: egui::Rect, scale: f32) {
    let well = strip_well(r);
    let radius = 3.0 * scale;
    painter.rect_filled(well, radius, STRIP_WELL);
    let rule = egui::Stroke::new((STRIP_RULE_HEIGHT * scale).max(1.0), STRIP_RULE);
    let mut y = well.min.y + STRIP_RULE_PITCH * scale;
    while y < well.max.y - STRIP_RULE_HEIGHT * scale {
        painter.line_segment([egui::pos2(well.min.x, y), egui::pos2(well.max.x, y)], rule);
        y += STRIP_RULE_PITCH * scale;
    }
    painter.rect_stroke(well, radius, egui::Stroke::new(1.0 * scale, STRIP_RULE), egui::StrokeKind::Middle);
}

/// One segment of a meter or a strip row: dark when it has no light, the light's own colour
/// with a glow behind it when it has.
fn paint_segment(painter: &egui::Painter, r: egui::Rect, light: Option<Light>, scale: f32) {
    let radius = 0.5 * scale;
    let Some(light) = light else {
        painter.rect_filled(r, radius, SEGMENT_OFF);
        return;
    };
    let led = egui::Color32::from_rgb(light.rgb[0], light.rgb[1], light.rgb[2]);
    painter.rect_filled(r.expand(1.0 * scale), radius, led.gamma_multiply(0.25 * light.drive));
    painter.rect_filled(r, radius, mix(SEGMENT_OFF, led, light.drive));
}

impl Host {
    /// Draw the whole panel scaled into the available space, and forward pointer contact into
    /// [`Panel`](crate::onscreen_jam::Panel). Closed, or with no frame yet, nothing is drawn.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if !self.open || self.leds.is_none() {
            // A panel that closes while the keyboard holds SHIFT must let it go.
            if self.key_shift {
                self.key_shift = false;
                self.panel.set_shift(false);
            }
            return;
        }
        let surface = surface_size();
        // The space on offer, and the picture fitted into it. The picture keeps the surface's shape
        // and is **centred** in what it is given: a window whose shape is not the panel's cannot be
        // filled by a picture that is not distorted, so the leftover is bezel on both sides rather
        // than a dead strip on the right and the bottom — and the bezel is the panel's own moulding,
        // so it reads as the housing's edge instead of as a window the app failed to draw in.
        // The side drawer of held keys takes the left edge; the surface fits the rest.
        let (side, offered) = {
            let all = ui.available_rect_before_wrap();
            all.split_left_right_at_x(all.left() + crate::onscreen_mk3::drawer::width(self.drawer))
        };
        crate::onscreen_mk3::drawer::ui(ui, side, &mut self.drawer, &crate::onscreen_jam::HOLDS, &mut self.panel);
        let scale = docked_scale(offered.size(), surface);
        let rect = centred(offered, scale, surface);
        // The widget is the picture, to the point: what egui latches a press to is what the user sees.
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.drawn = Some((rect, scale));
        // In its own window the panel sizes itself, from a drag in the moulding band: the window
        // manager is told nothing and asked nothing, so the shape cannot be broken and no drag races
        // a correction. Docked, there is no window of its own to resize — the dock column decides.
        if self.own_window {
            // The corner patch is the one place a drag resizes the window. A control under it keeps its
            // own press, so the sliver the patch overlaps stays the control's.
            let under = ui
                .input(|i| i.pointer.latest_pos())
                .filter(|p| rect.contains(*p))
                .and_then(|p| crate::jam_layout::at(table_point(rect, scale, p)))
                .is_some();
            let _ = crate::jam_window::grip_resize(ui, rect, scale, surface.x / surface.y, under);
        }
        crate::jam_window::trace_geometry("jam", ui.ctx(), offered, rect, scale);
        let trace = true;
        // Touch contacts, each with its own identity: egui reports a `Touch` per finger *in
        // addition to* the pointer the first touch drives, so while any touch is live the
        // pointer path below would double-report it — it stays out of the way until every
        // touch lifts.
        // The keyboard's SHIFT is the controller's while the pointer is over this panel: SHIFT+strip
        // is the fine drag, SHIFT+LEVEL is pan, and neither is reachable with a mouse otherwise.
        let shift = crate::onscreen_mk3_paint::key_shift(resp.hovered(), ui.input(|i| i.focused), ui.input(|i| i.modifiers.shift));
        if shift != self.key_shift {
            self.key_shift = shift;
            self.panel.set_shift(shift);
        }
        let contacts: Vec<(egui::TouchId, egui::TouchPhase, egui::Pos2)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match *e {
                    egui::Event::Touch { id, phase, pos, .. } => Some((id, phase, pos)),
                    _ => None,
                })
                .collect()
        });
        if !contacts.is_empty() || !self.touches.is_empty() {
            self.forward_touches(rect, scale, &contacts);
        // Pointer contact, in table coordinates: press, drag and release pair exactly as the
        // core's down/move/up do, so a click is a down then an up.
        } else {
            // The button's held-state, not egui's drag gesture: a tap does not move, so
            // `drag_started` never fired for it and every click was swallowed — the same bug the
            // MK3's panel had. `interact_pointer_pos` is the press/drag position;
            // `hover_pos` keeps a release that lands where the pointer already was.
            // egui's own widget state decides the press, with the pointer's own position as the
            // fallback: a press on the surface is the panel's whatever the widget latching did with
            // it. A shape's edge is its hit box's edge, and a click on the left or the bottom of a
            // control is a click on that control — the widget's `hovered`/`is_pointer_button_down_on`
            // can be empty for a press the pointer plainly made (a window that resized under the
            // pointer, a viewport's second pass, a clip rect that has not caught up), and that is a
            // click nobody hears.
            let over = ui.input(|i| i.pointer.latest_pos()).filter(|p| rect.contains(*p));
            let held = resp.is_pointer_button_down_on() || (over.is_some() && ui.input(|i| i.pointer.primary_down()));
            let at = resp.interact_pointer_pos().or_else(|| resp.hover_pos()).or(over);
            match contact_step(held, self.pointer_down) {
                Contact::Down => {
                    if let Some(p) = at {
                        let table = table_point(rect, scale, p);
                        if trace {
                            let found = crate::jam_layout::at(table).map(|c| c.id).unwrap_or("nothing");
                            crate::jam_window::trace_press("jam", p, table, found);
                        }
                        self.panel.pointer_down(0, table);
                    }
                    self.pointer_down = true;
                }
                Contact::Move => {
                    if let Some(p) = at {
                        self.panel.pointer_move(0, table_point(rect, scale, p));
                    }
                }
                Contact::Release => {
                    self.panel.pointer_up(0);
                    self.pointer_down = false;
                }
                Contact::None => {}
            }
        }
        // A wheel tick over the surface is the encoder's own turn.
        if resp.hovered() || ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| rect.contains(p)) {
            let ticks = ui.input(|i| i.smooth_scroll_delta.y);
            if ticks != 0.0 {
                self.panel.wheel(ticks.signum() as i32);
            }
        }
        // The bezel: the panel's own moulding across the whole space on offer, so the leftover either
        // side of a non-ratio window is the housing continuing rather than a hole in the drawing.
        ui.painter_at(offered).rect_filled(offered, 0.0, HOUSING);
        let painter = ui.painter_at(rect);
        let place = |t: egui::Rect| {
            egui::Rect::from_min_size(
                rect.min + egui::vec2(t.min.x * scale, t.min.y * scale),
                egui::vec2(t.width() * scale, t.height() * scale),
            )
        };
        // The housing: the moulding, its hairline edge, and the lip along its top face.
        painter.rect_filled(rect, HOUSING_RADIUS * scale, HOUSING);
        painter.rect_stroke(
            rect.shrink(0.5 * scale),
            HOUSING_RADIUS * scale,
            egui::Stroke::new(1.0 * scale, HOUSING_EDGE),
            egui::StrokeKind::Middle,
        );
        painter.line_segment(
            [
                rect.min + egui::vec2(HOUSING_RADIUS * scale, 1.0 * scale),
                egui::pos2(rect.max.x - HOUSING_RADIUS * scale, rect.min.y + 1.0 * scale),
            ],
            egui::Stroke::new(1.0 * scale, egui::Color32::from_white_alpha(HOUSING_LIP_ALPHA)),
        );
        // The four-way pad's centre, which each key's nose points at; the four corners those noses
        // make, which is where the seams run; and the drawing's unit, since the plate and the seams
        // are measured in it and the keys are not.
        let pad_keys = |id: &str| place(jam_layout::control(id).expect("the pad").rect);
        let (pad_up, pad_down, pad_left, pad_right) =
            (pad_keys("BUTTON_DPAD_UP"), pad_keys("BUTTON_DPAD_DOWN"), pad_keys("BUTTON_DPAD_LEFT"), pad_keys("BUTTON_DPAD_RIGHT"));
        let (pad_centre, pad_seams, pad_unit) = dpad_frame(pad_up, pad_down, pad_left, pad_right);
        paint_dpad_plate(&painter, pad_up, pad_down, pad_left, pad_right, pad_unit);
        let Some(frame) = self.leds.as_ref() else { return };
        // The two level meters, over the column's pair of buttons: a segment per LED, lit from the
        // bottom as the hardware fills them.
        if let (Some(mst), Some(grp)) = (jam_layout::control("BUTTON_MST"), jam_layout::control("BUTTON_GRP")) {
            for (column, bar) in meter_bars(mst.rect, grp.rect).into_iter().enumerate() {
                let row = crate::jam_lights::meter(frame, column);
                for (at, segment) in meter_segments(bar).into_iter().enumerate() {
                    let light = row.and_then(|row| row[at]);
                    paint_segment(&painter, place(segment), light, scale);
                }
            }
        }
        // Resolved once per frame: the family exists only after the app's fonts are installed,
        // and asking per control would rebuild the family list sixty times a second.
        let label_family = crate::layout::jam_family(ui.ctx());
        for control in jam_layout::controls() {
            let r = place(control.rect);
            let lit = crate::jam_lights::control(frame, control.id);
            match control.kind {
                // A matrix cell is a cap like a button's: same shape, its own LED.
                Kind::Button | Kind::Pad if dpad(control.id).is_some() => {
                    let away = dpad(control.id).expect("checked above");
                    paint_dpad_key(&painter, r, pad_centre, away, lit, scale);
                }
                Kind::Button | Kind::Pad => {
                    paint_cap(&painter, r, jam_layout::cap(control.id), face(control.id), lit, scale);
                    // The glass prints three things here, in three places: the label centred in
                    // the cap, the SHIFT function in the gap *above* the cap in a smaller face, and
                    // — on a matrix cell that carries one — a number in the cap's top-left corner.
                    let ink = ink(face(control.id), lit);
                    let sub = jam_layout::sub(control.id);
                    if !sub.is_empty() {
                        let small = egui::FontId::new((crate::jam_layout::SUB_SIZE * scale).max(5.0), label_family.clone());
                        painter.text(egui::pos2(r.center().x, r.min.y - 1.0 * scale), egui::Align2::CENTER_BOTTOM, sub, small, SILK_DIM);
                    }
                    if !control.label.is_empty() {
                        let text = control.label.to_uppercase();
                        let font = label_font(&painter, &text, r.width(), scale, &label_family);
                        if control.kind == Kind::Pad {
                            // A number in the cap's own corner, as the step block prints it.
                            painter.text(
                                egui::pos2(r.min.x + r.width() * 0.07, r.min.y + r.height() * 0.12),
                                egui::Align2::LEFT_TOP,
                                text,
                                egui::FontId::new((r.height() * 0.34).max(5.0), label_family.clone()),
                                ink,
                            );
                        } else {
                            painter.text(r.center(), egui::Align2::CENTER_CENTER, text, font, ink);
                        }
                    }
                }
                // The Jam's encoder is the MK3's knob, larger: one material across both panels, and
                // the same travelling light while it turns (phase and speed are the panel's own,
                // from `moved`, so a slow nudge crawls and a flick whirls whichever control it is).
                Kind::Knob => {
                    crate::onscreen_mk3_paint::paint_knob(&painter, r, scale);
                    if let Some(turn) = self.panel.turning() {
                        let age = std::time::Instant::now().saturating_duration_since(turn.at);
                        crate::onscreen_mk3_paint::paint_turn(&painter, r, turn.dir, turn.speed, age, turn.phase, 0.90, scale);
                    }
                }
                Kind::Strip => {
                    let row = strip_row(control.rect);
                    paint_strip(&painter, r, scale);
                    let segments = crate::jam_lights::strip(frame, control.id);
                    for (i, at) in row.iter().enumerate() {
                        paint_segment(&painter, place(*at), segments.as_ref().and_then(|row| row[i]), scale);
                    }
                }
                // The table draws none of these; a kind it grows later paints as nothing
                // rather than as some other control's shape.
                Kind::Jog | Kind::Screen => {}
            }
        }
        // Over the noses, not under them: the seams are what parts the four keys, and a key that
        // reached their corners would close them.
        paint_dpad_seams(&painter, pad_seams, pad_unit);
        // Last, so nothing paints over it: the corner mark sits on the finished housing.
        let lowest =
            crate::jam_layout::controls().iter().fold(egui::Vec2::ZERO, |at, c| egui::vec2(at.x.max(c.rect.max.x), at.y.max(c.rect.max.y)));
        let moulding = bottom_moulding(rect, scale, surface.y - lowest.y);
        paint_grip(
            &ui.painter_at(rect),
            rect,
            scale,
            ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| crate::jam_window::grip_patch(rect, scale).contains(p)),
            moulding,
        );
    }
}
