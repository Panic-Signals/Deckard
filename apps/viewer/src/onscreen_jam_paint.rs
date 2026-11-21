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

use crate::jam_layout::{self, Cap, Kind};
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

/// An unlit silicon cap: the dark end of the moulding's own ramp.
const SILICON_BASE: egui::Color32 = egui::Color32::from_rgb(0x7c, 0x77, 0x72);
/// The end a lit silicon cap shines through: the same moulding, lit from behind.
const SILICON_LIT: egui::Color32 = egui::Color32::from_rgb(0xd0, 0xcc, 0xc8);
/// The rim of an inverted cap, and the end it lights to.
const INVERTED_BASE: egui::Color32 = egui::Color32::from_rgb(0x7e, 0x7a, 0x76);
const INVERTED_LIT: egui::Color32 = egui::Color32::from_rgb(0x90, 0x8c, 0x88);
/// An inverted cap's cut-out face, and the ink that reads as the cut-out.
const FACE_BASE: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);
const FACE_INK: egui::Color32 = egui::Color32::from_rgb(0xe8, 0xe8, 0xe8);
/// The four-way pad's recessed caps and their dim glyphs.
const RECESSED_BASE: egui::Color32 = egui::Color32::from_rgb(0x23, 0x23, 0x23);
const RECESSED_GLYPH: egui::Color32 = egui::Color32::from_rgb(0x55, 0x55, 0x55);
/// An unlit dark translucent cap: the scene row, the matrix, the group bank.
const RGB_BASE: egui::Color32 = egui::Color32::from_rgb(0x38, 0x37, 0x36);
/// The end a lit dark cap mixes its LED into: dark enough to keep the hue saturated.
const RGB_LIT: egui::Color32 = egui::Color32::from_rgb(0x28, 0x26, 0x24);
/// Silkscreen ink, unlit and lit.
const INK: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);
const INK_LIT: egui::Color32 = egui::Color32::from_rgb(0x11, 0x11, 0x11);

/// The encoder's ring, its stepped face from edge to crown, and its tick.
const ENCODER_RING: egui::Color32 = egui::Color32::from_rgb(0x50, 0x50, 0x50);
const ENCODER_EDGE: egui::Color32 = egui::Color32::from_rgb(0x33, 0x33, 0x33);
const ENCODER_MID: egui::Color32 = egui::Color32::from_rgb(0x3c, 0x3c, 0x3c);
const ENCODER_CROWN: egui::Color32 = egui::Color32::from_rgb(0x4a, 0x4a, 0x4a);
const ENCODER_TICK: egui::Color32 = egui::Color32::from_rgb(0x88, 0x88, 0x88);

/// The touch surface: a black well with a hairline border and faint rules across it.
const STRIP_WELL: egui::Color32 = egui::Color32::from_rgb(0x11, 0x11, 0x11);
const STRIP_RULE: egui::Color32 = egui::Color32::from_rgb(0x2a, 0x2a, 0x2a);
/// How far apart the rules across a strip are, and how tall one is, in surface units.
const STRIP_RULE_PITCH: f32 = 7.4;
const STRIP_RULE_HEIGHT: f32 = 1.2;

/// A meter or segment that is off; a lit one takes the colour the frame asked for.
const SEGMENT_OFF: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);

/// The segment geometry, in surface units, measured off the design at this stage's scale: one
/// segment is 3.35 wide with 3.09 between neighbours, the meters stand 111.2 tall and 28.9 apart,
/// and each strip's row is 11 segments.
const SEGMENT_W: f32 = 3.35;
const SEGMENT_GAP: f32 = 3.09;
const METER_HEIGHT: f32 = 111.2;
const METER_GAP: f32 = 28.9;
/// The gap the right column leaves between the meters and the Mst/Grp pair under them.
const METER_FOOT: f32 = 10.7;
/// The gap between a strip's well and the segment row inside its own column.
const STRIP_BAR_GAP: f32 = 3.0;

/// A cap's corner, in surface units, and its drop shadow's offset.
const CAP_RADIUS: f32 = 1.23;
const CAP_SHADOW: f32 = 1.23;
/// A label's face, in surface units: small caps on a 14-unit cap.
pub(crate) const LABEL_SIZE: f32 = 7.4;
/// The most a label may shrink to fit its cap, as a fraction of [`LABEL_SIZE`]: below this a
/// label is a smudge, and a cap too small for its silkscreen is the table's problem, not type's.
const LABEL_FLOOR: f32 = 0.55;

/// What a cap is moulded in, which the geometry table does not say: the table places controls
/// and shapes them, the painter finishes them. One variant per finish the panel actually has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    /// The default warm silicon cap.
    Steel,
    /// A black cut-out face in a silicon rim: the side-column and bottom-row buttons.
    Inverted,
    /// The four-way pad's dark recessed caps.
    Recessed,
    /// A coloured unlit end: Play, Rec and In1 each carry their own.
    Tinted([u8; 3]),
}

/// The finish the named control is moulded in. The panel has exactly these exceptions; every
/// other cap is [`Face::Steel`]. A finish is not a rect and never becomes one.
fn face(id: &str) -> Face {
    match id {
        "BUTTON_PLAY" => Face::Tinted([0x4e, 0x7a, 0x5e]),
        "BUTTON_RECORD" => Face::Tinted([0x7a, 0x54, 0x54]),
        "BUTTON_IN1" => Face::Tinted([0x54, 0x6a, 0x7a]),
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

/// The colour a lit control's cap is mixed to. The light itself is what [`crate::jam_lights`]
/// resolved; the end it mixes into is this moulding's own, so a lit cap keeps its material.
fn lit_cap(face: Face, cap: Cap, light: Option<Light>) -> egui::Color32 {
    let Some(light) = light else { return unlit_cap(face, cap) };
    let led = egui::Color32::from_rgb(light.rgb[0], light.rgb[1], light.rgb[2]);
    let base = match (cap, face) {
        (Cap::Rgb, _) => RGB_LIT,
        (Cap::Silicon, Face::Inverted) => INVERTED_LIT,
        (Cap::Silicon, Face::Tinted(end)) => egui::Color32::from_rgb(end[0], end[1], end[2]),
        (Cap::Silicon, Face::Recessed) => RECESSED_BASE,
        (Cap::Silicon, Face::Steel) => SILICON_LIT,
    };
    mix(base, led, light.drive)
}

/// The colour an unlit control's cap is moulded in.
fn unlit_cap(face: Face, cap: Cap) -> egui::Color32 {
    match (cap, face) {
        (Cap::Rgb, _) => RGB_BASE,
        (Cap::Silicon, Face::Inverted) => INVERTED_BASE,
        (Cap::Silicon, Face::Tinted(end)) => egui::Color32::from_rgb(end[0], end[1], end[2]),
        (Cap::Silicon, Face::Recessed) => RECESSED_BASE,
        (Cap::Silicon, Face::Steel) => SILICON_BASE,
    }
}

/// The ink a cap's label is written in: a cut-out face always reads light, a recessed glyph
/// stays dim whether or not its cap is lit, and everything else is dark silkscreen.
fn ink(face: Face, light: Option<Light>) -> egui::Color32 {
    match face {
        Face::Inverted => FACE_INK,
        Face::Recessed => RECESSED_GLYPH,
        Face::Steel | Face::Tinted(_) => {
            if light.is_some() {
                INK_LIT
            } else {
                INK
            }
        }
    }
}

/// Channel-wise linear mix of two colours: lighting a cap mixes the LED into the moulding, and
/// a straight lerp reads the same on a 14-unit cap.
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

/// The two level meters: segment bars standing over the Mst/Grp pair in the same column. The
/// Jam's own VU LEDs have no name in [`deckard_jam::deckard::leds`] — no script in this slice sets one —
/// so the bars are the panel's dark moulding and never claim a level it does not have.
fn meter_bars(mst: egui::Rect, grp: egui::Rect) -> [egui::Rect; 2] {
    let centre = (mst.min.x + grp.max.x) / 2.0;
    let half = (SEGMENT_W * 2.0 + METER_GAP) / 2.0;
    let top = mst.min.y - METER_FOOT - METER_HEIGHT;
    [centre - half, centre - half + SEGMENT_W + METER_GAP]
        .map(|x| egui::Rect::from_min_size(egui::pos2(x, top), egui::vec2(SEGMENT_W, METER_HEIGHT)))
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
        painter.rect_filled(r.expand(2.0 * scale), radius + 2.0 * scale, led.gamma_multiply(0.30 * light.drive));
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

/// A cap's label at the largest size that fits inside it: the table's [`LABEL_SIZE`] until the
/// silkscreen is wider than the cap, then smaller. "NOTE REPEAT" on a single column is the case
/// that forced it — the print ran past both edges of its cap, which reads as a printing fault —
/// and a label that shrinks a little is better than one that spills. The cap is the table's; only
/// the type shrinks, and only to [`LABEL_FLOOR`] of the print's size.
pub(crate) fn label_font(painter: &egui::Painter, text: &str, cap_width: f32, scale: f32, family: &egui::FontFamily) -> egui::FontId {
    let full = LABEL_SIZE * scale;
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

/// The encoder's drawn parts, in surface units: the one centre the shadow, the ring and every
/// face ring share, and the fork's nub at the cap's top edge. Split out from the drawing so a test
/// can check the centring without a painter — "not vertically centred" is a geometry fact.
pub(crate) struct EncoderParts {
    /// The one centre: rim, face rings and the nub's midline all take their x from here.
    pub centre: egui::Pos2,
    pub radius: f32,
    /// The face inset behind the rim.
    pub face: f32,
    /// Where the shadow disc hangs: a hair below the centre, never a radius.
    pub shadow: egui::Pos2,
    pub shadow_radius: f32,
    /// The tick: a nub at the top of the cap, as the fork's `.encoder::after` draws it (top 2 px,
    /// 3 px tall), not a needle floating above the centre.
    pub nub: egui::Rect,
}

pub(crate) fn encoder_parts(r: egui::Rect, scale: f32) -> EncoderParts {
    let centre = r.center();
    let radius = r.width().min(r.height()) / 2.0;
    let face = (radius - 2.0 * scale).max(0.0);
    let w = (face * 0.10).max(1.0 * scale);
    let tall = (radius * 0.26).max(2.0 * scale);
    let top = centre.y - radius + 2.0 * scale;
    EncoderParts {
        centre,
        radius,
        face,
        shadow: centre + egui::vec2(0.0, 1.0 * scale),
        shadow_radius: (radius * 0.97).max(0.0),
        nub: egui::Rect::from_min_size(egui::pos2(centre.x - w / 2.0, top), egui::vec2(w, tall)),
    }
}

/// The encoder: drop shadow, dark ring, stepped face, and the fork's nub tick at twelve o'clock.
/// Rim, face and crown share one centre, and the shadow sits under that same centre: a shadow
/// drawn a full radius lower reads as a black crescent and makes the cap look off-centre.
fn paint_encoder(painter: &egui::Painter, r: egui::Rect, scale: f32) {
    let parts = encoder_parts(r, scale);
    let (c, face) = (parts.centre, parts.face);
    // A shadow under the cap, not a crescent: a smaller disc drawn a hair lower keeps a rim of
    // shadow all round instead of a black band along the bottom edge only.
    painter.circle_filled(parts.shadow, parts.shadow_radius, egui::Color32::from_black_alpha(90));
    painter.circle_filled(c, parts.radius, ENCODER_RING);
    painter.circle_filled(c, face, ENCODER_EDGE);
    painter.circle_filled(c, face * 0.78, ENCODER_MID);
    painter.circle_filled(c, face * 0.55, ENCODER_CROWN);
    painter.rect_filled(parts.nub, 1.0 * scale, ENCODER_TICK);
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
            return;
        }
        let surface = surface_size();
        let scale = docked_scale(ui.available_size(), surface);
        let size = egui::vec2(surface.x * scale, surface.y * scale);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        // Touch contacts, each with its own identity: egui reports a `Touch` per finger *in
        // addition to* the pointer the first touch drives, so while any touch is live the
        // pointer path below would double-report it — it stays out of the way until every
        // touch lifts.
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
            let held = resp.is_pointer_button_down_on();
            let at = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
            match contact_step(held, self.pointer_down) {
                Contact::Down => {
                    if let Some(p) = at {
                        self.panel.pointer_down(0, table_point(rect, scale, p));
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
        if resp.hovered() {
            let ticks = ui.input(|i| i.smooth_scroll_delta.y);
            if ticks != 0.0 {
                self.panel.wheel(ticks.signum() as i32);
            }
        }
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
        // The two level meters, over the column's pair of buttons.
        if let (Some(mst), Some(grp)) = (jam_layout::control("BUTTON_MST"), jam_layout::control("BUTTON_GRP")) {
            for bar in meter_bars(mst.rect, grp.rect) {
                for segment in segments(bar) {
                    // The meters have no light to show (see `meter_bars`): the panel's own
                    // moulding, dark, rather than a level it does not have.
                    paint_segment(&painter, place(segment), None, scale);
                }
            }
        }
        let Some(frame) = self.leds.as_ref() else { return };
        // Resolved once per frame: the family exists only after the app's fonts are installed,
        // and asking per control would rebuild the family list sixty times a second.
        let label_family = crate::layout::jam_family(ui.ctx());
        for control in jam_layout::controls() {
            let r = place(control.rect);
            let lit = crate::jam_lights::control(frame, control.id);
            match control.kind {
                // A matrix cell is a cap like a button's: same shape, its own LED.
                Kind::Button | Kind::Pad => {
                    paint_cap(&painter, r, jam_layout::cap(control.id), face(control.id), lit, scale);
                    if !control.label.is_empty() {
                        // Bold Roboto at the print's weight: the fork's 600-weight condensed
                        // face is not in the tree, and egui's default is thin. Long silkscreen
                        // shrinks to fit its cap (see `label_font`).
                        let text = control.label.to_uppercase();
                        let font = label_font(&painter, &text, r.width(), scale, &label_family);
                        painter.text(r.center(), egui::Align2::CENTER_CENTER, text, font, ink(face(control.id), lit));
                    }
                }
                Kind::Knob => paint_encoder(&painter, r, scale),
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
    }
}
