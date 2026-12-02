//! Pictures of the on-screen Jam's panel, rendered headless: `cargo test -p deckard --bin
//! deckard -- --ignored jam_panel_shots` writes them to `$DECKARD_SHOTS` (else a folder of this
//! process's own).
//!
//! The Jam's wheel is drawn with the MK3's knob material and the same travelling turn light, so its
//! picture is the evidence that the two panels agree: one knob, and one kind of light, both places.

use std::path::PathBuf;

use eframe::egui;
use egui_kittest::Harness;

use crate::jam_layout;
use crate::onscreen_jam::Host;
use deckard_jam::deckard::leds::Leds;

fn dir() -> PathBuf {
    let d = std::env::var_os("DECKARD_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("deckard-jam-{}", std::process::id())));
    std::fs::create_dir_all(&d).unwrap();
    d
}

const SIZE: egui::Vec2 = egui::vec2(700.0, 760.0);

/// The scale the panel is drawn at in a picture: the painter's own, so a changed docking rule moves
/// the crops with it.
fn scale() -> f32 {
    let s = crate::onscreen_jam_paint::docked_scale(SIZE, crate::onscreen_jam::surface_size());
    assert!(s <= SIZE.y / crate::onscreen_jam::surface_size().y, "width binds at {SIZE:?}");
    s
}

fn host() -> Host {
    host_with(&Leds::default())
}

/// A panel showing a frame: the lights the app would hand it.
fn host_with(leds: &Leds) -> Host {
    let mut host = Host::default();
    host.open = true;
    host.show(leds);
    host
}

/// The transport row lit as a session lights it: PLAY green, REC red at full, and a few white
/// buttons at the levels the scripts use, so the picture says whether a lit button reads as lit.
fn playing() -> Leds {
    let mut leds = Leds::default();
    for (name, byte) in [
        ("play", deckard_jam::deckard::leds::BRIGHT),
        ("rec", deckard_jam::deckard::leds::BRIGHT),
        ("shift", deckard_jam::deckard::leds::BRIGHT),
        ("notes", deckard_jam::deckard::leds::DIM),
        ("lock", deckard_jam::deckard::leds::BRIGHT),
        ("in", deckard_jam::deckard::leds::BRIGHT),
    ] {
        leds.set(name, byte);
    }
    leds
}

fn shot(name: &str, host: Host, crop: Option<(u32, u32, u32, u32)>) {
    let mut h = Harness::builder().with_size(SIZE).with_step_dt(1.0 / 60.0).build_ui_state(|ui, host: &mut Host| host.ui(ui), host);
    h.run_steps(6);
    let img = h.render().unwrap();
    let img = match crop {
        Some((x, y, w, ht)) => image::imageops::crop_imm(&img, x, y, w, ht).to_image(),
        None => img,
    };
    let path = dir().join(name);
    img.save(&path).unwrap();
    println!("{}", path.display());
}

/// The wheel with a margin, at the docked scale.
fn wheel_crop() -> (u32, u32, u32, u32) {
    let scale = scale();
    let wheel = jam_layout::control("BUTTON_WHEEL").expect("the wheel").rect;
    let pad = 12.0;
    let c = wheel.center();
    (
        ((c.x - wheel.width() / 2.0 - pad) * scale) as u32,
        ((c.y - wheel.height() / 2.0 - pad) * scale) as u32,
        ((wheel.width() + 2.0 * pad) * scale) as u32,
        ((wheel.height() + 2.0 * pad) * scale) as u32,
    )
}

/// The four-way pad with two keys lit: the bar is the arrow, and it lights.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_dpad() {
    let mut leds = Leds::default();
    for (name, byte) in [("dpad_up", deckard_jam::deckard::leds::BRIGHT), ("dpad_left", deckard_jam::deckard::leds::BRIGHT / 2)] {
        leds.set(name, byte);
    }
    let pad = jam_layout::control("BUTTON_DPAD_UP").expect("the pad").rect;
    let scale = scale();
    let crop = (
        ((pad.min.x - 20.0) * scale) as u32,
        ((pad.min.y - 20.0) * scale) as u32,
        ((pad.width() * 3.6 + 40.0) * scale) as u32,
        ((pad.height() * 2.4 + 40.0) * scale) as u32,
    );
    shot("jam-dpad.png", host_with(&leds), Some(crop));
}

/// The two VU meters at different levels: the left three quarters up, the right empty.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_meters() {
    // The byte the app actually sends: `light_meters` in `maschine_jam`'s main.lua counts segments and
    // writes 1 for each lit one, so a frame of `1`s is the frame the panel really draws. A `BRIGHT`
    // here would hide exactly the bug this picture is for.
    let mut leds = Leds::default();
    for led in 1..=6 {
        leds.buttons[1 + deckard_jam::map::METER_LEDS + (led - 1)] = 1;
    }
    shot("jam-meters.png", host_with(&leds), None);
}

/// The transport row lit: the colours and the contrast a session shows.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_lit() {
    shot("jam-lit.png", host_with(&playing()), None);
}

/// The whole panel.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_whole() {
    shot("jam.png", host(), None);
}

/// The wheel at rest: the MK3's knob material, on the Jam.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_wheel() {
    shot("jam-wheel.png", host(), Some(wheel_crop()));
}

/// The wheel mid-turn: a drag of several clicks, then 90 ms of the light travelling, so the picture
/// catches the head off its start and the trail behind it.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_wheel_turn() {
    let mut host = host();
    let wheel = jam_layout::control("BUTTON_WHEEL").expect("the wheel").rect;
    host.panel.pointer_down(0, wheel.center());
    host.panel.pointer_move(0, wheel.center() + egui::vec2(0.0, -60.0));
    std::thread::sleep(std::time::Duration::from_millis(90));
    shot("jam-wheel-turn.png", host, Some(wheel_crop()));
}

/// One white cap at three levels — off, dim, bright — side by side, as three pictures of the same
/// button. Brightness has to be ordered by the level and nothing else: this is the picture that caught
/// a dim light reading brighter than a bright one, because the white single's own byte is darker than
/// the cap it lights.
#[test]
#[ignore = "writes pictures"]
fn jam_panel_cap_levels() {
    for (name, byte) in [
        ("song-off.png", deckard_jam::deckard::leds::OFF),
        ("song-dim.png", deckard_jam::deckard::leds::DIM),
        ("song-bright.png", deckard_jam::deckard::leds::BRIGHT),
    ] {
        let mut leds = Leds::default();
        leds.set("song", byte);
        let r = jam_layout::control("BUTTON_SONG").expect("song").rect;
        let scale = scale();
        let crop = (
            ((r.min.x - 6.0) * scale) as u32,
            ((r.min.y - 12.0) * scale) as u32,
            ((r.width() + 12.0) * scale) as u32,
            ((r.height() + 18.0) * scale) as u32,
        );
        shot(name, host_with(&leds), Some(crop));
    }
}

/// A meter's peak pip is red in the pixels, not only in the decode: the top segment of each bar
/// lights `#FF423E` and the ones under it white, with every byte the scripts send being the same `1`.
/// (One pip, as the glass has it — two read as a pair of lights rather than as a peak.)
///
/// The colour is the hardware's, so a picture is the evidence that the panel knows it — the decode test
/// in [`crate::jam_lights_tests`] guards the arithmetic and this one guards the paint.
#[test]
#[ignore = "renders: a picture is the evidence, run with --ignored"]
fn the_meter_s_peak_pips_are_red_in_the_picture() {
    use deckard_jam::deckard::leds::{BRIGHT, Leds};

    let mut leds = Leds::default();
    let base = 1 + deckard_jam::map::METER_LEDS;
    for led in 0..deckard_jam::map::METER_HEIGHT {
        leds.buttons[base + led] = BRIGHT;
    }
    let mut host = Host::default();
    host.open = true;
    host.show(&leds);
    let mut h = Harness::builder()
        .with_size(crate::onscreen_jam::surface_size())
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, host: &mut Host| host.ui(ui), host);
    h.run_steps(6);
    let img = h.render().expect("render");
    let (rect, scale) = h.state().drawn.expect("the panel drew");
    let mst = jam_layout::control("BUTTON_MST").expect("mst").rect;
    let grp = jam_layout::control("BUTTON_GRP").expect("grp").rect;
    let bar = crate::onscreen_jam_paint::meter_bars(mst, grp)[0];
    let pixel = |t: egui::Pos2| {
        let p = rect.min + egui::vec2(t.x * scale, t.y * scale);
        let [r, g, b, _] = img.get_pixel(p.x as u32, p.y as u32).0;
        (r, g, b)
    };
    let segments = crate::onscreen_jam_paint::meter_segments(bar);
    for (at, segment) in segments.iter().enumerate() {
        let (r, g, b) = pixel(segment.center());
        let peak = at < crate::jam_lights::METER_RED_FROM_TOP;
        match peak {
            true => assert!(r > 200 && g < 120 && b < 120, "segment {at} is a red peak: {r},{g},{b}"),
            false => assert!(r > 190 && g > 190 && b > 190, "segment {at} is a white face: {r},{g},{b}"),
        }
    }
}

/// The corner grip in context: three ribs in the moulding, brightened while hovered.
#[test]
#[ignore = "renders: a picture is the evidence, run with --ignored"]
fn the_corner_grip_is_visible_in_the_moulding() {
    use deckard_jam::deckard::leds::Leds;

    let mut host = Host::default();
    host.open = true;
    host.own_window = true;
    host.show(&Leds::default());
    let surface = crate::onscreen_jam::surface_size();
    let mut h = Harness::builder().with_size(surface).with_step_dt(1.0 / 60.0).build_ui_state(|ui, host: &mut Host| host.ui(ui), host);
    h.run_steps(6);
    let img = h.render().expect("render");
    let (rect, scale) = h.state().drawn.expect("the panel drew");
    let glyph = crate::jam_window::grip_glyph(rect, scale);
    let at = |t: egui::Pos2| {
        let p = rect.min + egui::vec2(t.x * scale, t.y * scale);
        img.get_pixel(p.x as u32, p.y as u32).0
    };
    // The glyph's ink against the moulding it sits in: the ribs must be lighter, or there is nothing
    // to see.
    let mut lightest = 0u8;
    for x in 0..(glyph.width() * scale) as u32 {
        for y in 0..(glyph.height() * scale) as u32 {
            let p = rect.min + (glyph.min.to_vec2() * scale) + egui::vec2(x as f32, y as f32);
            let [r, _, _, _] = img.get_pixel(p.x as u32, p.y as u32).0;
            lightest = lightest.max(r);
        }
    }
    // The moulding below the glyph, between it and the window's edge.
    let moulding = at(egui::pos2(glyph.min.x + 2.0, glyph.max.y + 4.0))[0];
    assert!(lightest > moulding + 40, "the ribs read against the moulding: {lightest} vs {moulding}");
    // And nothing is drawn outside the patch: the rest of the moulding stays flat.
    let far = at(egui::pos2(glyph.min.x - 40.0, glyph.min.y));
    assert!(far[0] <= moulding + 12, "the corner mark is only in the corner: {far:?}");
}
