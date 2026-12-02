//! The on-screen MK3's painter: [`Host::ui`](crate::onscreen_mk3::Host) draws the table
//! docked in the main window.
//!
//! The geometry comes from [`crate::mk3_layout`], the lights from
//! [`crate::mk3_lights::color`] — this module owns no palette beyond the fork's
//! own material tokens — and pointer contact is forwarded to
//! [`Panel`](crate::onscreen_mk3::Panel)'s methods with table coordinates. It
//! holds no gesture logic of its own: a behaviour question belongs in the core,
//! with a test, not in a line of painter.
//!
//! The material is the jamulator fork's (`~/jamini-jamulator/css/jamulator.scss`
//! `#controller-mk3`, `index.html` lines 162-340): 1 px corners, a 2 px drop
//! shadow, an inset top highlight, condensed uppercase micro-type on silicon
//! buttons, dark translucent rgb caps on pads/mutes/groups, no text on pads,
//! knobs or the jog, no cap at all on the wheel's press (the jog's disc is what
//! you see there), a display bezel behind the screens, four detent dots
//! around the jog, and the strip's dot row over its placeholder bar. egui
//! offers no radial gradients and no condensed face, so the highlight is two
//! nested rounded rects (or nested discs, for the encoders) and the type is
//! the closest proportional face — both deliberate approximations, said so here.
//! No new dependency; no asset image (the fork uses none either).

use crate::mk3_layout::{self, Kind};
use crate::mk3_lights;
use crate::onscreen_mk3::Host;
use eframe::egui;
use std::time::Instant;

/// The frame's screens: both displays side by side, one image, as [`crate::Mk3Out`] documents.
const SCREEN_W: usize = 960;
const SCREEN_H: usize = 272;

/// The surface behind the controls: the fork's `--bg-controller`.
const SURFACE: egui::Color32 = egui::Color32::from_rgb(0x1f, 0x1f, 0x1f);
/// The display bezel the two screens sit in: the fork's `.mk3-display-box`.
const DISPLAY_BOX: egui::Color32 = egui::Color32::from_rgb(0x10, 0x10, 0x10);
/// An unlit silicon cap: the fork's `.jam-btn` radial base, dark end.
/// An unlit silicon cap: near-black. The hardware's small buttons are dark rubber with white
/// silkscreen, and a mid grey reads as a different device beside the porcelain caps.
const SILICON_BASE: egui::Color32 = egui::Color32::from_rgb(0x2b, 0x2a, 0x28);
/// Silkscreen on a dark cap: white, on every unlit button in the photo.
const INK_LIGHT: egui::Color32 = egui::Color32::from_rgb(0xe6, 0xe2, 0xdd);
/// A dark button's legend with no LED behind it. Dim — the hardware backlights the print, so an
/// unlit button reads as a faint word on black rubber rather than as white type.
/// The touch strip: a bar, a recess cut into it, and the edges of that cut.
const STRIP_BAR: egui::Color32 = egui::Color32::from_rgb(0x33, 0x33, 0x31);
const STRIP_RECESS: egui::Color32 = egui::Color32::from_rgb(0x12, 0x12, 0x11);
const STRIP_EDGE_DARK: egui::Color32 = egui::Color32::from_rgb(0x0a, 0x0a, 0x09);
const STRIP_EDGE_LIGHT: egui::Color32 = egui::Color32::from_rgb(0x5a, 0x5a, 0x57);
/// An unlit dot in a dot row — the strip's segments and the wheel's four detent dots: the
/// moulding, visible as a dot but carrying no light.
const STRIP_DOT_OFF: egui::Color32 = egui::Color32::from_rgb(0x3a, 0x3a, 0x38);
/// The end caps: a shade above the bar, so the slot has ends you can see.
const STRIP_CAP: egui::Color32 = egui::Color32::from_rgb(0x3d, 0x3d, 0x3b);
const SILK_DIM: egui::Color32 = egui::Color32::from_rgb(0x7d, 0x7b, 0x78);
/// An unlit rgb cap: the fork's `.btn-rgb:not(.lit)` linear base, dark end.
/// An unlit RGB cap: grey. These are translucent caps over an LED, so the cap is only as bright as
/// the light behind it — unlit is grey, a lit one is cream, a full one is white. Painting them
/// porcelain while off made every pad look lit.
const RGB_BASE: egui::Color32 = egui::Color32::from_rgb(0x6e, 0x6e, 0x6e);
/// The screen with no picture: a dark well, not porcelain (it is a display, not a cap).
const SCREEN_OFF: egui::Color32 = egui::Color32::from_rgb(0x1c, 0x1b, 0x1a);
/// Silkscreen ink, unlit and lit: the fork's `.jam-btn` keeps `#1a1a1a`, `.lit` `#111`.
const INK: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x1a, 0x1a);
const INK_LIT: egui::Color32 = egui::Color32::from_rgb(0x11, 0x11, 0x11);
/// A knob's body is black and its top face steel: the eight under the screens are dark cylinders
/// with a machined cap. The jog is the same material at a larger size — one wheel, one palette —
/// because the jog's only other distinction is its four LEDs, and a bright ring of its own
/// competed with them.
/// A knob is a black cylinder with a machined top: wall, edge, face, and a lighter centre.
/// Concentric and unmarked, in four dark discs, because the panel's job is the lights.
const KNOB_WALL: egui::Color32 = egui::Color32::from_rgb(0x0b, 0x0b, 0x0a);
const KNOB_METAL_EDGE: egui::Color32 = egui::Color32::from_rgb(0x2c, 0x2c, 0x2a);
const KNOB_METAL: egui::Color32 = egui::Color32::from_rgb(0x1d, 0x1d, 0x1c);
const KNOB_METAL_LIGHT: egui::Color32 = egui::Color32::from_rgb(0x25, 0x25, 0x23);

/// A table-space rect from the fork's percentages of the stage: decoration that
/// is not a control (no id) still cites the fork's selector and numbers.
fn deco(left: f32, top: f32, w: f32, h: f32) -> egui::Rect {
    egui::Rect::from_min_max(
        egui::pos2(left * mk3_layout::WIDTH / 100.0, top * mk3_layout::HEIGHT / 100.0),
        egui::pos2((left + w) * mk3_layout::WIDTH / 100.0, (top + h) * mk3_layout::HEIGHT / 100.0),
    )
}

/// The display bezel: the fork's `.mk3-display-box` (23.059%, 1.882%, 74.048%, 30.391%).
fn display_box() -> egui::Rect {
    deco(23.059, 1.882, 74.048, 30.391)
}

/// The strip's dot row: the fork's `.mk3-strip-dots` (4.546%, 63.243%, 29.743%, 0.217%).
fn strip_dots() -> egui::Rect {
    deco(4.546, 63.243, 29.743, 0.217)
}

/// The jog's four detent dots, the fork's `.mk3-jdot.jd1-4` at the strip row's size: LEDs,
/// painted by [`led_dot`] like the strip's segments.
fn jog_dots() -> [egui::Rect; 4] {
    // Around the wheel, not on it. The dots are the ring the wheel sits inside: their centres
    // clear the disc's rim, so all four read as lights beside the chrome. Sitting them on the
    // disc's own band — where a hand transcription put them, 1.27% below its centre and 3.2%
    // clear at the bottom against 0.8% at the top — reads as a wheel that is not lined up,
    // because half of each dot is hidden under the chrome.
    let jog = mk3_layout::control("jog").expect("the jog is in the table").rect;
    let c = jog.center();
    // The strip's own dot size, so the wheel's four lights and the ribbon's row are one family.
    let size = egui::vec2(0.5448 * mk3_layout::WIDTH / 100.0, 0.5984 * mk3_layout::HEIGHT / 100.0);
    // One radius, from the layout table: the served page reads the same share (`wheel.ring`).
    let r = (jog.width().min(jog.height()) / 2.0) * mk3_layout::JOG_DOTS_RING;
    [egui::vec2(0.0, -r), egui::vec2(-r, 0.0), egui::vec2(r, 0.0), egui::vec2(0.0, r)].map(|at| egui::Rect::from_center_size(c + at, size))
}

/// The logo's top-left: the fork's `.mk3-logo` (left 3.096%, top 35.746%,
/// 2.5cqw type). The ring reads as the fork's circled mark; the type is the
/// closest proportional face, not condensed.
fn logo() -> egui::Pos2 {
    egui::pos2(3.096 * mk3_layout::WIDTH / 100.0, 35.746 * mk3_layout::HEIGHT / 100.0)
}

/// The left half of the screens' texture: `screen_left` shows the left display.
fn left_uv() -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(0.5, 1.0))
}

/// The right half: `screen_right` shows the right display.
fn right_uv() -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(0.5, 0.0), egui::pos2(1.0, 1.0))
}

/// Upload the frame's screens to the cached texture when the change count moved, and
/// report whether a texture was (re)built: the tests pin the caching, so a frame with
/// an unchanged count never re-uploads the 1 MB image.
pub(crate) fn refresh_screens(host: &mut Host, ctx: &egui::Context) -> bool {
    let Some((count, frame)) = host.last.as_ref().and_then(|out| out.screens.as_ref()) else {
        return false;
    };
    if host.screens.as_ref().is_some_and(|(n, _)| n == count) {
        return false;
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([SCREEN_W, SCREEN_H], &frame.clone().into_pixels().concat());
    match &mut host.screens {
        Some((n, tex)) => {
            tex.set(image, egui::TextureOptions::NEAREST);
            *n = *count;
        }
        None => {
            host.screens = Some((*count, ctx.load_texture("mk3-screens", image, egui::TextureOptions::NEAREST)));
        }
    }
    true
}

/// Table coordinates of a pointer over the drawn surface: the surface rect's offset,
/// unscaled. The core hit-tests in table space, so the painter maps back into it.
pub(crate) fn table_point(rect: egui::Rect, scale: f32, p: egui::Pos2) -> egui::Pos2 {
    egui::pos2((p.x - rect.min.x) / scale, (p.y - rect.min.y) / scale)
}

/// The docked surface's scale for the space on offer: width and height both bind
/// it, so a window shorter than the surface's aspect shrinks the whole surface
/// instead of pushing the lower controls off-screen. The painter draws
/// top-aligned inside its column; what is left over letterboxes below.
pub(crate) fn docked_scale(avail: egui::Vec2, surface: egui::Vec2) -> f32 {
    (avail.x / surface.x).min(avail.y / surface.y)
}

/// The most of the window's width the docked surface may claim before the rest letterboxes
/// beside it: a narrow window keeps a body to work in.
const DOCKED_MAX_FRACTION: f32 = 0.45;
/// The narrowest and widest the user may drag the docked panel: narrower than this the
/// surface is a legend nobody can hit, wider and the arrangement has no room left.
const DOCKED_MIN_WIDTH: f32 = 320.0;
const DOCKED_MAX_WIDTH: f32 = 900.0;

/// The width the docked panel must ask for: the surface's width at the window's full
/// height, capped to [`DOCKED_MAX_FRACTION`] of the width on offer so a narrow window keeps a
/// This is the mirror of the height a bottom dock would ask for, and it fits this app better:
/// the window is wider than it is tall, and the stage's 1518 x 1382 is close to square, so a
/// right column can spend the height a bottom strip would waste on width the surface cannot
/// use. The caller declares the result to the panel (`exact_size`), never the reverse.
///
/// This exists because a side panel with no declared size takes egui's default for its side —
/// 200 px — and [`docked_scale`], which faithfully fits the surface to the space on offer,
/// dutifully draws a 200 px surface nobody can play. The bottom edge has the same failure with
/// a nastier default (the interact size, about 18 px), which is the sliver the first dock
/// shipped; the edge only changes the size of the mistake, not its shape. The width has to
/// reach the panel, and only this function knows the surface's aspect.
pub(crate) fn docked_width(avail: egui::Vec2, portrait: bool) -> f32 {
    let surface = crate::onscreen_mk3::surface_size(portrait);
    (avail.y * surface.x / surface.y).min(avail.x * DOCKED_MAX_FRACTION)
}
/// The docked panel itself: the one construction the app and its regression test share,
/// so the test pins the app's own call instead of a copy of it.
///
/// `width` is the width the user dragged the edge to, or the one the window implied when
/// the dock first opened: the panel is theirs from then on.
pub(crate) fn docked_panel(width: f32) -> egui::Panel {
    egui::Panel::right("mk3_panel").resizable(true).default_size(width).size_range(egui::Rangef::new(DOCKED_MIN_WIDTH, DOCKED_MAX_WIDTH))
}
/// One step of the down/move/up triple the core expects, from the pointer button's own
/// held-state.
///
/// The gesture APIs cannot answer this: `drag_started` only fires once the pointer has
/// moved, so a click — press and release in place, which is how every pad is tapped —
/// reported nothing and the on-screen MK3 ignored the mouse entirely. The held-state
/// turns true on the press frame and false on the release frame whatever the travel.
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

/// Channel-wise linear mix of two colours: the fork mixes LED into the base cap
/// with `color-mix`, which is perceptual; a straight lerp reads the same on a
/// 1 px cap, and the LED side always comes from [`mk3_lights`].
fn mix(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let m = |x: u8, y: u8| (x as f32 * (1.0 - t) + y as f32 * t).round().clamp(0.0, 255.0) as u8;
    egui::Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// A button or pad cap: drop shadow, base, inset top highlight — the fork's
/// `.jam-btn` material (1 px corners, 2 px drop shadow, inset top highlight).
/// Unlit the base is the cap's dark end; lit the LED owns the base (mixed from
/// the cap, as the fork's `.lit` does) with a glow behind it.
fn paint_cap(painter: &egui::Painter, r: egui::Rect, silicon: bool, lit: Option<egui::Color32>, scale: f32) -> egui::Color32 {
    let rounding = 1.6 * scale;
    // The drop shadow first: 2 px down, half black (egui blurs nothing).
    painter.rect_filled(r.translate(egui::vec2(0.0, 2.0 * scale)), rounding, egui::Color32::from_black_alpha(110));
    // Two materials, two ways of taking the light, and only one of them reads a *level*.
    //
    // A silicon button is dark rubber lit through its legend: dim light barely lifts it (a grey cap
    // with white silkscreen is unreadable), while a full LED lights the print outright. Its LED is
    // a brightness, so `luminance` is the level.
    //
    // A pad or group cap is the light itself. Its LED is a *colour*, and the frame has already
    // dimmed a dim one (the shade is in the byte), so there is no level to find here — the colour is
    // the cap. Mixing it into the cap's own grey at a fixed share is what made every colour cap a
    // muted approximation of itself, an MK3 group button browner than the Jam's beside it and
    // browner than its own bar in the arranger.
    let level = lit.map_or(0.0, luminance);
    let base = match (lit, silicon) {
        (Some(led), true) => mix(SILICON_BASE, led, 0.20 * level),
        (Some(led), false) => led,
        (None, _) => {
            if silicon {
                SILICON_BASE
            } else {
                RGB_BASE
            }
        }
    };
    if let Some(led) = lit {
        // The LED's glow behind the cap: the fork's `0 0 3px` lit shadow.
        painter.rect_filled(r.expand(2.0 * scale), rounding + 2.0 * scale, led.gamma_multiply(0.30));
    }
    painter.rect_filled(r, rounding, base);
    // The fork's `inset 0 1px` is a *pixel* of light along the top edge: enough to say the cap is
    // raised, not enough to be a band. Drawn as a fraction of the cap's height it became 14% of a
    // tall cap and read as a second element sitting on the button.
    let lip = (1.6 * scale).max(r.height() * 0.02).min(2.5 * scale);
    let hi = egui::Rect::from_min_max(r.min, egui::pos2(r.max.x, r.min.y + lip));
    painter.rect_filled(hi, rounding, egui::Color32::from_white_alpha(if lit.is_some() { 76 } else { 24 }));
    base
}
/// Whether the keyboard's SHIFT should hold the controller's, on either panel.
///
/// Only while the pointer is over that panel: the app uses SHIFT for its own gestures all over the
/// window (fine dragging, free-draw, snap), and forwarding it from anywhere would light the
/// controller's SHIFT — and change every script's meaning — for gestures that have nothing to do
/// with the controller. Only while the window has focus, too: a modifier that sticks because focus
/// left mid-hold would hang every SHIFT+ press after it.
pub(crate) fn key_shift(hovered: bool, focused: bool, shift: bool) -> bool {
    hovered && focused && shift
}

/// One LED in a row: the strip's segments above the ribbon and the wheel's four detent dots.
/// One function for both, so the two rows cannot drift apart in appearance, and the unlit
/// state is the moulding a dot sits in rather than a hole. `led` is the RGB the frame lights
/// it with, or [`None`] for off.
///
/// A lit dot carries a glow, as the caps do. The scripts light the wheel's dots at the LED's
/// **dim** shade, which is a third of white: on a 2 px dot against the wheel's black disc that
/// is a grey smudge, and grey smudges read as moulding rather than as light. The glow is what
/// makes the difference — it is the only cue that survives at panel size, because the dot
/// itself is barely more than a pixel.
///
/// The glow is sized in device pixels, not in the dot's own radius: light bleed is a
/// scale-drawing artifact, and a glow proportional to the dot closes the gap between
/// neighbouring dots at the panel's narrowest width, where 25 of them share one strip.
fn led_dot(painter: &egui::Painter, c: egui::Pos2, radius: f32, led: Option<[u8; 3]>, scale: f32) {
    match led {
        Some([r, g, b]) => {
            let ink = egui::Color32::from_rgb(r, g, b);
            painter.circle_filled(c, radius + 1.2 * scale, ink.gamma_multiply(0.28));
            painter.circle_filled(c, radius, ink);
        }
        None => {
            painter.circle_filled(c, radius, STRIP_DOT_OFF);
        }
    }
}

/// A knob, and the jog with it: one material, drawn once. The eight under the screens are
/// small black cylinders and the wheel is a large one — same wall, edge, face and centre, so
/// nothing on the panel reads as a brighter kind of object than the lights beside it.
///
/// The Jam's wheel draws with this too: its encoder is the same control, one size up, and the two
/// panels sit in one window, so a second chrome version on the Jam read as a different device.
pub(crate) fn paint_knob(painter: &egui::Painter, r: egui::Rect, scale: f32) {
    let c = r.center();
    let radius = r.width().min(r.height()) / 2.0;
    // Black, concentric, and unmarked. An encoder is endless — it has no twelve o'clock to show, so
    // a tick is information the control cannot have; and the discs are all centred on the same
    // point, because a face that is pushed up reads as a knob sitting crooked in its slot.
    painter.circle_filled(c + egui::vec2(0.0, 1.0 * scale), (radius * 0.97).max(0.0), egui::Color32::from_black_alpha(90));
    painter.circle_filled(c, radius, KNOB_WALL);
    let face = (radius * 0.86).max(0.0);
    painter.circle_filled(c, face, KNOB_METAL_EDGE);
    painter.circle_filled(c, face * 0.86, KNOB_METAL);
    painter.circle_filled(c, face * 0.58, KNOB_METAL_LIGHT);
}

/// How long the light's glow persists behind it, in seconds. The trail is speed × this, so the
/// streak's *length* is the speed made visible: a nudge leaves a stub, a flick a long arc. A fixed
/// length was the earlier mistake — it made every turn look equally fast, which is the one thing
/// the streak is there to say.
const TURN_PERSISTENCE: f32 = 0.085;
/// The shortest and longest trail, in degrees: below the first a slow light looks like a plain dot,
/// above the second a fast one wraps round so far that the trail's head and tail meet.
pub(crate) const TURN_TRAIL_MIN: f32 = 16.0;
pub(crate) const TURN_TRAIL_MAX: f32 = 130.0;
/// Dots per degree of trail, so the streak stays continuous at every length instead of being
/// beads when short and a solid bar when long.
const TURN_DOTS_PER_DEGREE: f32 = 0.18;
const TURN_DOTS_MIN: usize = 8;
const TURN_DOTS_MAX: usize = 26;

/// The trail's length in degrees for a light moving at `speed` deg/s: the glow's persistence. This
/// is what makes a flick and a nudge tell themselves apart at a glance.
pub(crate) fn turn_trail(speed: f32) -> f32 {
    (speed.abs() * TURN_PERSISTENCE).clamp(TURN_TRAIL_MIN, TURN_TRAIL_MAX)
}

/// A knob being turned: a light travelling round its rim, in the direction the knob turns.
///
/// This is the only affordance an endless encoder can honestly offer. It is not a marker: the
/// light never comes to rest anywhere, so there is nothing to read as a position — only as
/// motion, which is all the control has to report.
///
/// The light orbits; it does not blink. A ring of fixed dots whose *brightness* moves was the
/// first attempt and it failed on the bench: the eye tracks position, not luminance, so five
/// stationary dots winking on and off read as flicker. A second attempt ran the light on the clock,
/// which failed the other way: one speed for every gesture, so a one-detent nudge spun as fast as a
/// flick. The angle now comes from the core, which measures the hand (see `moved`), and this
/// function only draws it.
///
/// Clockwise takes the right rim *down* and the left rim *up*, as a wheel does: in this
/// convention (0° at twelve, growing clockwise) that is an increasing angle.
pub(crate) fn paint_turn(
    painter: &egui::Painter,
    r: egui::Rect,
    dir: i8,
    speed: f32,
    age: std::time::Duration,
    phase: f32,
    rim: f32,
    scale: f32,
) {
    if age > crate::onscreen_mk3::TURN_SHOW {
        return;
    }
    let fade = 1.0 - (age.as_secs_f32() / crate::onscreen_mk3::TURN_SHOW.as_secs_f32()).clamp(0.0, 1.0);
    let c = r.center();
    // On the control's own rim, inside its silhouette: outside it the light floated in the gap
    // between knobs and read as debris beside the control instead of as light from it. `rim` is
    // where that rim is for this control — the wheel's four direction LEDs own the outer ring, so
    // the wheel's turn light runs inside them rather than through them.
    let radius = (r.width().min(r.height()) / 2.0) * rim;
    let dot = (radius * 0.15).max(1.0 * scale);
    let ink = egui::Color32::from_rgb(0xd9, 0xd9, 0xd3);
    let at = |angle: f32| {
        let a = angle.to_radians();
        egui::pos2(c.x + a.sin() * radius, c.y - a.cos() * radius)
    };
    let head = phase;
    // The head first, with the glow a light needs to look lit, then the trail behind it: each dot
    // a little dimmer, so the streak has a direction you can read without watching it move.
    painter.circle_filled(at(head), dot * 2.4, ink.gamma_multiply(0.18 * fade));
    painter.circle_filled(at(head), dot, ink.gamma_multiply(fade));
    // The trail's length is the speed made visible, and it keeps as many dots as it needs.
    let trail = turn_trail(speed);
    let dots = ((trail * TURN_DOTS_PER_DEGREE).round() as usize).clamp(TURN_DOTS_MIN, TURN_DOTS_MAX);
    for k in 1..=dots {
        let behind = k as f32 / dots as f32;
        let lit = (1.0 - behind).powf(1.2) * fade;
        if lit > 0.03 {
            painter.circle_filled(at(head - dir as f32 * trail * behind), dot * 0.85, ink.gamma_multiply(lit));
        }
    }
}

/// How light a cap is, 0 to 1, in the coefficients that match what the eye reads: the ink on it is
/// chosen by this, so a cap that lights up keeps legible text.
fn luminance(c: egui::Color32) -> f32 {
    (0.299 * f32::from(c.r()) + 0.587 * f32::from(c.g()) + 0.114 * f32::from(c.b())) / 255.0
}

/// A label's size, shrunk until the word fits its cap.
///
/// The hardware prints `DUPLICATE` and `NOTE REPEAT` whole in a smaller face; the fork shortened
/// them to `Dupl` and let the rest run over the cap's edges. Estimating the advance instead of
/// measuring keeps this free — the panel draws ninety labels a frame — and a bold uppercase face
/// is close enough to a fixed 0.56 em that a 0.92 fill never clips.
fn fitted(size: f32, text: &str, width: f32) -> f32 {
    let advance = text.chars().count() as f32 * 0.56 * size;
    if advance <= width * 0.92 { size } else { (size * width * 0.92 / advance).max(5.0) }
}

impl Host {
    /// Draw the whole surface scaled into the available rect, and forward pointer
    /// position to [`Panel`](crate::onscreen_mk3::Panel)'s methods. Closed, or with no
    /// frame yet, nothing is drawn.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if !self.open || self.last.is_none() {
            // A panel that closes while the keyboard holds SHIFT must let it go, or every SHIFT+ press
            // after reopening would read as held.
            if self.key_shift {
                self.key_shift = false;
                self.panel.set_shift(false);
            }
            return;
        }
        refresh_screens(self, ui.ctx());
        let now = Instant::now();
        // The presented surface: landscape it is the table itself, portrait the whole
        // surface turned, so the window's aspect follows the toggle. One transform for
        // the painter and the hit test, never a second layout.
        let portrait = self.portrait;
        let surface = crate::onscreen_mk3::surface_size(portrait);
        // Both dimensions bind the scale (see `docked_scale`): a short window fits
        // by height and letterboxes below, instead of losing the lower controls.
        // The picture keeps the surface's shape and is centred in what it is given: a window whose shape
        // is not the panel's cannot be filled by a picture that is not distorted, so the leftover is
        // bezel — the panel's own moulding — on both sides, not a dead strip on the right.
        let offered = ui.available_rect_before_wrap();
        let scale = docked_scale(offered.size(), surface);
        let rect = crate::onscreen_jam_paint::centred(offered, scale, surface);
        // The widget is the picture, so what egui latches a press to is what the user sees.
        let resp = ui.allocate_rect(rect, egui::Sense::click_and_drag());
        self.drawn = Some((rect, scale));
        // In its own window the panel sizes itself, from a drag in the moulding band: the window
        // manager is told nothing and asked nothing, so the shape cannot be broken and no drag races
        // a correction. Docked, there is no window of its own to resize — the dock column decides.
        if self.own_window {
            // The corner patch is the one place a drag resizes the window; a control under it keeps its
            // own press.
            let under = ui
                .input(|i| i.pointer.latest_pos())
                .filter(|p| rect.contains(*p))
                .and_then(|p| crate::mk3_layout::at(crate::onscreen_mk3::to_landscape(table_point(rect, scale, p), portrait)))
                .is_some();
            let _ = crate::jam_window::grip_resize(ui, rect, scale, surface.x / surface.y, under);
        }
        crate::jam_window::trace_geometry("mk3", ui.ctx(), offered, rect, scale);
        let trace = true;
        // Touch contacts, each with its own identity: egui reports a `Touch` event per
        // finger *in addition to* the pointer the first touch drives, so while any
        // touch is live the pointer path below would double-report it — it stays out
        // of the way until every touch lifts.
        let contacts: Vec<(egui::TouchId, egui::TouchPhase, egui::Pos2, Option<f32>)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match *e {
                    egui::Event::Touch { id, phase, pos, force, .. } => Some((id, phase, pos, force)),
                    _ => None,
                })
                .collect()
        });
        if !contacts.is_empty() || !self.touches.is_empty() {
            self.forward_touches(rect, scale, portrait, &contacts);
        // Pointer contact, in table coordinates: press, drag and release pair exactly
        // as the core's down/move/up do, so a click is a down then an up.
        } else {
            // The button's held-state, not egui's drag gesture: a tap does not move, so
            // `drag_started` never fired for it and every click was swallowed.
            // egui's widget state decides the press, with the pointer's own position as the fallback:
            // a press on the surface is the panel's whatever the widget latching did with it. A
            // shape's edge is its hit box's edge — a click on the left or the bottom of a control is a
            // click on that control, even when `hovered`/`is_pointer_button_down_on` are empty for a
            // press the pointer plainly made.
            let over = ui.input(|i| i.pointer.latest_pos()).filter(|p| rect.contains(*p));
            let held = resp.is_pointer_button_down_on() || (over.is_some() && ui.input(|i| i.pointer.primary_down()));
            let at = resp.interact_pointer_pos().or_else(|| resp.hover_pos()).or(over);
            match contact_step(held, self.pointer_down) {
                Contact::Down => {
                    if let Some(p) = at {
                        let table = crate::onscreen_mk3::to_landscape(table_point(rect, scale, p), portrait);
                        if trace {
                            let found = crate::mk3_layout::at(table).map(|c| c.id).unwrap_or("nothing");
                            crate::jam_window::trace_press("mk3", p, table, found);
                        }
                        self.panel.pointer_down(0, table, None);
                    }
                    self.pointer_down = true;
                }
                Contact::Move => {
                    if let Some(p) = at {
                        self.panel.pointer_move(0, crate::onscreen_mk3::to_landscape(table_point(rect, scale, p), portrait));
                    }
                }
                Contact::Release => {
                    self.panel.pointer_up(0);
                    self.pointer_down = false;
                }
                Contact::None => {}
            }
        }
        // The keyboard's SHIFT is the controller's while the pointer is over this panel — the one way
        // to reach SHIFT+knob, SHIFT+drag or SHIFT+strip with a mouse.
        let shift = key_shift(resp.hovered(), ui.input(|i| i.focused), ui.input(|i| i.modifiers.shift));
        if shift != self.key_shift {
            self.key_shift = shift;
            self.panel.set_shift(shift);
        }
        // A wheel tick over the surface is the jog's own event.
        if resp.hovered() {
            let ticks = ui.input(|i| i.smooth_scroll_delta.y);
            if ticks != 0.0 {
                self.panel.wheel(ticks.signum() as i32);
            }
        }
        // Paint, back-to-front like the table: the surface, the bezel, the dots,
        // the logo, the controls (screens take their texture halves, pads last).
        // The bezel first, across the whole space on offer: the leftover either side of a non-ratio
        // window is the panel's own moulding continuing, not a hole in the drawing.
        ui.painter_at(offered).rect_filled(offered, 0.0, SURFACE);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, SURFACE);
        let place = |t: egui::Rect| {
            let s = crate::onscreen_mk3::to_surface(t, portrait);
            egui::Rect::from_min_size(
                rect.min + egui::vec2(s.min.x * scale, s.min.y * scale),
                egui::vec2(s.width() * scale, s.height() * scale),
            )
        };
        // The display bezel behind the screens.
        painter.rect_filled(place(display_box()), 4.8 * scale, DISPLAY_BOX);
        // The wordmark where the hardware prints its own: DECKARD, in the app's logo face, so the
        // panel says whose controller it is drawing. (The ring was the fork's; the logo is not
        // circled, and there is no NI mark on this panel.)
        {
            let at = place(egui::Rect::from_min_size(logo(), egui::Vec2::ZERO));
            crate::layout::deckard_logo_scaled(&painter, at.min + egui::vec2(0.0, 14.4 * scale), 2.2 * scale);
        }
        let tex = self.screens.as_ref().map(|(_, t)| t.id());
        let leds = &self.last.as_ref().expect("last is Some: checked above").leds;
        // Resolved once per frame: the family exists only after the app's fonts are
        // installed, and asking per control would rebuild the family list 60 times.
        // The dot row above the strip is the strip's LED row — `LED_TS_01`..`LED_TS_NN`, the
        // lights that show where the ribbon is being touched, each in its own palette colour. It
        // was decoration at a fixed 21 dots, which is both the wrong count and the wrong idea;
        // and it sat at the fork's offset rather than over the strip it belongs to.
        if let Some(strip) = mk3_layout::control("strip") {
            let strip = place(strip.rect);
            let row = place(strip_dots());
            let n = crate::mk3_lights::STRIP_SEGMENTS;
            let pitch = strip.width() / n as f32;
            let radius = (pitch * 0.20).max(1.0 * scale);
            for i in 0..n {
                let c = egui::pos2(strip.min.x + pitch * (i as f32 + 0.5), row.center().y);
                // A lit segment is its palette colour; unlit it is still a dot — the moulding it
                // sits in, not nothing.
                led_dot(&painter, c, radius, crate::mk3_lights::strip_segment(leds, i, now), scale);
            }
        }
        let label_family = crate::layout::mk3_family(ui.ctx());
        for control in mk3_layout::controls() {
            let r = place(control.rect);
            let lit = mk3_lights::color(leds, control.id, now).map(|[r, g, b]| egui::Color32::from_rgb(r, g, b));
            match control.kind {
                Kind::Screen => match tex {
                    Some(id) => {
                        painter.image(id, r, if control.id == "screen_left" { left_uv() } else { right_uv() }, egui::Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(r, 0.0, SCREEN_OFF);
                    }
                },
                // The pads' legends are the hardware's print, not the software's page: a number and
                // what the pad does, small in the cap's top-left corner as NI sets them.
                Kind::Pad => {
                    paint_cap(&painter, r, false, lit, scale);
                    if !control.label.is_empty() {
                        let font = egui::FontId::new(fitted(r.height() * 0.095, control.label, r.width()), label_family.clone());
                        let at = egui::vec2(r.min.x + r.width() * 0.05, r.min.y + r.height() * 0.06).to_pos2();
                        painter.text(at, egui::Align2::LEFT_TOP, control.label, font, INK);
                    }
                }
                Kind::Button => {
                    let cap = mk3_layout::cap(control.id);
                    if cap == mk3_layout::Cap::Bare {
                        // The wheel's press is a touch target on the jog: the disc under it is
                        // the wheel itself, so there is nothing to paint (nor any label to ink).
                        continue;
                    }
                    let base = paint_cap(&painter, r, cap == mk3_layout::Cap::Silicon, lit, scale);
                    if !control.label.is_empty() {
                        // Bold Roboto at the print's weight: the fork's 600-weight
                        // condensed face is not in the tree, and egui's default is thin.
                        // One size for every cap, shrunk per word to fit: the wheel's arrows were
                        // the only single glyphs and they are the ring's now, so a lone letter is
                        // set exactly as the reference sets it — the group caps' A.
                        let size = fitted(crate::mk3_layout::LABEL_SIZE * scale, &control.label.to_uppercase(), r.width());
                        let font = egui::FontId::new(size, label_family.clone());
                        // A dark button's legend is backlit: dim grey with nothing behind it, and
                        // the LED's own colour when the button is lit — the print carries the state,
                        // the rubber does not. (A pad is the other way round: its cap is the light,
                        // so its print stays dark silkscreen and follows the cap's luminance.)
                        let ink = match cap {
                            // A backlit legend: `SILK_DIM` with nothing behind it, brighter as the
                            // LED rises. The level is read from the frame, not from the colour —
                            // a dim white LED is *darker* than the silkscreen, so mixing toward the
                            // colour would darken the very buttons that are lit.
                            mk3_layout::Cap::Silicon => {
                                let at = crate::mk3_lights::level(leds, control.id, now).unwrap_or(0.0);
                                // Curved, so the three levels sit where the eye expects them: a
                                // linear mix puts backlight and dim within a shade of each other.
                                if at > 0.0 { mix(SILK_DIM, egui::Color32::WHITE, at.sqrt()) } else { SILK_DIM }
                            }
                            _ if luminance(base) > 0.55 => INK,
                            _ => INK_LIGHT,
                        };
                        // NI sets a cap's print at its top-left corner, inset a hair, not centred:
                        // the reference panel shows CHANNEL over MIDI against the cap's left edge.
                        let inset = egui::vec2(r.width() * 0.055, r.height() * 0.10);
                        let mut corner = r.min + inset;
                        // NI prints a small glyph to the left of the transport's words — the play
                        // triangle, the record dot, the stop square — a step down in size and ahead
                        // of the label, so the word keeps the size the rest of the caps use.
                        if let Some(g) = crate::mk3_layout::glyph(control.id) {
                            let mark = egui::FontId::new(font.size * 0.72, label_family.clone());
                            painter.text(corner, egui::Align2::LEFT_TOP, g, mark.clone(), ink);
                            // A geometric mark is about an em wide, not the 0.56 em `fitted` assumes for
                            // letters, so it gets its own advance and a hair of air: the word starts
                            // clear of it rather than on top of it.
                            corner.x += mark.size * 1.25;
                        }
                        if control.sub.is_empty() {
                            painter.text(corner, egui::Align2::LEFT_TOP, control.label.to_uppercase(), font.clone(), ink);
                        } else {
                            // The second line is the shifted function, a step down in size and dimmer,
                            // set under the first: two corners, so a short cap only tightens them.
                            let small = egui::FontId::new(font.size * 0.62, label_family.clone());
                            painter.text(corner, egui::Align2::LEFT_TOP, control.label.to_uppercase(), font.clone(), ink);
                            painter.text(
                                egui::pos2(corner.x, corner.y + font.size * 0.92),
                                egui::Align2::LEFT_TOP,
                                control.sub.to_uppercase(),
                                small,
                                ink.gamma_multiply(0.72),
                            );
                        }
                    }
                }
                // No LED names a knob, so the frame says nothing about it. What it can show is the
                // gesture: an endless encoder has no position, but it does have a turn.
                // A knob and the wheel report the same thing — a turn — so they show it the same
                // way: the material, then the light the core says is travelling on its rim.
                Kind::Knob | Kind::Jog => {
                    paint_knob(&painter, r, scale);
                    if let Some(turn) = self.panel.turning_of(control.id) {
                        let rim = if control.kind == Kind::Jog { 0.76 } else { 0.90 };
                        paint_turn(&painter, r, turn.dir, turn.speed, now.saturating_duration_since(turn.at), turn.phase, rim, scale);
                    }
                }
                Kind::Strip => {
                    // A machined slot, as the hardware has one: the bar, a recess set into it with
                    // its top edge in shadow and its bottom edge catching the light, and the two end
                    // caps that close it. The fork drew a flat bar and put a pill at each end, which
                    // read as two objects inside one rather than as a slot.
                    let radius = 3.2 * scale;
                    painter.rect_filled(r, radius, STRIP_BAR);
                    let recess = egui::Rect::from_min_max(
                        egui::pos2(r.min.x + r.width() * 0.022, r.min.y + r.height() * 0.22),
                        egui::pos2(r.max.x - r.width() * 0.022, r.max.y - r.height() * 0.14),
                    );
                    painter.rect_filled(recess, 2.0 * scale, STRIP_RECESS);
                    // Cut, not painted: the recess's top edge is darker and its bottom edge lighter,
                    // which is all the depth a flat slot needs.
                    painter.line_segment([recess.left_top(), recess.right_top()], egui::Stroke::new(1.0 * scale, STRIP_EDGE_DARK));
                    painter.line_segment(
                        [egui::pos2(recess.min.x, recess.max.y), egui::pos2(recess.max.x, recess.max.y)],
                        egui::Stroke::new(1.0 * scale, STRIP_EDGE_LIGHT),
                    );
                    // The end caps that close the slot, squared off into the recess with a cut
                    // between them and it: at the bar's own colour they were invisible, and the
                    // reference's strip is unmistakably a channel with two ends.
                    let cap = r.width() * 0.026;
                    for (side, inward) in [(r.min.x, 1.0), (r.max.x - cap, -1.0)] {
                        painter.rect_filled(
                            egui::Rect::from_min_size(egui::pos2(side, r.min.y + r.height() * 0.08), egui::vec2(cap, r.height() * 0.84)),
                            1.6 * scale,
                            STRIP_CAP,
                        );
                        // The cut where the cap meets the recess.
                        let edge = if inward > 0.0 { side + cap } else { side };
                        painter.line_segment(
                            [egui::pos2(edge, r.min.y + r.height() * 0.12), egui::pos2(edge, r.max.y - r.height() * 0.12)],
                            egui::Stroke::new(1.0 * scale, STRIP_EDGE_DARK),
                        );
                    }
                    // The bar's own top edge catches the light, above the recess's shadow.
                    painter.line_segment(
                        [egui::pos2(r.min.x + radius, r.min.y + 0.5), egui::pos2(r.max.x - radius, r.min.y + 0.5)],
                        egui::Stroke::new(1.0 * scale, STRIP_EDGE_LIGHT),
                    );
                }
            }
        }
        // The jog's four dots, and they are LEDs, not decoration: `LED_WHEEL_BUTTON_UP/DOWN/LEFT/
        // RIGHT` light to say the wheel can be pushed that way. Painted through the same
        // `led_dot` the strip's row uses, so the two families cannot drift apart in size or in
        // their unlit colour. After the controls, because the wheel's black disc is what they
        // sit on.
        for (dot, id) in jog_dots().into_iter().zip(["BUTTON_WHEEL_UP", "BUTTON_WHEEL_LEFT", "BUTTON_WHEEL_RIGHT", "BUTTON_WHEEL_DOWN"]) {
            let dot = place(dot);
            led_dot(&painter, dot.center(), dot.height().max(1.5 * scale) * 0.5, mk3_lights::color(leds, id, now), scale);
        }
        // Last, so nothing paints over it: the corner mark sits on the finished housing.
        let lowest =
            crate::mk3_layout::controls().iter().fold(egui::Vec2::ZERO, |at, c| egui::vec2(at.x.max(c.rect.max.x), at.y.max(c.rect.max.y)));
        let moulding = crate::onscreen_jam_paint::bottom_moulding(rect, scale, surface.y - lowest.y);
        crate::onscreen_jam_paint::paint_grip(
            &ui.painter_at(rect),
            rect,
            scale,
            ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| crate::jam_window::grip_patch(rect, scale).contains(p)),
            moulding,
        );
    }
}

#[cfg(test)]
mod jog_dot_tests {
    use eframe::egui;

    /// The four detent dots are one ring around the jog: equally far from its centre, on both
    /// axes, and the same distance apart top-to-bottom as side-to-side.
    ///
    /// They were transcribed by hand and sat 1.27% below the jog's centre with a 3.2% gap at the
    /// bottom against 0.8% at the top — which reads as a jog that is not lined up, because the
    /// dots around it are not.
    /// The wheel's four lights and the strip's row are one family: the dots are the same size, so
    /// the wheel's markers read as LEDs rather than as a second kind of ornament.
    #[test]
    fn the_jog_s_dots_are_the_strip_s_size() {
        let strip = crate::mk3_layout::control("strip").expect("the strip").rect;
        let pitch = strip.width() / crate::mk3_lights::STRIP_SEGMENTS as f32;
        let strip_dot = pitch * 0.20 * 2.0;
        for dot in super::jog_dots() {
            assert!((dot.width() - strip_dot).abs() < 0.6, "{} against the strip's {strip_dot}", dot.width());
            assert!((dot.height() - strip_dot).abs() < 0.6, "{} against the strip's {strip_dot}", dot.height());
        }
    }

    #[test]
    fn the_jog_s_dots_sit_on_its_ring() {
        let jog = crate::mk3_layout::control("jog").expect("the jog").rect;
        let c = jog.center();
        let dots = super::jog_dots();
        let offsets: Vec<egui::Vec2> = dots.iter().map(|d| d.center() - c).collect();

        // One radius, all four.
        let r = offsets[0].length();
        for at in &offsets {
            assert!((at.length() - r).abs() < 0.5, "{at:?} is not on the ring of radius {r}");
        }
        // Two on each axis, opposite each other, so the cross is centred.
        assert!(offsets[0].x.abs() < 0.5 && offsets[0].y < 0.0, "one dot is due north");
        assert!((offsets[1] + offsets[2]).length() < 1.0, "the side dots are opposite each other");
        assert!((offsets[0] + offsets[3]).length() < 1.0, "the top and bottom dots are opposite each other");
        assert!((offsets[1].y - offsets[2].y).abs() < 0.5, "the side dots share a line");
        // And they clear the disc rather than sitting on it: the wheel's face is the jog's own
        // radius, so a centre inside it puts half of each dot under the chrome — which is what
        // 'the dots are under the encoder' looks like.
        let radius = jog.width().min(jog.height()) / 2.0;
        assert!(r > radius, "{r} is inside the disc of {radius}");
        let clear = r - radius - dots[0].height() / 2.0;
        assert!(clear > 1.0, "the dots are {clear} clear of the rim");
    }
}
