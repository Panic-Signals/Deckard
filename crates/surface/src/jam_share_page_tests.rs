//! Settings ▸ VIRTUAL JAM on the controller: the Jam's page shared with a tablet or phone,
//! joined with the QR code on the right display.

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

/// A pattern as large as an address's QR code (45 modules, its quiet zone 4).
fn pattern() -> Arc<Vec<String>> {
    let dark = |x: usize, y: usize| (4..41).contains(&x) && (4..41).contains(&y) && (x * 7 + y * 3) % 5 < 2 || (x, y) == (4, 4);
    Arc::new((0..45).map(|y| (0..45).map(|x| if dark(x, y) { '1' } else { '0' }).collect()).collect())
}

fn shared(connected: usize) -> View {
    let mut v = view();
    v.jam_share = JamShareView {
        on: true,
        address: "192.168.1.82:8787".into(),
        code: "482 916".into(),
        connected,
        qr: pattern(),
        note: String::new(),
    };
    v
}

/// SETTINGS, then the second row's second tab.
fn on_the_tab(s: &mut Surface, v: &View) {
    press(s, v, "BUTTON_SETTINGS");
    press(s, v, "BUTTON_WHEEL_DOWN");
    press(s, v, "BUTTON_WHEEL_RIGHT");
}

#[test]
fn start_shares_the_jam_and_stop_ends_it() {
    let (mut s, v) = (Surface::new(), view());
    on_the_tab(&mut s, &v);
    assert!(shows(&s, &v, "VIRTUAL JAM") && shows(&s, &v, "START"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::JamShare(true)]);
    let v = shared(0);
    assert!(shows(&s, &v, "STOP"), "{:?}", s.screen_text(&v));
    assert_eq!(press(&mut s, &v, "BUTTON_SCREEN_8"), [Action::JamShare(false)]);
}

#[test]
fn shared_it_shows_how_to_join_and_who_has() {
    let (mut s, v) = (Surface::new(), shared(0));
    on_the_tab(&mut s, &v);
    for t in ["192.168.1.82:8787", "482 916", "Waiting for a tablet or phone"] {
        assert!(shows(&s, &v, t), "{t}: {:?}", s.screen_text(&v));
    }
    assert!(shows(&s, &shared(1), "1 connected"));
    assert!(shows(&s, &shared(2), "2 connected"));
    let mut v = shared(0);
    (v.wifi.available, v.wifi.hotspot) = (true, true);
    (v.wifi.hotspot_name, v.wifi.hotspot_password) = ("DECKARD Plus".into(), "Tape-1234".into());
    assert!(shows(&s, &v, "DECKARD Plus") && shows(&s, &v, "Tape-1234"), "the hotspot to join first");
}

/// Every module of the code is on the right display, square, black on white in every theme.
#[test]
fn the_code_is_drawn_whole() {
    let (mut s, v) = (Surface::new(), shared(0));
    on_the_tab(&mut s, &v);
    let px = s.picture(&v);
    let at = |x: usize, y: usize| px[y * 960 + x];
    let (white, black) = ([255, 255, 255, 255], [0, 0, 0, 255]);
    let top = (0..272).find(|&y| (480..960).filter(|&x| at(x, y) == white).count() >= 135).expect("a white square");
    let left = (480..960).find(|&x| at(x, top) == white).unwrap();
    let side = (left..960).take_while(|&x| at(x, top) == white).count();
    let scale = side / 45;
    assert!(side % 45 == 0 && scale >= 4, "{side} pixels: a whole number each, large enough to scan");
    assert!(top + side <= 272);
    for (y, row) in pattern().iter().enumerate() {
        for (x, m) in row.bytes().enumerate() {
            let want = if m == b'1' { black } else { white };
            for (dx, dy) in [(0, 0), (scale - 1, scale - 1)] {
                assert_eq!(at(left + x * scale + dx, top + y * scale + dy), want, "module {x}, {y}");
            }
        }
    }
}

#[test]
fn with_no_network_it_says_where_to_join_one() {
    let mut v = shared(0);
    v.jam_share = JamShareView { on: true, note: "No network: join one, or make one, on the WI-FI tab".into(), ..Default::default() };
    let mut s = Surface::new();
    on_the_tab(&mut s, &v);
    assert!(shows(&s, &v, "No network: join one, or make one, on the WI-FI tab"), "{:?}", s.screen_text(&v));
}

/// The tab to `DECKARD_RENDER_DIR` (`--ignored`; to look at).
#[test]
#[ignore]
fn render_jam_share() {
    let Ok(dir) = std::env::var("DECKARD_RENDER_DIR").map(std::path::PathBuf::from) else { return };
    let mut s = Surface::new();
    let mut v = shared(1);
    (v.wifi.hotspot, v.wifi.hotspot_name, v.wifi.hotspot_password) = (true, "DECKARD Plus".into(), "Tape-1234".into());
    on_the_tab(&mut s, &v);
    for (v, name) in [(view(), "jam-off.png"), (v, "jam-on.png")] {
        let mut e = png::Encoder::new(std::fs::File::create(dir.join(name)).unwrap(), 960, 272);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&s.picture(&v).concat()).unwrap();
    }
}
