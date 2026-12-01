//! `cassette`: the Looper's tape, drawn the same in the app's mixer and on the MK3 (the
//! one routine, [`draw`], through a [`Pen`] each side has).
//!
//! A shell with a label strip, and a window onto two reels. Each reel is a hub with
//! three spokes that turn with `turns`; the tape wound on it is a pack whose size goes
//! from full to bare on the left and bare to full on the right as `place` goes round
//! the loop. A light at the top right is on while the Looper records.
//!
//! Inputs (all optional):
//!
//! | input | |
//! |---|---|
//! | `loaded` | there is a loop: the reels carry tape |
//! | `place` | 0..1: where the loop is |
//! | `turns` | 0..1: the reels' angle, in turns |
//! | `lit` | the record light is on |
//! | `label` | the text on the label ("4 bars · 120.00") |

use mlua::Table;

use super::{Align, Canvas, Paint, flag, num, text};

/// What a cassette is drawn with: the MK3's canvas, or the app's painter. Coordinates
/// are in the cassette's own box, from its top left.
pub trait Pen {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink);
    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink);
    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Ink);
    fn disc(&mut self, centre: (f32, f32), radius: f32, c: Ink);
    fn ring(&mut self, centre: (f32, f32), radius: f32, width: f32, c: Ink);
    /// `text` centred in the box.
    fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, c: Ink);
}

/// The cassette's colours, by what they are on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    Shell,
    Edge,
    Label,
    Text,
    Window,
    Tape,
    Hub,
    Spoke,
    Light,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cassette {
    pub loaded: bool,
    pub place: f32,
    pub turns: f32,
    pub lit: bool,
    pub label: String,
}

/// Where the parts of a cassette `w` × `h` are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plan {
    /// The reels' centres, left and right.
    pub reels: [(f32, f32); 2],
    /// A hub's radius, and a full pack's.
    pub hub: f32,
    pub full: f32,
    pub light: ((f32, f32), f32),
    /// The label's box and the window's: x, y, w, h.
    pub label: (f32, f32, f32, f32),
    pub window: (f32, f32, f32, f32),
}

pub fn plan(w: f32, h: f32) -> Plan {
    let window = (w * 0.14, h * 0.42, w * 0.72, h * 0.44);
    let cy = window.1 + window.3 / 2.0;
    let full = (window.3 * 0.46).min(window.2 * 0.21);
    Plan {
        reels: [(w * 0.5 - window.2 * 0.26, cy), (w * 0.5 + window.2 * 0.26, cy)],
        hub: full * 0.42,
        full,
        light: ((w * 0.91, h * 0.14), (h * 0.04).max(2.0)),
        label: (w * 0.14, h * 0.1, w * 0.66, h * 0.22),
        window,
    }
}

/// The tape packs' radii (left, right) with the loop at `place`: the tape's area moves
/// from one to the other, as tape does.
pub fn packs(p: &Plan, place: f32) -> (f32, f32) {
    let t = place.clamp(0.0, 1.0);
    let r = |t: f32| (p.hub * p.hub + (p.full * p.full - p.hub * p.hub) * t).sqrt();
    (r(1.0 - t), r(t))
}

/// Draw `c` in a box `w` × `h` at the origin.
pub fn draw(pen: &mut impl Pen, w: f32, h: f32, c: &Cassette) {
    let p = plan(w, h);
    pen.fill(1.0, 1.0, w - 2.0, h - 2.0, Ink::Shell);
    pen.frame(1.0, 1.0, w - 2.0, h - 2.0, Ink::Edge);
    let (x, y, lw, lh) = p.label;
    pen.fill(x, y, lw, lh, Ink::Label);
    if !c.label.is_empty() {
        pen.text(x, y, lw, lh, &c.label, Ink::Text);
    }
    if c.lit {
        pen.disc(p.light.0, p.light.1, Ink::Light);
    } else {
        pen.ring(p.light.0, p.light.1, 1.0, Ink::Edge);
    }
    let (x, y, ww, wh) = p.window;
    pen.fill(x, y, ww, wh, Ink::Window);
    pen.frame(x, y, ww, wh, Ink::Edge);
    let radii = packs(&p, c.place);
    for (i, centre) in p.reels.into_iter().enumerate() {
        if c.loaded {
            pen.disc(centre, if i == 0 { radii.0 } else { radii.1 }, Ink::Tape);
        }
        pen.disc(centre, p.hub, Ink::Hub);
        for k in 0..3 {
            let a = (c.turns + k as f32 / 3.0) * std::f32::consts::TAU;
            pen.line(centre, (centre.0 + p.hub * a.cos(), centre.1 + p.hub * a.sin()), (p.hub * 0.22).max(1.5), Ink::Spoke);
        }
        pen.disc(centre, (p.hub * 0.2).max(1.0), Ink::Spoke);
    }
    if c.loaded {
        // The tape between the reels, along the window's foot.
        let foot = y + wh - 3.0;
        pen.line((p.reels[0].0, foot), (p.reels[1].0, foot), 1.5, Ink::Tape);
    }
}

impl Cassette {
    pub fn from_lua(t: &Table) -> mlua::Result<Cassette> {
        Ok(Cassette {
            loaded: flag(t, "loaded"),
            place: num(t, "place").unwrap_or(0.0).clamp(0.0, 1.0),
            turns: num(t, "turns").unwrap_or(0.0).rem_euclid(1.0),
            lit: flag(t, "lit"),
            label: text(t, "label").unwrap_or_default(),
        })
    }

    /// On the MK3: as wide as its height allows (a cassette is about 8 by 5), centred.
    pub fn draw(&self, c: &mut Canvas) {
        let h = c.h() - 4.0;
        let w = (h * 1.6).min(c.w() - 4.0);
        let mut pen = OnCanvas { c, x: 0.0, y: 2.0 };
        pen.x = (pen.c.w() - w) / 2.0;
        draw(&mut pen, w, h, self);
    }
}

/// The MK3's canvas as a [`Pen`], the cassette's box at (`x`, `y`) in it.
struct OnCanvas<'a, 'b> {
    c: &'a mut Canvas<'b>,
    x: f32,
    y: f32,
}

impl OnCanvas<'_, '_> {
    fn paint(&self, c: Ink) -> Paint {
        let look = self.c.look;
        match c {
            Ink::Shell => look.panel,
            Ink::Edge => look.separator,
            Ink::Label => look.grid,
            Ink::Text => look.text,
            Ink::Window => look.background,
            Ink::Tape => look.muted,
            Ink::Hub => look.weak,
            Ink::Spoke => look.background,
            Ink::Light => look.record,
        }
    }

    fn at(&self, x: f32, y: f32) -> (i32, i32) {
        ((self.x + x).round() as i32, (self.y + y).round() as i32)
    }
}

impl Pen for OnCanvas<'_, '_> {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink) {
        let ((x, y), c) = (self.at(x, y), self.paint(c));
        self.c.fill(x, y, w.round() as i32, h.round() as i32, c);
    }

    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink) {
        let ((x, y), c) = (self.at(x, y), self.paint(c));
        self.c.frame(x, y, w.round() as i32, h.round() as i32, c);
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Ink) {
        let c = self.paint(c);
        // (Thinner than the canvas's "picture" lines, which a style may thicken or glow.)
        self.c.line(self.x + a.0, self.y + a.1, self.x + b.0, self.y + b.1, width.min(1.4), c);
    }

    fn disc(&mut self, centre: (f32, f32), radius: f32, c: Ink) {
        let c = self.paint(c);
        self.c.dot(self.x + centre.0, self.y + centre.1, radius, c);
    }

    fn ring(&mut self, centre: (f32, f32), radius: f32, width: f32, c: Ink) {
        let c = self.paint(c);
        self.c.ring(self.x + centre.0, self.y + centre.1, radius, width, c);
    }

    fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, c: Ink) {
        let ((x, y), c, st) = (self.at(x, y), self.paint(c), self.c.look.small);
        self.c.text(x, y, w.round() as i32, h.round() as i32, text, st, c, Align::Center);
    }
}
