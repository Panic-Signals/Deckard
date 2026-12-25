//! The cassette's drawing, through a pen that notes what it is asked for.

use super::cassette::{Cassette, Ink, Pen, draw, packs, plan};
use super::golden;

#[derive(Default)]
struct Noted {
    discs: Vec<((f32, f32), f32, Ink)>,
    lines: Vec<((f32, f32), (f32, f32), Ink)>,
    texts: Vec<String>,
    /// The furthest any mark reaches: left, top, right, bottom.
    reach: Option<(f32, f32, f32, f32)>,
}

impl Noted {
    fn mark(&mut self, x0: f32, y0: f32, x1: f32, y1: f32) {
        let r = self.reach.get_or_insert((x0, y0, x1, y1));
        *r = (r.0.min(x0), r.1.min(y0), r.2.max(x1), r.3.max(y1));
    }
}

impl Pen for Noted {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, _: Ink) {
        self.mark(x, y, x + w, y + h);
    }
    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, _: Ink) {
        self.mark(x, y, x + w, y + h);
    }
    fn line(&mut self, a: (f32, f32), b: (f32, f32), _: f32, c: Ink) {
        self.mark(a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
        self.lines.push((a, b, c));
    }
    fn disc(&mut self, centre: (f32, f32), radius: f32, c: Ink) {
        self.mark(centre.0 - radius, centre.1 - radius, centre.0 + radius, centre.1 + radius);
        self.discs.push((centre, radius, c));
    }
    fn ring(&mut self, centre: (f32, f32), radius: f32, _: f32, _: Ink) {
        self.mark(centre.0 - radius, centre.1 - radius, centre.0 + radius, centre.1 + radius);
    }
    fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, _: Ink) {
        self.mark(x, y, x + w, y + h);
        self.texts.push(text.to_string());
    }
}

fn drawn(c: &Cassette) -> Noted {
    let mut pen = Noted::default();
    draw(&mut pen, 320.0, 200.0, c);
    pen
}

fn loaded(place: f32, turns: f32) -> Cassette {
    Cassette { loaded: true, place, turns, lit: false, label: "4 bars · 120.00".into() }
}

fn spokes(n: &Noted) -> Vec<(f32, f32)> {
    n.lines.iter().filter(|l| l.2 == Ink::Spoke).map(|l| l.1).collect()
}

#[test]
fn the_spokes_turn_with_the_reels_and_come_round() {
    let (a, b, c) = (spokes(&drawn(&loaded(0.0, 0.0))), spokes(&drawn(&loaded(0.0, 0.25))), spokes(&drawn(&loaded(0.0, 1.0))));
    assert_eq!(a.len(), 6, "three a reel");
    assert!((a[0].0 - b[0].0).abs() > 2.0 && (a[0].1 - b[0].1).abs() > 2.0, "a quarter turn moves a spoke's end: {:?} {:?}", a[0], b[0]);
    assert!(a.iter().zip(&c).all(|(p, q)| (p.0 - q.0).abs() < 0.01 && (p.1 - q.1).abs() < 0.01), "a whole turn is where it started");
}

#[test]
fn the_tape_moves_from_the_left_reel_to_the_right() {
    let p = plan(320.0, 200.0);
    let (start, middle, end) = (packs(&p, 0.0), packs(&p, 0.5), packs(&p, 1.0));
    assert_eq!(start, (p.full, p.hub));
    assert_eq!(end, (p.hub, p.full));
    assert!((middle.0 - middle.1).abs() < 1e-4 && middle.0 > p.hub && middle.0 < p.full);
    let tape = |n: &Noted| n.discs.iter().filter(|d| d.2 == Ink::Tape).map(|d| d.1).collect::<Vec<_>>();
    assert_eq!(tape(&drawn(&loaded(0.25, 0.0))), [packs(&p, 0.25).0, packs(&p, 0.25).1]);
    // With no loop there is no tape, only the hubs; nothing is written on the label.
    let empty = drawn(&Cassette::default());
    assert!(tape(&empty).is_empty() && empty.texts.is_empty());
    assert_eq!(empty.discs.iter().filter(|d| d.2 == Ink::Hub).count(), 2);
    assert_eq!(drawn(&loaded(0.0, 0.0)).texts, ["4 bars · 120.00"]);
}

#[test]
fn the_light_is_on_only_while_lit() {
    let light = |c: &Cassette| drawn(c).discs.iter().any(|d| d.2 == Ink::Light);
    assert!(!light(&loaded(0.0, 0.0)));
    assert!(light(&Cassette { lit: true, ..loaded(0.0, 0.0) }));
}

#[test]
fn everything_is_inside_its_box() {
    for (w, h) in [(320.0, 200.0), (150.0, 94.0), (60.0, 40.0)] {
        let mut pen = Noted::default();
        draw(&mut pen, w, h, &Cassette { lit: true, ..loaded(0.5, 0.3) });
        let r = pen.reach.unwrap();
        assert!(r.0 >= 0.0 && r.1 >= 0.0 && r.2 <= w && r.3 <= h, "{w}x{h}: {r:?}");
        let p = plan(w, h);
        assert!(p.reels[1].0 - p.reels[0].0 >= 2.0 * p.full, "the packs never touch");
        assert!(p.reels[0].0 - p.full >= p.window.0 && p.reels[0].1 + p.full <= p.window.1 + p.window.3, "nor leave the window");
    }
}

#[test]
fn the_mk3s_cassette_looks_as_it_did() {
    let lua = mlua::Lua::new();
    for (case, src) in [
        ("cassette-empty", "{}"),
        ("cassette-playing", "{ loaded = true, place = 0.3, turns = 0.1, label = '4 bars · 120.00' }"),
        ("cassette-recording", "{ loaded = true, place = 0.8, turns = 0.6, lit = true, label = '8 bars · 147.69' }"),
    ] {
        let t: mlua::Table = lua.load(format!("return {src}")).eval().unwrap();
        golden::check(case, 2, None, |cv| super::draw_on("cassette", cv, &t).unwrap());
    }
}
