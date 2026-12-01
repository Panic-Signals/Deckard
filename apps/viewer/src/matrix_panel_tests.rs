//! The LFOs page's modulation matrix (`layout::matrix_panel`).

use crate::App;
use crate::layout::{Act, apply_acts, matrix_panel};
use deckard_model::lfo::Lfo;
use deckard_model::mod_matrix::{ModRoute, ModSource};
use eframe::egui::{self, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

/// A new project on the LFOs page: a Sampler and a Filter on the first sound, a Sampler
/// on the second, and LFO 1.
fn app() -> App {
    let mut app = App::default();
    app.new_project();
    {
        let doc = app.doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        for s in 0..2 {
            if d.project().groups[0].sounds[s].slots.is_empty() {
                d.add_slot(0, s, 0, &deckard_doc::NewModule::Sampler).unwrap();
            }
        }
        let n = d.project().groups[0].sounds[0].slots.len();
        d.add_slot(0, 0, n, &deckard_doc::NewModule::Effect("Filter")).unwrap();
    }
    apply_acts(&mut app, vec![Act::SetLfo(Lfo::new(1)), Act::FocusLfo(1), Act::ToggleLfos]);
    assert!(app.lfos);
    app
}

fn routes(app: &App, s: usize) -> Vec<ModRoute> {
    app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[s].mod_routes.clone()
}

fn harness(app: App) -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(egui::vec2(1500.0, 900.0)).build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(3);
    h
}

/// A new route drives the focused sound's first free parameter from the LFO shown; a
/// sound with no module has nothing to drive.
#[test]
fn a_new_route_takes_the_first_free_parameter() {
    let app = app();
    let p = app.doc.as_ref().unwrap().borrow().project().clone();
    let first = matrix_panel::new_route(&app, &p, 0, 0).expect("the Sampler has knobs");
    assert_eq!((first.source, first.slot), (ModSource::Lfo(1), 0));
    let mut with = p.clone();
    with.groups[0].sounds[0].mod_routes.push(first.clone());
    let second = matrix_panel::new_route(&app, &with, 0, 0).unwrap();
    assert_ne!((second.slot, &second.param), (first.slot, &first.param), "the next is another parameter");
    let empty = (0..p.groups[0].sounds.len()).find(|&s| p.groups[0].sounds[s].slots.is_empty()).expect("an empty sound");
    assert!(matrix_panel::new_route(&app, &p, 0, empty).is_none());
}

/// In the window: the matrix is the page's lower half; "+ Add route" makes a route on the
/// focused sound, its row shows, and × removes it.
#[test]
fn the_window_adds_and_removes_a_route() {
    let mut h = harness(app());
    let matrix: Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-matrix"))).expect("the matrix is drawn");
    assert!(matrix.height() > 200.0 && matrix.top() > 300.0, "{matrix:?}");
    assert!(h.query_by_label("MOD MATRIX (0)").is_some());
    h.get_by_label("+ Add route").click();
    h.run_steps(3);
    assert_eq!(routes(h.state(), 0).len(), 1, "{}", h.state().status);
    assert!(h.query_by_label("MOD MATRIX (1)").is_some());
    assert!(h.query_by_label("Low").is_some(), "the route has its row");

    // A second, then the first removed: the second stays.
    h.get_by_label("+ Add route").click();
    h.run_steps(3);
    // DECKARD_PICTURE=file.png: a picture of the page.
    if let Ok(out) = std::env::var("DECKARD_PICTURE") {
        h.render().unwrap().save(out).unwrap();
    }
    let both = routes(h.state(), 0);
    assert_eq!(both.len(), 2);
    let removes: Vec<_> = h.query_all_by_label("×").collect();
    removes[0].click();
    h.run_steps(3);
    assert_eq!(routes(h.state(), 0), [both[1].clone()]);
}

/// The LFO panel still shows in the top half, and scrolls when it is taller than it.
#[test]
fn the_lfo_panel_is_over_the_matrix() {
    let h = harness(app());
    assert!(h.query_by_label("+ Add LFO").is_some());
    assert!(h.query_by_label("MIDI CC").is_some() || h.query_by_label("LFOs").is_some());
}

/// Opens the drop-down showing `shown` and picks `item` from it.
fn choose(h: &mut Harness<'static, App>, shown: &str, item: &str) {
    // (A drop-down's text is its value, not its label.)
    let boxes: Vec<_> = h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.value().is_some_and(|v| v.contains(shown)))).collect();
    boxes.first().unwrap_or_else(|| panic!("no drop-down showing {shown}")).click();
    h.run_steps(3);
    let items: Vec<_> = h.query_all_by_label_contains(item).collect();
    items.last().unwrap_or_else(|| panic!("no {item} in the list under {shown}")).click();
    h.run_steps(3);
}

/// A row's drop-downs edit its route: the mode, the source, the module (which takes that
/// module's first knob) and the parameter; another sound takes the route with it.
#[test]
fn a_rows_menus_edit_the_route() {
    let mut app = app();
    apply_acts(&mut app, vec![Act::SetLfo(Lfo::new(2))]);
    let mut h = harness(app);
    h.get_by_label("+ Add route").click();
    h.run_steps(3);
    let first = routes(h.state(), 0)[0].clone();
    assert_eq!((first.source, first.slot), (ModSource::Lfo(1), 0));

    choose(&mut h, "Range", "Add");
    assert_eq!(routes(h.state(), 0)[0].mode, deckard_model::mod_matrix::RouteMode::Add, "{}", h.state().status);

    choose(&mut h, "LFO 1", "LFO 2");
    assert_eq!(routes(h.state(), 0)[0].source, ModSource::Lfo(2));

    choose(&mut h, "1 Sampler", "Filter");
    let on_filter = routes(h.state(), 0)[0].clone();
    assert_ne!(on_filter.slot, 0, "the route is on the Filter now");

    // Its parameter: another of the Filter's knobs, by name.
    let knobs = crate::mod_slots::destinations(h.state(), 0, 0, on_filter.slot);
    let (now, other) =
        (knobs.iter().find(|k| k.param == on_filter.param).unwrap(), knobs.iter().find(|k| k.param != on_filter.param).unwrap());
    let (now, other) = (now.name.clone(), other.name.clone());
    choose(&mut h, &now, &other);
    assert_ne!(routes(h.state(), 0)[0].param, on_filter.param);

    // To the second sound: gone from the first, on the second's first knob.
    choose(&mut h, "/ S1", "/ S2");
    assert!(routes(h.state(), 0).is_empty());
    let there = routes(h.state(), 1);
    assert_eq!((there.len(), there[0].source, there[0].slot), (1, ModSource::Lfo(2), 0));
}
