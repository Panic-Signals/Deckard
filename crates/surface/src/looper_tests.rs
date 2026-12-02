use crate::tests_support::view;
use crate::widget::cassette::Cassette;
use crate::*;

/// The Looper focused: its cassette on the right screen, with its label, and the reels
/// turning as its view does; the left screen keeps the slot's knobs.
#[test]
fn the_looper_draws_its_cassette_on_the_right_screen() {
    let (s, mut v) = (Surface::new(), view());
    v.control.chain[0].name = "Looper".into();
    v.control.slot = Some("Looper".into());
    v.control.pages = vec!["LOOPER".into(), "TAPE".into()];
    let side = |px: &[[u8; 4]], right: bool| {
        px.iter().enumerate().filter(|(i, _)| ((i % 960) >= 480) == right).map(|(_, p)| *p).collect::<Vec<_>>()
    };
    let plain = s.picture(&v);
    let tape = Cassette { loaded: true, place: 0.25, turns: 0.0, lit: false, label: "4 bars · 120.00".into() };
    v.control.looper = Some(tape.clone());
    let still = s.picture(&v);
    assert!(side(&plain, true) != side(&still, true), "the cassette is drawn");
    assert!(side(&plain, false) == side(&still, false), "the left screen is the slot's as before");
    assert!(s.screen_text(&v).iter().any(|x| x == "4 bars · 120.00"), "{:?}", s.screen_text(&v));
    v.control.looper = Some(Cassette { turns: 0.2, ..tape.clone() });
    assert!(side(&still, true) != side(&s.picture(&v), true), "the reels turn");
    // The record light, in the theme's record colour.
    let red = |px: &[[u8; 4]]| px.iter().filter(|p| p[0] > 200 && p[1] < 90 && p[2] < 90).count();
    v.control.looper = Some(Cassette { lit: true, ..tape });
    let lit = s.picture(&v);
    assert!(red(&lit) > red(&still) + 10, "the light: {} then {}", red(&still), red(&lit));
    assert_eq!(s.error(), None);
}
