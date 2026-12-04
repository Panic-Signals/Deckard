//! An LFO's picture drawn as a tube draws it: the glow, and the smear of a wave that
//! travelled (`layout::lfo_trace`, the controller's `screen:trace`).

use crate::App;
use crate::layout::{Act, apply_acts};
use crate::surface_lfo::{Viewer, lfo_travel_at};
use deckard_model::lfo::{Lfo, Shape};
use eframe::egui;
use egui_kittest::Harness;
use std::time::{Duration, Instant};

/// A new project with a fast free sine on pad `FAST`, a slow stepped triangle on `SLOW`
/// and an envelope. (Each test has its own pads, so their travel is that test's alone.)
fn app<const FAST: u8, const SLOW: u8>() -> App {
    let mut app = App { output: Some(Err("no audio".into())), ..App::default() };
    app.new_project();
    let fast = Lfo { shape: Shape::Sine, sync: false, hz: 6.0, ..Lfo::new(FAST) };
    let slow = Lfo { shape: Shape::Triangle, sync: false, hz: 0.05, quantize: 8, ..Lfo::new(SLOW) };
    apply_acts(&mut app, vec![Act::SetLfo(fast), Act::SetLfo(slow), Act::SetLfo(Lfo { env: true, ..Lfo::new(11) }), Act::FocusLfo(FAST)]);
    app
}

/// Travel is what the wave moved since the same viewer drew it a frame ago: none at
/// first, none when it went back or was not on show, and each viewer counts for itself.
#[test]
fn travel_is_since_the_viewer_last_drew() {
    let t = Instant::now();
    let frame = |k: u64| t + Duration::from_millis(16 * k);
    assert_eq!(lfo_travel_at(Viewer::Window, 16, 4.0, frame(0)), 0.0, "the first time");
    assert_eq!(lfo_travel_at(Viewer::Window, 16, 4.5, frame(1)), 0.5);
    assert_eq!(lfo_travel_at(Viewer::Controller, 16, 4.75, frame(2)), 0.0, "the controller has not drawn it yet");
    assert_eq!(lfo_travel_at(Viewer::Window, 16, 1.0, frame(3)), 0.0, "a trigger restarted it");
    assert_eq!(lfo_travel_at(Viewer::Window, 16, 1.25, frame(4)), 0.25);
    assert_eq!(lfo_travel_at(Viewer::Window, 16, 9.0, frame(4) + Duration::from_secs(2)), 0.0, "it was not on show");
}

/// The controller's picture of a fast wave has a tall smear, all that passed in the
/// frame; a slow one's is hardly more than its line, and an envelope has none.
#[test]
fn the_controllers_picture_smears_a_fast_wave() {
    let app = app::<12, 13>();
    app.lfo_views(true);
    std::thread::sleep(Duration::from_millis(60));
    let views = app.lfo_views(true);
    let tall = |v: &deckard_surface::LfoView| v.lo.iter().zip(&v.hi).map(|(lo, hi)| hi - lo).sum::<f32>() / v.lo.len().max(1) as f32;
    let by = |pad: usize| views.iter().find(|v| v.pad == pad).unwrap();
    let (fast, slow, env) = (by(12), by(13), by(11));
    assert_eq!((fast.lo.len(), fast.hi.len()), (fast.points.len(), fast.points.len()));
    // (The picture is two seconds wide whatever the rate, so 60 ms and more is 0.03 of
    // it for both: what differs is how much wave passed.)
    assert!(fast.blur > 0.025 && slow.blur > 0.025, "{} and {}", fast.blur, slow.blur);
    assert!(tall(fast) > 0.3 && tall(slow) < 0.05, "{} and {}", tall(fast), tall(slow));
    assert!(env.lo.is_empty() && env.blur == 0.0);
}

/// The controller draws the wave with a glow: ink beyond the line itself, fading.
#[test]
fn the_controllers_wave_glows() {
    const FAST: u8 = 9;
    const SLOW: u8 = 10;
    let mut app = app::<FAST, SLOW>();
    apply_acts(&mut app, vec![Act::FocusLfo(SLOW)]);
    for (name, down) in [("BUTTON_SHIFT", true), ("BUTTON_SELECT", true), ("BUTTON_SELECT", false), ("BUTTON_SHIFT", false)] {
        let v = app.surface_view();
        for a in app.surface.event(&deckard_mk3::Event::Button(name, down), &v, Instant::now()) {
            app.surface_act(a);
        }
    }
    assert_eq!(app.surface.page(), "lfo");
    let px = app.surface.picture(&app.surface_view());
    assert_eq!(app.surface.error(), None);
    // A column of the wave's box (492..948 by 64..196) away from the playhead: how lit
    // each pixel is over the background.
    let lit = |x: usize, y: usize| {
        let (p, bg) = (px[y * 960 + x], px[60 * 960 + x]);
        (0..3).map(|c| (i32::from(p[c]) - i32::from(bg[c])).abs()).sum::<i32>()
    };
    let column: Vec<i32> = (60..200).map(|y| lit(600, y)).collect();
    let peak = *column.iter().max().unwrap();
    assert!(peak > 200, "the line: {peak}");
    let (bright, faint) = (column.iter().filter(|v| **v > peak * 3 / 4).count(), column.iter().filter(|v| **v > peak / 20).count());
    assert!(faint >= bright + 4, "a glow round the line: {bright} bright, {faint} lit");
    // DECKARD_PICTURE=file.png: both screens.
    if let Ok(out) = std::env::var("DECKARD_PICTURE") {
        for (pad, name) in [(SLOW, "slow"), (FAST, "fast")] {
            apply_acts(&mut app, vec![Act::FocusLfo(pad)]);
            app.surface.picture(&app.surface_view());
            std::thread::sleep(Duration::from_millis(40));
            let px = app.surface.picture(&app.surface_view());
            let img = image::RgbaImage::from_raw(960, 272, px.concat()).unwrap();
            img.save(format!("{out}-mk3-{name}.png")).unwrap();
        }
    }
}

/// The window draws the wave too, still and travelling, without a hitch.
#[test]
fn the_panel_draws_the_wave() {
    const FAST: u8 = 14;
    const SLOW: u8 = 15;
    let mut app = app::<FAST, SLOW>();
    apply_acts(&mut app, vec![Act::ToggleLfos]);
    let mut h = Harness::builder().with_size(egui::vec2(1500.0, 900.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    for pad in [SLOW, FAST] {
        apply_acts(h.state_mut(), vec![Act::FocusLfo(pad)]);
        h.run_steps(2);
        std::thread::sleep(Duration::from_millis(16));
        h.run_steps(1);
        assert!(h.ctx.data(|d| d.get_temp::<egui::Pos2>(egui::Id::new("deckard-lfo-playhead"))).is_some());
        if let Ok(out) = std::env::var("DECKARD_PICTURE") {
            h.render().unwrap().save(format!("{out}-window-{pad}.png")).unwrap();
        }
    }
}
