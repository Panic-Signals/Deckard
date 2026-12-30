//! Pictures of the on-screen MK3's panel, rendered headless: `cargo test -p deckard --bin
//! deckard -- --ignored mk3_panel_shots` writes them to `$DECKARD_SHOTS` (else the
//! temporary folder).
//!
//! Two kinds of frame. A hand-built one names every LED it sets, so a picture is
//! evidence about the painter alone: the strip's five colours, the wheel's four dots lit,
//! the caps at each level. A live one comes from the app's own controller layer, so a
//! picture is evidence about what the user actually sees — which page lights the wheel's
//! dots and which does not.
//!
//! Both are needed. A painter test cannot see a dot that no script lights, and a live
//! picture cannot see a light the painter would draw wrong on a page nobody visits.

use std::path::PathBuf;

use eframe::egui;
use egui_kittest::Harness;

use crate::mk3_io::PadRoute;
use crate::mk3_layout;
use crate::onscreen_mk3::Host;
use deckard_mk3::leds::Leds;
use deckard_model::pad_touch::PadTouch;

/// Where the pictures go: `$DECKARD_SHOTS`, else a folder of this process's own — two
/// worktrees, or two sessions on one machine, must not overwrite each other's evidence.
fn dir() -> PathBuf {
    let d = std::env::var_os("DECKARD_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("deckard-panel-{}", std::process::id())));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The size the pictures are rendered at.
const SIZE: egui::Vec2 = egui::vec2(560.0, 900.0);

/// The scale the panel is drawn at in a picture: what the painter itself uses, not a copy of
/// the arithmetic, so a changed docking rule moves the crops with it instead of mis-framing
/// them silently. It is width-bound at [`SIZE`], which the crops rely on to place themselves
/// from the table's coordinates; a surface that stopped being width-bound would need the panel
/// rect rather than this.
fn scale() -> f32 {
    let s = crate::onscreen_mk3_paint::docked_scale(SIZE, crate::onscreen_mk3::surface_size());
    assert!(s <= SIZE.y / crate::onscreen_mk3::surface_size().y, "width binds at {SIZE:?}");
    s
}

/// The frame's lights, by hand: the strip's middle five segments, the wheel's four dots,
/// a few caps at each level. Palette bytes are colour index in the high six bits and the
/// shade in the low two (see `mk3_lights`).
fn lit(c: &mut Leds) {
    // A palette byte from a colour's index (1 is red … 17 is white), at the bright shade:
    // the index in the high six bits, the shade in the low two. White is index 17, which is
    // what the scripts pass; 16 is this palette's red.
    let colour = |index: u8| (index << 2) | 2;
    for (i, index) in [1u8, 3, 5, 7, 10].into_iter().enumerate() {
        c.set(&format!("LED_TS_{:02}", 11 + i), colour(index));
    }
    for name in ["LED_WHEEL_BUTTON_UP", "LED_WHEEL_BUTTON_LEFT", "LED_WHEEL_BUTTON_RIGHT", "LED_WHEEL_BUTTON_DOWN"] {
        c.set(name, colour(17));
    }
    c.set("LED_SCREEN_BUTTON_3", 0x7f);
    c.set("LED_SCREEN_BUTTON_4", 0x22);
    c.set("LED_SCREEN_BUTTON_5", 0x22);
    c.set("LED_SCREEN_BUTTON_7", 0x22);
    c.set("LED_SCREEN_BUTTON_8", 0x7f);
    c.set("LED_GROUP_A", colour(1));
    c.set("LED_GROUP_B", colour(10));
    c.set("LED_PAD_1", colour(1));
    c.set("LED_PAD_2", (7 << 2) | 3);
    c.set("LED_TRANSPORT_PLAY", 0x7f);
}

pub(crate) fn frame() -> crate::Mk3Out {
    let mut leds = Leds::default();
    lit(&mut leds);
    crate::Mk3Out {
        route: PadRoute {
            play: true,
            resume_on: None,
            group: 0,
            keys: None,
            chords: None,
            velocity: None,
            scaling: 0,
            fixed: 100,
            touches: [PadTouch::default(); 16],
            base_keys: [crate::mk3_io::PAD_PITCH; 16],
        },
        leds,
        screens: Some((1, crate::mk3_io::ScreenFrame::Pixels(std::sync::Arc::new(vec![[9, 9, 9, 255]; 960 * 272])))),
        turns: Vec::new(),
    }
}

pub(crate) fn host() -> Host {
    let mut host = Host::default();
    host.open = true;
    crate::mk3_sink::Mk3Sink::show(&mut host, &frame());
    host
}

/// The panel fed by the app's own layer, after pressing `presses` on it: the lights a
/// session really shows.
fn live(presses: &[&'static str]) -> Host {
    let mut app = crate::App::default();
    app.new_project();
    let mut requests = Vec::new();
    for name in presses {
        app.mk3_events(vec![deckard_mk3::Event::Button(name, true), deckard_mk3::Event::Button(name, false)], &mut requests);
    }
    let out = app.mk3_events(Vec::new(), &mut requests);
    let mut host = Host::default();
    host.open = true;
    crate::mk3_sink::Mk3Sink::show(&mut host, &out);
    host
}

/// The panel at a size a docked window gives it, then `crop` of it.
pub(crate) fn shot(name: &str, host: Host, crop: Option<(u32, u32, u32, u32)>) {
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

/// The jog and the wheel's four dots with a margin, at the docked scale: the material,
/// the concentricity and the lights in one picture.
fn jog_crop() -> (u32, u32, u32, u32) {
    let scale = scale();
    let jog = mk3_layout::control("jog").expect("the jog").rect;
    let (pad, c) = (24.0, jog.center());
    (
        ((c.x - jog.width() / 2.0 - pad) * scale) as u32,
        ((c.y - jog.height() / 2.0 - pad) * scale) as u32,
        ((jog.width() + 2.0 * pad) * scale) as u32,
        ((jog.height() + 2.0 * pad) * scale) as u32,
    )
}

/// The whole surface, docked as the window docks it.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_whole() {
    shot("panel.png", host(), None);
}

/// The jog against the lights the painter is supposed to honour: all four dots white.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_jog() {
    shot("jog.png", host(), Some(jog_crop()));
}

/// The eight knobs with a margin, for the material the jog has to match.
fn knobs_crop() -> (u32, u32, u32, u32) {
    let scale = scale();
    let first = mk3_layout::control("knob1").expect("knob 1").rect;
    let last = mk3_layout::control("knob8").expect("knob 8").rect;
    let margin = 12.0;
    (
        ((first.min.x - margin) * scale) as u32,
        ((first.min.y - margin) * scale) as u32,
        ((last.max.x - first.min.x + 2.0 * margin) * scale) as u32,
        ((first.height() + 2.0 * margin) * scale) as u32,
    )
}

/// The eight knobs, for the material the jog has to match.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_knobs() {
    shot("knobs.png", host(), Some(knobs_crop()));
}

/// A knob mid-turn: a drag of several steps, then 90 ms of the light travelling, so the picture
/// catches the head off its start and the trail behind it. A picture at age zero would show a
/// stationary dot at twelve o'clock and prove nothing about the chase.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_turn() {
    let mut host = host();
    let at = mk3_layout::control("knob4").expect("knob 4").rect.center();
    host.panel.pointer_down(0, at, None);
    host.panel.pointer_move(0, at + egui::vec2(0.0, -80.0));
    std::thread::sleep(std::time::Duration::from_millis(90));
    shot("turn.png", host, Some(knobs_crop()));
}

/// The same knob nudged slowly: 2 px every 25 ms for 300 ms, the gesture a trail must render as a
/// stub. Paired with `turn.png` (one 80 px move), the two pictures are the whole claim that the
/// trail's length follows the hand.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_turn_nudge() {
    let mut host = host();
    let at = mk3_layout::control("knob4").expect("knob 4").rect.center();
    host.panel.pointer_down(0, at, None);
    for i in 1..=12 {
        std::thread::sleep(std::time::Duration::from_millis(25));
        host.panel.pointer_move(0, at + egui::vec2(0.0, -2.0 * i as f32));
    }
    shot("turn-nudge.png", host, Some(knobs_crop()));
}

/// The same drag 220 ms in: a second frame of the chase, so two pictures say whether the light
/// travels. One picture cannot.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_turn_later() {
    let mut host = host();
    let at = mk3_layout::control("knob4").expect("knob 4").rect.center();
    host.panel.pointer_down(0, at, None);
    host.panel.pointer_move(0, at + egui::vec2(0.0, -80.0));
    std::thread::sleep(std::time::Duration::from_millis(220));
    shot("turn-later.png", host, Some(knobs_crop()));
}

/// The strip and its dot row, the family the wheel's dots are supposed to be.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_strip() {
    let scale = scale();
    let strip = mk3_layout::control("strip").expect("the strip").rect;
    shot(
        "strip.png",
        host(),
        Some((
            (strip.min.x * scale) as u32,
            ((strip.min.y - 30.0) * scale) as u32,
            (strip.width() * scale) as u32,
            ((strip.height() + 46.0) * scale) as u32,
        )),
    );
}

/// The jog on a live session's first page: no script lights the wheel here, so the four
/// dots should read as the strip does with nothing touched — moulding, not dark holes.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_live_jog() {
    shot("jog-live.png", live(&[]), Some(jog_crop()));
}

/// The wheel mid-turn: the same light the knobs show, on the bigger disc.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_jog_turn() {
    let mut host = host();
    let jog = mk3_layout::control("jog").expect("the jog").rect;
    let at = jog.center() + egui::vec2(jog.width() * 0.3, jog.height() * 0.3);
    host.panel.pointer_down(0, at, None);
    host.panel.pointer_move(0, at + egui::vec2(0.0, -40.0));
    std::thread::sleep(std::time::Duration::from_millis(120));
    shot("jog-turn.png", host, Some(jog_crop()));
}

/// The same after SETTINGS, whose tabs light the wheel's right dot: a live frame's light
/// reaching the wheel, not just a hand-built one.
#[test]
#[ignore = "writes pictures"]
fn mk3_panel_live_settings_jog() {
    shot("jog-settings.png", live(&["BUTTON_SETTINGS"]), Some(jog_crop()));
}
