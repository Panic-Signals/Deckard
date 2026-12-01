//! The playhead in an LFO's picture, in the panel and on the controller.

use crate::App;
use crate::layout::{Act, apply_acts};
use deckard_model::lfo::{Lfo, PLAYHEAD};
use eframe::egui::{self, Pos2};
use egui_kittest::Harness;

fn app() -> App {
    let mut app = App::default();
    app.new_project();
    apply_acts(&mut app, vec![Act::SetLfo(Lfo::new(1)), Act::SetLfo(Lfo { env: true, ..Lfo::new(2) }), Act::FocusLfo(1)]);
    app
}

/// The controller's picture has one mark, the playhead, and the wave there is the LFO's
/// value now; an envelope's has none.
#[test]
fn the_controllers_picture_has_a_playhead() {
    let app = app();
    let views = app.lfo_views(true);
    assert_eq!(views[0].marks, [PLAYHEAD]);
    let l = Lfo::new(1);
    // (The clock moved on a little between the two readings.)
    let now = app.lfo_cycles_now(&l, 120.0);
    let at = views[0].points[(views[0].points.len() as f32 * PLAYHEAD) as usize];
    assert!((at - l.picture_value(now)).abs() < 0.05, "{at} vs {}", l.picture_value(now));
    assert!(views[1].marks.is_empty());
}

/// In the panel the playhead stands at the picture's middle, and the dot on it moves
/// with the wave.
#[test]
fn the_panel_draws_the_playhead() {
    let mut app = app();
    apply_acts(&mut app, vec![Act::ToggleLfos]);
    let mut h = Harness::builder().with_size(egui::vec2(1500.0, 900.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(3);
    let at = |h: &Harness<'static, App>| h.ctx.data(|d| d.get_temp::<Pos2>(egui::Id::new("deckard-lfo-playhead"))).expect("a playhead");
    let first = at(&h);
    assert!((700.0..1000.0).contains(&first.x), "in the middle of the picture: {first:?}");
    std::thread::sleep(std::time::Duration::from_millis(120));
    h.run_steps(2);
    let later = at(&h);
    assert_eq!(later.x, first.x, "the playhead stays");
    assert_ne!(later.y, first.y, "the wave moves through it");
}
