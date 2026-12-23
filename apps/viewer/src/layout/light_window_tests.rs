//! A light window: what sits "deeper" than the field (the header's display, the lane
//! under the notes, the grid past a pattern's ends) stays on the field's side of the
//! writing, so the writing still reads on it. On the dark window those go darker.

use super::{Color32, DESK, Desk, PLAIN, grey, lane_fill, s00, shade};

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
