//! Settings ▸ NI ACCOUNT on the controller (the Maschine+): Native Instruments' plug-ins
//! activated for the drive, with a code approved on a phone.

use std::sync::Arc;
use std::time::Instant;

use deckard_mk3::Event;

use crate::tests_support::view;
use crate::*;

fn press(s: &mut Surface, v: &View, name: &'static str) -> Vec<Action> {
    let now = Instant::now();
    let mut out = s.event(&Event::Button(name, true), v, now);
    out.extend(s.event(&Event::Button(name, false), v, now));
    out
}

fn shows(s: &Surface, v: &View, want: &str) -> bool {
    s.screen_text(v).iter().any(|t| t == want)
}

fn plus() -> View {
    let mut v = view();
    v.ni.available = true;
    v
}

fn waiting() -> View {
    let mut v = plus();
    v.ni.busy = true;
    v.ni.status = "Waiting for you to approve the code".into();
    (v.ni.code, v.ni.address) = ("ABCD-EFGH".into(), "ni.de/auth".into());
    v.ni.qr = Arc::new((0..45).map(|y| (0..45).map(|x| if (x + y) % 3 == 0 { '1' } else { '0' }).collect()).collect());
    v
}

fn done() -> View {
    let mut v = plus();
    (v.ni.account, v.ni.status) = ("owner@example.com".into(), "All activated: press RESTART".into());
    v.ni.products = (1..=9).map(|n| NiProduct { title: format!("Product {n}"), tag: "Activated".into() }).collect();
    v
}

fn on_the_tab(s: &mut Surface, v: &View) {
    press(s, v, "BUTTON_SETTINGS");
    press(s, v, "BUTTON_WHEEL_DOWN");
    press(s, v, "BUTTON_WHEEL_RIGHT");
    press(s, v, "BUTTON_WHEEL_RIGHT");
}

#[test]
fn sign_in_shows_the_code_and_cancel_stops_it() {
    let (mut s, v) = (Surface::new(), plus());
    on_the_tab(&mut s, &v);
    assert!(shows(&s, &v, "NI ACCOUNT") && shows(&s, &v, "SIGN IN"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_7").is_empty(), "no account to sign out");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::Ni(NiAsk::SignIn)]);
    let v = waiting();
    for t in ["ABCD-EFGH", "ni.de/auth", "CANCEL", "Waiting for you to approve the code"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert!((480..960).any(|x| s.picture(&v)[150 * 960 + x] == [255, 255, 255, 255]), "its QR code");
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::Ni(NiAsk::Cancel)]);
}

#[test]
fn signed_in_it_lists_the_products_and_signs_out() {
    let (mut s, v) = (Surface::new(), done());
    on_the_tab(&mut s, &v);
    for t in ["owner@example.com", "Product 1", "Product 7", "Activated", "ACTIVATE", "SIGN OUT"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert!(!shows(&s, &v, "Product 9"));
    s.event(&Event::Wheel(5), &v, Instant::now());
    assert!(shows(&s, &v, "Product 9") && !shows(&s, &v, "Product 1"), "scrolled to the end: {:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_7"), [Action::Ni(NiAsk::SignOut)]);
}

#[test]
fn once_activated_it_offers_to_restart_deckard() {
    let (mut s, mut v) = (Surface::new(), done());
    on_the_tab(&mut s, &v);
    assert!(!shows(&s, &v, "RESTART"), "activated before this start: nothing to restart for");
    v.ni.restart = true;
    assert!(shows(&s, &v, "RESTART") && !shows(&s, &v, "ACTIVATE"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::Ni(NiAsk::Restart)]);
}

#[test]
fn elsewhere_native_access_does_it() {
    let (mut s, v) = (Surface::new(), view());
    on_the_tab(&mut s, &v);
    assert!(shows(&s, &v, "On a computer, Native Access activates them"), "{:?}", s.screen_text(&v));
    assert!(press(&mut s, &v, "BUTTON_SCREEN_8").is_empty());
}

/// The tab to `DECKARD_RENDER_DIR` (`--ignored`; to look at).
#[test]
#[ignore]
fn render_ni_account() {
    let Ok(dir) = std::env::var("DECKARD_RENDER_DIR").map(std::path::PathBuf::from) else { return };
    let mut s = Surface::new();
    on_the_tab(&mut s, &plus());
    for (v, name) in [(plus(), "ni-start.png"), (waiting(), "ni-code.png"), (done(), "ni-done.png")] {
        let mut e = png::Encoder::new(std::fs::File::create(dir.join(name)).unwrap(), 960, 272);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&s.picture(&v).concat()).unwrap();
    }
}
