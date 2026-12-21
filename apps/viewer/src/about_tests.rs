//! The About window: the contributors' rows, the window growing with them, and the
//! background cropped rather than stretched.

use super::*;

const WIDTH: f32 = 612.0;

/// As many to a row as fit at full size, up to two rows; then smaller, to keep to
/// three rows; past three rows of the smallest, they scroll.
#[test]
fn avatars_fill_the_rows_then_shrink() {
    assert_eq!(avatar_grid(11, WIDTH), (40.0, 12, 1), "today's eleven, one row");
    assert_eq!(avatar_grid(24, WIDTH), (40.0, 12, 2), "two rows at full size");
    assert_eq!(avatar_grid(25, WIDTH), (32.0, 15, 2), "a third row's worth: smaller");
    assert_eq!(avatar_grid(46, WIDTH), (26.0, 18, 3), "three rows of the smallest");
    assert_eq!(avatar_grid(80, WIDTH), (26.0, 18, 5), "more: they scroll");
    assert_eq!(avatar_grid(0, WIDTH).2, 0);
}

/// The background keeps its shape: all of its height and the middle of its width in a
/// taller window, and the card's glass is the same part of it.
#[test]
fn the_background_is_cropped_to_cover() {
    let uv = cover_uv([220, 129], Vec2::new(720.0, 410.0));
    assert!(uv.width() == 1.0 && uv.height() > 0.95, "about its own shape: nearly all of it, {uv:?}");
    let uv = cover_uv([220, 129], Vec2::new(720.0, 600.0));
    assert_eq!(uv.height(), 1.0);
    assert!((uv.width() - (720.0 / 600.0) / (220.0 / 129.0)).abs() < 1e-4, "{uv:?}");
    assert!((uv.center().x - 0.5).abs() < 1e-6, "the middle");
    let outer = Rect::from_min_size(Pos2::ZERO, Vec2::new(720.0, 600.0));
    let glass = sub_uv(uv, outer, outer.shrink(INSET));
    assert!(uv.contains_rect(glass) && (glass.center() - uv.center()).length() < 1e-6, "{glass:?} in {uv:?}");
}

fn people(n: usize) -> Vec<Contributor> {
    (0..n).map(|i| Contributor { login: format!("p{i}"), url: String::new(), avatar_url: String::new(), contributions: 1 }).collect()
}

/// The window is as tall as before with a row of contributors, and grows with more.
#[test]
fn the_window_grows_with_the_contributors() {
    let mut h = crate::tests::blank_harness(false);
    let height = |h: &mut egui_kittest::Harness<'static, App>, n: usize| {
        let mut s = State::closed();
        s.contributors = Some(Ok(people(n)));
        h.state_mut().about = Some(s);
        h.run_steps(4);
        h.state().about.as_ref().expect("open").height
    };
    let one = height(&mut h, 11);
    let two = height(&mut h, 20);
    let three = height(&mut h, 40);
    assert_eq!(one, SIZE.y, "a row fits the window as it was");
    assert!(two > one, "a second row: {one} → {two}");
    assert!(three > two && three < two + 40.0, "a third row of smaller ones: {two} → {three}");
    assert_eq!(height(&mut h, 200), height(&mut h, 60), "past three rows they scroll; the window stops growing");
}

/// Pictures of the window with a row of contributors and with three rows of smaller
/// ones, for the eye (run by hand:
/// `DECKARD_PICTURE=/tmp/about cargo test -p deckard -- --ignored about_rows_picture`).
#[test]
#[ignore]
fn about_rows_picture() {
    let out = std::env::var("DECKARD_PICTURE").unwrap_or_else(|_| "about".into());
    let mut h = crate::tests::blank_harness(false);
    for n in [11, 40] {
        let mut s = State::closed();
        s.frames = decode_gif(GIF).unwrap();
        s.contributors = Some(Ok(people(n)));
        h.state_mut().about = Some(s);
        h.run_steps(6);
        h.render().unwrap().save(format!("{out}-{n}.png")).unwrap();
    }
}
