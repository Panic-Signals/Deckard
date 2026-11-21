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
/// An unlit dot in the strip's LED row: the moulding, visible as a dot but carrying no light.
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
/// The encoder ring and face: the fork's `.encoder` border and radial stops.
/// The jog: a chrome ring around a dark cap, its face lit from the top.
/// The jog's housing: the dark ring the chrome sits in, and the ground the detent dots read on.
const JOG_HOUSING: egui::Color32 = egui::Color32::from_rgb(0x17, 0x17, 0x16);
const ENCODER_RING: egui::Color32 = egui::Color32::from_rgb(0x9c, 0x9c, 0x99);
const ENCODER_EDGE: egui::Color32 = egui::Color32::from_rgb(0x62, 0x62, 0x5f);
const ENCODER_MID: egui::Color32 = egui::Color32::from_rgb(0x15, 0x15, 0x14);
const ENCODER_TOP: egui::Color32 = egui::Color32::from_rgb(0x1d, 0x1d, 0x1c);
const ENCODER_TICK: egui::Color32 = egui::Color32::from_rgb(0xb4, 0xb4, 0xb2);
/// A knob's body is black and its top face steel: the eight under the screens are dark cylinders
/// with a machined cap, not the jog's all-chrome wheel.
/// A knob's ring is dark grey, not polished chrome: eight bright rings across the panel read as a
/// row of lights, and the LED is what is supposed to show there.
/// A knob is a black cylinder with a machined top: wall, edge, face, and the light catching the
/// face's upper half. The hardware's eight are the brightest small objects on the panel.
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

/// The jog's four detent dots: the fork's `.mk3-jdot.jd1-4`, each 0.198% x 0.217%.
fn jog_dots() -> [egui::Rect; 4] {
    // On the ring, at its four compass points — not four hand-placed corners around it. The
    // transcription put their mid 1.27% below the jog's centre and 0.39% right of it, with the
    // bottom dot 3.2% clear of the ring and the top 0.8%: four dots that read as misaligned
    // because they were.
    let jog = mk3_layout::control("jog").expect("the jog is in the table").rect;
    let c = jog.center();
    let r = (jog.width().min(jog.height()) / 2.0) * 0.92;
    // The strip's own dot size, so the wheel's four lights and the ribbon's row are one family.
    let size = egui::vec2(0.5448 * mk3_layout::WIDTH / 100.0, 0.5984 * mk3_layout::HEIGHT / 100.0);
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
    // Two materials, two ways of taking the light, and in both the *level* decides how far — a dim
    // LED is not a bright one in another colour.
    //
    // A silicon button is dark rubber: dim light barely lifts it (a grey cap with white silkscreen
    // is unreadable and reads as a different button), while a full LED owns the cap outright.
    // A pad is a translucent cap over an LED: unlit it is grey, lit it is cream, and at full it is
    // white — the three states the hardware shows.
    let level = lit.map_or(0.0, luminance);
    let base = match (lit, silicon) {
        // The button's body stays rubber. The light comes through its *legend*, not its cap, and a
        // lit one only bleeds a little around the print.
        (Some(led), true) => mix(SILICON_BASE, led, 0.20 * level),
        // A pad is the opposite: the whole cap is the light.
        (Some(led), false) => mix(RGB_BASE, led, 0.40 + 0.50 * level),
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

/// An encoder: drop shadow, dark ring, stepped face, tick at twelve o'clock —
/// the fork's `.encoder` (2 px `#505050` border, dark radial face, `#888` tick).
/// Knobs and the jog draw the same; the jog's four detent dots are decoration
/// drawn once around it, not part of the control.
fn paint_encoder(painter: &egui::Painter, r: egui::Rect, scale: f32) {
    let c = r.center();
    let radius = r.width().min(r.height()) / 2.0;
    // A shadow under the cap, not a crescent: the same radius drawn a hair lower shows up
    // as a black rim at the bottom and makes the ring read as if it were cut off, which is
    // exactly how "not vertically centred" looks.
    painter.circle_filled(c + egui::vec2(0.0, 1.0 * scale), (radius * 0.97).max(0.0), egui::Color32::from_black_alpha(90));
    // The fork's cap: a 2 px rim, then a radial face lit from the middle — centred, with no
    // vertical offset, so rim and face share one centre.
    // A dark housing around a chrome ring around a dark cap, as the reference draws the wheel —
    // and the housing is what the four detent dots sit on, which is why they are light.
    painter.circle_filled(c, radius, JOG_HOUSING);
    // The wheel: a bright turned-metal ring around a black grip, which is what the hardware shows
    // and what the dot row sits on.
    let chrome = radius * 0.84;
    painter.circle_filled(c, chrome, ENCODER_RING);
    painter.circle_filled(c, chrome * 0.93, ENCODER_EDGE);
    let face = (chrome * 0.80).max(0.0);
    painter.circle_filled(c, face, ENCODER_MID);
    painter.circle_filled(c - egui::vec2(0.0, face * 0.14), face * 0.82, ENCODER_TOP);
    // The fork's tick is a nub at the top of the cap (`.encoder::after`: top 2 px, 3 px
    // tall), not a needle floating above the centre.
    let w = (face * 0.10).max(1.0 * scale);
    let tall = (radius * 0.26).max(2.0 * scale);
    let top = c.y - radius + 2.0 * scale;
    painter.rect_filled(egui::Rect::from_min_size(egui::pos2(c.x - w / 2.0, top), egui::vec2(w, tall)), 1.0 * scale, ENCODER_TICK);
}

/// A knob: a black cylinder with a machined steel face and the same twelve o'clock tick, so the
/// travelled position reads the same as the jog's.
fn paint_knob(painter: &egui::Painter, r: egui::Rect, scale: f32) {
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

/// How long a knob keeps showing its turn after the last step: long enough to see, short enough that
/// the panel returns to plain black the moment you stop.
const TURN_SHOW: std::time::Duration = std::time::Duration::from_millis(320);
/// The dots in one turn's chase, and how far apart they sit on the rim.
const TURN_DOTS: usize = 5;
const TURN_SPREAD: f32 = 23.0;

/// A knob being turned: a short chase of dots on the side the gesture belongs to — down the left for
/// a downward drag, up the right for an upward one — fading out after the last step.
///
/// This is the only affordance an endless encoder can honestly offer. It is not a marker: the dots
/// are identical, they never come to rest anywhere, and there is nothing to read as a position.
fn paint_turn(painter: &egui::Painter, r: egui::Rect, dir: i8, age: std::time::Duration, scale: f32) {
    if age > TURN_SHOW {
        return;
    }
    let fade = 1.0 - (age.as_secs_f32() / TURN_SHOW.as_secs_f32()).clamp(0.0, 1.0);
    let c = r.center();
    let radius = (r.width().min(r.height()) / 2.0) * 1.22;
    let dot = (radius * 0.095).max(1.4 * scale);
    // The side names the gesture — down the left, up the right — and on both sides the dots travel
    // the way that part of a wheel moves: **clockwise takes the left rim down and the right rim up**,
    // which in this convention (0° at twelve, growing clockwise) is a decreasing angle on either side.
    let centre = if dir > 0 { 90.0_f32 } else { 270.0 };
    let travel = -1.0_f32;
    let phase = (age.as_secs_f32() * 9.0) % TURN_DOTS as f32;
    for k in 0..TURN_DOTS {
        let along = (k as f32 - (TURN_DOTS as f32 - 1.0) / 2.0) * TURN_SPREAD;
        let angle = (centre + along * travel).to_radians();
        let at = egui::pos2(c.x + angle.sin() * radius, c.y - angle.cos() * radius);
        // One head and a wake trailing behind it, so the chase has a direction on screen.
        let behind = ((k as f32) - phase).rem_euclid(TURN_DOTS as f32);
        let lit = (1.0 - behind / 3.0).max(0.0) * fade;
        if lit > 0.02 {
            painter.circle_filled(at, dot, mix(egui::Color32::from_rgb(0x0e, 0x0e, 0x0d), egui::Color32::from_rgb(0xd9, 0xd9, 0xd3), lit));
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
        let scale = docked_scale(ui.available_size(), surface);
        let size = egui::vec2(surface.x * scale, surface.y * scale);
        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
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
            let held = resp.is_pointer_button_down_on();
            let at = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
            match contact_step(held, self.pointer_down) {
                Contact::Down => {
                    if let Some(p) = at {
                        self.panel.pointer_down(0, crate::onscreen_mk3::to_landscape(table_point(rect, scale, p), portrait), None);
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
        // A wheel tick over the surface is the jog's own event.
        if resp.hovered() {
            let ticks = ui.input(|i| i.smooth_scroll_delta.y);
            if ticks != 0.0 {
                self.panel.wheel(ticks.signum() as i32);
            }
        }
        // Paint, back-to-front like the table: the surface, the bezel, the dots,
        // the logo, the controls (screens take their texture halves, pads last).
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
                let ink = match crate::mk3_lights::strip_segment(leds, i, now) {
                    Some([r, g, b]) => egui::Color32::from_rgb(r, g, b),
                    // Unlit, a dot is still a dot: the moulding it sits in, not nothing.
                    None => STRIP_DOT_OFF,
                };
                painter.circle_filled(c, radius, ink);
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
                        // the chrome, so there is nothing to paint (nor any label to ink).
                        continue;
                    }
                    let base = paint_cap(&painter, r, cap == mk3_layout::Cap::Silicon, lit, scale);
                    if !control.label.is_empty() {
                        // Bold Roboto at the print's weight: the fork's 600-weight
                        // condensed face is not in the tree, and egui's default is thin.
                        // One size for every cap, shrunk per word to fit: the wheel's arrows were
                        // the only single glyphs and they are the ring's now, so a lone letter is
                        // set exactly as the reference sets it — the group caps' A.
                        let size = fitted(15.5 * scale, &control.label.to_uppercase(), r.width());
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
                        let corner = r.min + inset;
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
                Kind::Knob => {
                    paint_knob(&painter, r, scale);
                    if let Some(turn) =
                        control.id.strip_prefix("knob").and_then(|n| n.parse::<usize>().ok()).and_then(|i| self.panel.turning(i))
                    {
                        paint_turn(&painter, r, turn.dir, now.saturating_duration_since(turn.at), scale);
                    }
                }
                Kind::Jog => paint_encoder(&painter, r, scale),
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
        // The jog's four dots, over the housing that carries them — and they are LEDs, not decoration:
        // `LED_WHEEL_BUTTON_UP/DOWN/LEFT/RIGHT` light to say the ring can be pushed that way. Drawn
        // after the controls, because the housing sits where they do.
        for (dot, id) in jog_dots().into_iter().zip(["BUTTON_WHEEL_UP", "BUTTON_WHEEL_LEFT", "BUTTON_WHEEL_RIGHT", "BUTTON_WHEEL_DOWN"]) {
            let ink = mk3_lights::color(leds, id, now).map_or(STRIP_DOT_OFF, |[r, g, b]| egui::Color32::from_rgb(r, g, b));
            painter.circle_filled(place(dot).center(), place(dot).height().max(1.5 * scale) * 0.5, ink);
        }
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
        // And they sit on the rim rather than floating clear of it.
        let radius = jog.width().min(jog.height()) / 2.0;
        assert!(r < radius && r > radius * 0.85, "{r} is off the rim of {radius}");
    }
}
