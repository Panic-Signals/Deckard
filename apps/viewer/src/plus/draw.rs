//! The sync window's look: its colours, drawn icons, the drawing of the Maschine+, and the
//! buttons, rows and tiles its steps are made of.

use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, WidgetInfo,
    WidgetType, pos2, vec2,
};

pub(crate) const GROUND: Color32 = Color32::from_rgb(0x14, 0x16, 0x1d);
pub(crate) const PANEL: Color32 = Color32::from_rgb(0x1d, 0x20, 0x2a);
pub(crate) const PANEL_LIT: Color32 = Color32::from_rgb(0x26, 0x2a, 0x36);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0xff, 0xdd, 0x1a);
pub(crate) const GREEN: Color32 = Color32::from_rgb(0x6f, 0xdc, 0x8c);
pub(crate) const RED: Color32 = Color32::from_rgb(0xff, 0x7a, 0x70);
pub(crate) const AMBER: Color32 = Color32::from_rgb(0xff, 0xb4, 0x54);

/// The window's writing at strength `a`.
pub(crate) fn ink(a: u8) -> Color32 {
    Color32::from_white_alpha(a)
}

/// The bold face (the ordinary one where DECKARD's fonts aren't loaded: some tests).
pub(crate) fn bold(ctx: &egui::Context, size: f32) -> FontId {
    let family = egui::FontFamily::Name("bold".into());
    let there = ctx.fonts(|f| f.families().contains(&family));
    if there { FontId::new(size, family) } else { FontId::proportional(size) }
}

pub(crate) fn heading(ui: &mut Ui, text: &str, size: f32) -> Response {
    let font = bold(ui.ctx(), size);
    ui.label(RichText::new(text).font(font).color(Color32::WHITE))
}

pub(crate) fn note(ui: &mut Ui, text: impl Into<String>) -> Response {
    ui.label(RichText::new(text).size(13.0).color(ink(165)))
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Glyph {
    Unit,
    Project,
    Group,
    Sound,
    Preset,
    Wave,
    Mic,
    Export,
    File,
    Folder,
    Library,
    Plug,
    Review,
    Picture,
    Stick,
    Card,
    Back,
    Check,
    Warn,
    Sync,
}

/// Draw `g` in the middle of `r`, 18 points across at `scale` 1.
pub(crate) fn glyph(p: &Painter, at: Pos2, scale: f32, g: Glyph, c: Color32) {
    let w = (1.5 * scale.sqrt()).max(1.2);
    let s = Stroke::new(w, c);
    let v = |x: f32, y: f32| at + vec2(x, y) * scale;
    let line = |pts: &[(f32, f32)]| {
        p.add(Shape::line(pts.iter().map(|&(x, y)| v(x, y)).collect(), s));
    };
    let boxed = |x: f32, y: f32, w: f32, h: f32, round: f32| {
        p.rect_stroke(Rect::from_min_size(v(x, y), vec2(w, h) * scale), round * scale, s, StrokeKind::Middle);
    };
    let filled = |x: f32, y: f32, w: f32, h: f32, round: f32| {
        p.rect_filled(Rect::from_min_size(v(x, y), vec2(w, h) * scale), round * scale, c);
    };
    match g {
        Glyph::Unit => {
            boxed(-9.0, -7.0, 18.0, 14.0, 2.0);
            filled(-6.5, -4.5, 5.5, 3.5, 0.5);
            filled(1.0, -4.5, 5.5, 3.5, 0.5);
            for i in 0..5 {
                filled(-6.5 + i as f32 * 2.8, 1.5, 1.8, 3.0, 0.4);
            }
        }
        // An arrangement: clips on three tracks.
        Glyph::Project => {
            for (y, x, len) in [(-6.5, -8.0, 9.0), (-6.5, 3.0, 5.0), (-1.8, -4.0, 12.0), (3.0, -8.0, 6.0), (3.0, 0.0, 6.0)] {
                filled(x, y, len, 3.4, 1.0);
            }
        }
        Glyph::Group => {
            for i in 0..4 {
                let (x, y) = ((i % 2) as f32 * 8.5 - 7.5, (i / 2) as f32 * 8.5 - 7.5);
                if i == 1 { filled(x, y, 6.5, 6.5, 1.3) } else { boxed(x, y, 6.5, 6.5, 1.3) }
            }
        }
        Glyph::Sound => {
            boxed(-7.5, -7.5, 15.0, 15.0, 2.5);
            p.circle_filled(at, 3.2 * scale, c);
        }
        // Three faders.
        Glyph::Preset => {
            for (x, y) in [(-6.0, 2.0), (0.0, -4.0), (6.0, 0.0)] {
                line(&[(x, -8.0), (x, 8.0)]);
                filled(x - 2.5, y - 1.5, 5.0, 3.0, 0.8);
            }
        }
        Glyph::Wave => {
            for (i, h) in [3.0, 6.0, 8.5, 4.5, 7.0, 3.5, 1.5].into_iter().enumerate() {
                let x = i as f32 * 2.8 - 8.4;
                line(&[(x, -h), (x, h)]);
            }
        }
        Glyph::Mic => {
            boxed(-3.2, -9.0, 6.4, 11.0, 3.2);
            line(&[(-6.0, -1.0), (-5.0, 3.0), (-2.5, 5.0), (0.0, 5.5), (2.5, 5.0), (5.0, 3.0), (6.0, -1.0)]);
            line(&[(0.0, 5.5), (0.0, 9.0)]);
        }
        Glyph::Export => {
            line(&[(-3.0, -4.0), (-8.0, -4.0), (-8.0, 8.0), (8.0, 8.0), (8.0, -4.0), (3.0, -4.0)]);
            line(&[(0.0, 3.0), (0.0, -9.0)]);
            line(&[(-3.5, -5.5), (0.0, -9.0), (3.5, -5.5)]);
        }
        Glyph::File => {
            line(&[(2.0, -8.5), (-6.0, -8.5), (-6.0, 8.5), (6.0, 8.5), (6.0, -4.5), (2.0, -8.5), (2.0, -4.5), (6.0, -4.5)]);
        }
        Glyph::Folder => {
            line(&[(-8.5, -6.5), (-2.5, -6.5), (-0.5, -4.0), (8.5, -4.0), (8.5, 7.0), (-8.5, 7.0), (-8.5, -6.5)]);
        }
        // Books on a shelf, one leaning.
        Glyph::Library => {
            boxed(-8.5, -7.0, 4.0, 14.0, 0.5);
            boxed(-3.5, -7.0, 4.0, 14.0, 0.5);
            line(&[(2.5, -6.0), (5.5, -7.0), (9.0, 6.0), (6.0, 7.0), (2.5, -6.0)]);
        }
        Glyph::Plug => {
            line(&[(-3.5, -9.0), (-3.5, -4.0)]);
            line(&[(3.5, -9.0), (3.5, -4.0)]);
            line(&[(-6.5, -4.0), (6.5, -4.0), (6.5, 0.0), (3.5, 4.0), (-3.5, 4.0), (-6.5, 0.0), (-6.5, -4.0)]);
            line(&[(0.0, 4.0), (0.0, 9.0)]);
        }
        Glyph::Review => {
            for y in [-6.0, 0.0, 6.0] {
                line(&[(-8.5, y), (-6.8, y + 1.8), (-4.0, y - 2.0)]);
                line(&[(-0.5, y), (8.5, y)]);
            }
        }
        Glyph::Picture => {
            boxed(-8.5, -7.0, 17.0, 14.0, 1.5);
            p.circle_filled(v(-3.5, -2.5), 1.7 * scale, c);
            line(&[(-8.0, 5.5), (-2.5, 0.5), (1.0, 3.5), (4.0, -0.5), (8.0, 4.0)]);
        }
        Glyph::Stick => {
            boxed(-4.5, -3.0, 9.0, 12.0, 1.5);
            boxed(-3.0, -9.0, 6.0, 6.0, 0.5);
        }
        Glyph::Card => {
            line(&[(-6.5, -8.5), (3.0, -8.5), (6.5, -5.0), (6.5, 8.5), (-6.5, 8.5), (-6.5, -8.5)]);
            for x in [-3.5, -0.5, 2.5] {
                line(&[(x, -6.0), (x, -2.5)]);
            }
        }
        Glyph::Back => {
            line(&[(8.0, 5.0), (8.0, -3.0), (-7.0, -3.0)]);
            line(&[(-3.0, -7.0), (-7.0, -3.0), (-3.0, 1.0)]);
        }
        Glyph::Check => line(&[(-6.0, 0.5), (-2.0, 4.5), (6.5, -4.5)]),
        Glyph::Warn => {
            line(&[(0.0, -8.0), (8.5, 7.0), (-8.5, 7.0), (0.0, -8.0)]);
            line(&[(0.0, -2.5), (0.0, 2.0)]);
            p.circle_filled(v(0.0, 4.6), 1.0 * scale, c);
        }
        // Two arrows, one each way.
        Glyph::Sync => {
            line(&[(-8.0, -3.0), (8.0, -3.0)]);
            line(&[(4.5, -6.5), (8.0, -3.0)]);
            line(&[(8.0, 3.0), (-8.0, 3.0)]);
            line(&[(-4.5, 6.5), (-8.0, 3.0)]);
        }
    }
}

/// `g` in a tinted disc.
pub(crate) fn disc(p: &Painter, at: Pos2, radius: f32, g: Glyph, c: Color32) {
    p.circle_filled(at, radius, c.gamma_multiply(0.14));
    p.circle_stroke(at, radius, Stroke::new(1.0, c.gamma_multiply(0.35)));
    glyph(p, at, radius / 16.0, g, c);
}

/// The sixteen pads' colours.
const PADS: [[u8; 3]; 4] = [[0xff, 0xdd, 0x1a], [0xff, 0x74, 0x42], [0xdf, 0x5f, 0xff], [0x18, 0xce, 0xff]];

/// A drawing of a Maschine+ as wide as `r`, `lit` (0 to 1) of its pads lit from the bottom
/// left, the next one part lit.
pub(crate) fn unit(p: &Painter, r: Rect, lit: f32) {
    let size = vec2(r.width(), r.width() * 0.96).min(vec2(r.height() / 0.96, r.height()));
    let r = Rect::from_center_size(r.center(), size);
    let u = size.x / 100.0;
    let at = |x: f32, y: f32, w: f32, h: f32| Rect::from_min_size(r.min + vec2(x, y) * u, vec2(w, h) * u);
    for i in 0..6 {
        let grow = (6 - i) as f32 * u;
        p.rect_filled(r.translate(vec2(0.0, 1.6 * u)).expand(grow), 5.0 * u + grow, Color32::from_black_alpha(16));
    }
    p.rect_filled(r, 3.5 * u, Color32::from_rgb(0x2a, 0x2c, 0x33));
    p.rect_filled(r.shrink(0.8 * u), 3.0 * u, Color32::from_rgb(0x17, 0x18, 0x1d));
    let key = Color32::from_rgb(0x35, 0x38, 0x42);
    // The buttons over the displays, the displays, and the knobs under them.
    for side in 0..2 {
        let x = 26.0 + side as f32 * 35.5;
        for i in 0..4 {
            p.rect_filled(at(x + i as f32 * 8.5, 5.0, 7.0, 2.4), 0.6 * u, key);
        }
        let screen = at(x, 9.0, 32.5, 16.5);
        p.rect_filled(screen, 0.8 * u, Color32::from_rgb(0x05, 0x0a, 0x10));
        p.rect_stroke(screen, 0.8 * u, Stroke::new(0.5 * u, Color32::from_rgb(0x3c, 0x42, 0x50)), StrokeKind::Inside);
        if side == 0 {
            for row in 0..4 {
                let w = [24.0, 18.0, 27.0, 14.0][row];
                let c = if row == 1 { ACCENT } else { ink(95) };
                p.rect_filled(at(x + 2.5, 11.8 + row as f32 * 3.2, w, 1.3), 0.4 * u, c);
            }
        } else {
            let pts: Vec<Pos2> = (0..=60)
                .map(|i| {
                    let t = i as f32 / 60.0;
                    let y = (t * 21.0).sin() * (t * std::f32::consts::PI).sin() * 5.2;
                    r.min + vec2(x + 2.0 + t * 28.5, 17.2 + y) * u
                })
                .collect();
            p.add(Shape::line(pts, Stroke::new(0.7 * u, PAD_BLUE)));
        }
        for i in 0..4 {
            let c = r.min + vec2(x + 3.6 + i as f32 * 8.4, 31.5) * u;
            p.circle_filled(c, 2.9 * u, Color32::from_rgb(0x0b, 0x0c, 0x0f));
            p.circle_filled(c, 2.3 * u, Color32::from_rgb(0x46, 0x4a, 0x56));
            p.line_segment([c, c + vec2(-0.6, -1.9) * u], Stroke::new(0.5 * u, Color32::WHITE));
        }
    }
    // The left side: the mode buttons, the encoder, the group buttons, the transport.
    for i in 0..10 {
        p.rect_filled(at(5.0 + (i % 2) as f32 * 8.5, 9.0 + (i / 2) as f32 * 5.0, 7.4, 3.6), 0.7 * u, key);
    }
    let dial = r.min + vec2(13.0, 43.5) * u;
    p.circle_filled(dial, 6.4 * u, Color32::from_rgb(0x0b, 0x0c, 0x0f));
    p.circle_filled(dial, 5.4 * u, Color32::from_rgb(0x3b, 0x3e, 0x49));
    p.circle_stroke(dial, 6.0 * u, Stroke::new(0.5 * u, ACCENT.gamma_multiply(0.8)));
    for i in 0..8 {
        let c = crate::layout::PALETTE[[1, 3, 5, 7, 9, 11, 13, 15][i]];
        let c = Color32::from_rgb(c[0], c[1], c[2]).gamma_multiply(if i == 0 { 1.0 } else { 0.45 });
        p.rect_filled(at(5.0 + (i % 4) as f32 * 4.3, 54.0 + (i / 4) as f32 * 4.6, 3.6, 3.6), 0.6 * u, c);
    }
    for i in 0..8 {
        let c = if i == 0 { GREEN } else { key };
        p.rect_filled(at(5.0 + (i % 4) as f32 * 4.3, 80.0 + (i / 4) as f32 * 5.0, 3.6, 3.8), 0.6 * u, c);
    }
    p.rect_filled(at(5.0, 66.0, 16.5, 10.0), 0.8 * u, Color32::from_rgb(0x0b, 0x0c, 0x0f));
    p.rect_filled(at(6.0, 70.6, 14.5, 0.8), 0.3 * u, ACCENT.gamma_multiply(0.7));
    for i in 0..9 {
        p.rect_filled(at(26.0, 39.0 + i as f32 * 5.9, 8.0, 4.2), 0.7 * u, key);
    }
    // The pads.
    for i in 0..16 {
        let (col, row) = (i % 4, i / 4);
        let pad = at(38.0 + col as f32 * 14.2, 39.0 + (3 - row) as f32 * 13.6, 13.0, 12.4);
        let [cr, cg, cb] = PADS[row];
        let on = (lit * 16.0 - i as f32).clamp(0.0, 1.0);
        let mix = |v: u8| (f32::from(v) * (0.16 + 0.78 * on) + 22.0) as u8;
        if on > 0.0 {
            p.rect_filled(pad.expand(0.9 * u), 1.8 * u, Color32::from_rgb(cr, cg, cb).gamma_multiply(0.28 * on));
        }
        p.rect_filled(pad, 1.2 * u, Color32::from_rgb(mix(cr), mix(cg), mix(cb)));
        p.rect_stroke(pad, 1.2 * u, Stroke::new(0.4 * u, ink(28)), StrokeKind::Inside);
    }
}

const PAD_BLUE: Color32 = Color32::from_rgb(0x18, 0xce, 0xff);

/// The button that goes on.
pub(crate) fn primary(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let font = bold(ui.ctx(), 14.0);
    let text = RichText::new(text).font(font).color(if enabled { Color32::BLACK } else { ink(90) });
    let fill = if enabled { ACCENT } else { PANEL_LIT };
    ui.add_enabled(enabled, egui::Button::new(text).fill(fill).corner_radius(8.0).min_size(vec2(118.0, 36.0)))
}

pub(crate) fn plain(ui: &mut Ui, text: &str, enabled: bool) -> Response {
    let text = RichText::new(text).size(14.0).color(ink(if enabled { 225 } else { 90 }));
    ui.add_enabled(enabled, egui::Button::new(text).fill(PANEL_LIT).corner_radius(8.0).min_size(vec2(84.0, 36.0)))
}

pub(crate) fn small(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(text).size(12.5).color(ink(215))).fill(PANEL_LIT).corner_radius(6.0).min_size(vec2(0.0, 24.0)))
}

/// A link: text to click, underlined under the pointer.
pub(crate) fn link(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Link::new(RichText::new(text).size(13.0).color(ACCENT)))
}

/// A tick box, 20 points across.
pub(crate) fn tick(p: &Painter, at: Pos2, on: bool) {
    let r = Rect::from_center_size(at, Vec2::splat(20.0));
    if on {
        p.rect_filled(r, 5.0, ACCENT);
        glyph(p, at, 0.85, Glyph::Check, Color32::BLACK);
    } else {
        p.rect_filled(r, 5.0, Color32::from_black_alpha(110));
        p.rect_stroke(r, 5.0, Stroke::new(1.2, ink(110)), StrokeKind::Inside);
    }
}

/// A row: its tick (none: nothing to tick), icon, name and, under it, notes in their colours.
/// A click anywhere on it ticks it.
pub(crate) struct Row<'a> {
    pub on: Option<bool>,
    pub glyph: Glyph,
    pub title: &'a str,
    pub notes: Vec<(String, Color32)>,
    /// At the right.
    pub value: String,
}

pub(crate) const ROW: f32 = 52.0;

impl Row<'_> {
    pub(crate) fn show(self, ui: &mut Ui) -> Response {
        let sense = if self.on.is_some() { Sense::click() } else { Sense::hover() };
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), sense);
        let (on, title) = (self.on, self.title.to_string());
        resp.widget_info(|| match on {
            Some(on) => WidgetInfo::selected(WidgetType::Checkbox, true, on, &title),
            None => WidgetInfo::labeled(WidgetType::Label, true, &title),
        });
        if !ui.is_rect_visible(r) {
            return resp;
        }
        let p = ui.painter();
        p.rect_filled(r, 8.0, if resp.hovered() && on.is_some() { PANEL_LIT } else { PANEL });
        if on == Some(true) {
            p.rect_stroke(r, 8.0, Stroke::new(1.0, ACCENT.gamma_multiply(0.45)), StrokeKind::Inside);
        }
        let mut x = r.left() + 14.0;
        if let Some(on) = on {
            tick(p, pos2(x + 10.0, r.center().y), on);
            x += 34.0;
        }
        glyph(p, pos2(x + 10.0, r.center().y), 1.0, self.glyph, if on == Some(false) { ink(130) } else { ink(230) });
        x += 34.0;
        let value = p.text(pos2(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, self.value, FontId::proportional(13.0), ink(165));
        let room = value.left() - 12.0 - x;
        let y = if self.notes.is_empty() { r.center().y } else { r.center().y - 9.0 };
        cut(p, pos2(x, y), &title, bold(ui.ctx(), 14.0), ink(240), room);
        for (text, c) in self.notes {
            let left = value.left() - 12.0 - x;
            x += cut(p, pos2(x, r.center().y + 10.0), &text, FontId::proportional(12.5), c, left) + 14.0;
        }
        resp
    }
}

/// Text from `at` (its left middle), cut with an ellipsis where there's no room. Its width.
pub(crate) fn cut(p: &Painter, at: Pos2, text: &str, font: FontId, c: Color32, room: f32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, c);
    job.wrap = egui::text::TextWrapping::truncate_at_width(room.max(0.0));
    let g = p.layout_job(job);
    let w = g.size().x;
    p.galley(at - vec2(0.0, g.size().y / 2.0), g, c);
    w
}

/// How full a place is: what it holds, and what this adds (red where there's no room).
pub(crate) fn space_bar(p: &Painter, r: Rect, (free, total): (u64, u64), adds: u64) {
    let of = |n: u64| r.width() * (n as f32 / total.max(1) as f32).clamp(0.0, 1.0);
    let round = r.height() / 2.0;
    p.rect_filled(r, round, ink(26));
    let used = of(total.saturating_sub(free));
    let all = (used + of(adds)).min(r.width());
    if adds > 0 {
        let c = if adds > free { RED } else { ACCENT };
        p.rect_filled(Rect::from_min_size(r.min, vec2(all.max(r.height()), r.height())), round, c);
    }
    if used > 0.0 {
        p.rect_filled(Rect::from_min_size(r.min, vec2(used.max(r.height()), r.height())), round, Color32::from_rgb(0x78, 0x7d, 0x8c));
    }
}
