//! A light window: what sits "deeper" than the field (the header's display, the lane
//! under the notes, the grid past a pattern's ends) stays on the field's side of the
//! writing, so the writing still reads on it. On the dark window those go darker.

use super::{Color32, DESK, Desk, PLAIN, grey, key_fills, key_label, lane_fill, on_field, on_fill, s00, s01, s05, shade};

/// How far apart two colours are (sum of channel differences).
fn apart(a: Color32, b: Color32) -> u32 {
    a.r().abs_diff(b.r()) as u32 + a.g().abs_diff(b.g()) as u32 + a.b().abs_diff(b.b()) as u32
}

/// `over` (premultiplied) laid on the opaque `under`.
fn over(under: Color32, over: Color32) -> Color32 {
    let k = 1.0 - f32::from(over.a()) / 255.0;
    let m = |u: u8, o: u8| (f32::from(o) + f32::from(u) * k).round() as u8;
    Color32::from_rgb(m(under.r(), over.r()), m(under.g(), over.g()), m(under.b(), over.b()))
}

#[test]
fn deeper_fills_keep_the_writing_readable_on_a_light_window() {
    // Catppuccin Latte's field and writing.
    let (paper, ink) = (Color32::from_rgb(0xef, 0xf1, 0xf5), Color32::from_rgb(0x4c, 0x4f, 0x69));
    DESK.with(|d| d.set(Desk::themed(paper, ink)));
    let page = apart(paper, ink);
    for (what, fill) in [
        ("the header's display", grey(10)),
        ("the lane under the notes", lane_fill()),
        ("the grid past the pattern's end", over(s00(), shade(80))),
    ] {
        assert!(apart(fill, ink) >= page, "{what}: {fill:?} is closer to the writing {ink:?} than the field {paper:?} is");
    }
    DESK.with(|d| d.set(PLAIN));
}

#[test]
fn the_dark_window_goes_darker_as_before() {
    DESK.with(|d| d.set(PLAIN));
    assert_eq!((grey(10), lane_fill(), shade(80)), (Color32::from_gray(10), PLAIN.lane, Color32::from_black_alpha(80)));
    let (paper, ink) = (Color32::from_rgb(0x0f, 0x11, 0x1a), Color32::from_rgb(0xee, 0xff, 0xff));
    DESK.with(|d| d.set(Desk::themed(paper, ink)));
    assert_eq!(shade(80), Color32::from_black_alpha(80));
    assert_eq!(grey(0x0c), super::dim(paper, 0.5));
    DESK.with(|d| d.set(PLAIN));
}

/// WCAG contrast ratio of two opaque colours.
fn contrast(a: Color32, b: Color32) -> f32 {
    let lin = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let l = |c: Color32| 0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b());
    let (hi, lo) = if l(a) > l(b) { (l(a), l(b)) } else { (l(b), l(a)) };
    (hi + 0.05) / (lo + 0.05)
}

fn latte() -> (Color32, Color32) {
    (Color32::from_rgb(0xef, 0xf1, 0xf5), Color32::from_rgb(0x4c, 0x4f, 0x69))
}

/// A light window's keyboard still looks like one: white keys lighter than the
/// field, black keys dark, and a black key's label reads on it.
#[test]
fn a_light_windows_keys_are_white_and_black() {
    let (paper, ink) = latte();
    DESK.with(|d| d.set(Desk::themed(paper, ink)));
    let (white_key, black_key) = key_fills();
    assert!(contrast(white_key, Color32::WHITE) <= contrast(paper, Color32::WHITE), "white key {white_key:?} darker than the field");
    assert!(contrast(black_key, white_key) >= 3.0, "black key {black_key:?} against white key {white_key:?}");
    assert!(contrast(key_label(true), black_key) >= 4.5, "a black key's label");
    assert!(contrast(key_label(false), white_key) >= 4.5, "a white key's label");
    DESK.with(|d| d.set(PLAIN));
    assert_eq!(key_fills(), (grey(0x9B), s00()));
    assert_eq!((key_label(true), key_label(false)), (Color32::from_white_alpha(170), Color32::BLACK));
}

/// Writing in a scene's or group's colour reads on a light window (yellow most of
/// all); on a dark window it is that colour exactly.
#[test]
fn coloured_writing_reads_on_a_light_window() {
    let (paper, ink) = latte();
    DESK.with(|d| d.set(Desk::themed(paper, ink)));
    for &[r, g, b] in super::PALETTE.iter() {
        let c = Color32::from_rgb(r, g, b);
        let w = on_field(c);
        assert!(contrast(w, s00()) >= 4.5, "{c:?} became {w:?}");
        assert!(w.r() <= c.r() && w.g() <= c.g() && w.b() <= c.b(), "{c:?} only darkens: {w:?}");
        // On the scene tabs and the group tiles' ground too.
        for fill in [s01(), s05()] {
            let w = on_fill(c, fill);
            assert!(contrast(w, fill) >= 4.5, "{c:?} on {fill:?} became {w:?}");
        }
    }
    for desk in [PLAIN, Desk::themed(Color32::from_rgb(0x0f, 0x11, 0x1a), Color32::from_rgb(0xee, 0xff, 0xff))] {
        DESK.with(|d| d.set(desk));
        let yellow = Color32::from_rgb(0xFF, 0xFF, 0x19);
        assert_eq!(on_field(yellow), yellow);
    }
    DESK.with(|d| d.set(PLAIN));
}
