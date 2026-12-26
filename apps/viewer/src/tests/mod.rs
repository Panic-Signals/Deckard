//! The window driven with simulated mouse input (egui_kittest).
use super::*;
use deckard_model::Dim;
use deckard_model::Note;
use egui::{Event, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

mod audio_takes;
mod controller_pages;
mod controller_rename;
mod dialogs_and_menus;
mod ideas_and_panels;
mod ideas_grid;
mod key_scale;
mod layers_ui;
mod loop_handles;
mod menus_and_project;
mod pattern_editor;
mod plugin_menu;
mod rows_and_keys;
mod sampling_editor;
mod scale_fold;
mod scrolling_sampler;
mod small_screen;
mod song_coverage;
mod sound_move;
mod stems;
mod tribe;
mod window_and_transport;

const PROJECT: &str = "/Users/Shared/Velvet Lounge Library/Projects/Cloud 9 Vibes.mxprj";

/// How long a test on the real audio output waits for what it's waiting for. It goes
/// on as soon as that happens, so this only has to outlast a busy machine, where the
/// song can take seconds to get going.
const AUDIO_PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// Wait for what the audio thread publishes to catch up with what was sent to it:
/// until then, the playhead is still the last engine's.
fn published(app: &App) {
    let wait = std::time::Instant::now();
    while !matches!(&app.output, Some(Ok(out)) if out.is_current()) && wait.elapsed() < AUDIO_PATIENCE {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

pub(super) fn harness(scripts: bool, song_view: bool) -> Option<Harness<'static, App>> {
    let path = std::env::var("DECKARD_TEST_PROJECT").unwrap_or_else(|_| PROJECT.into());
    if !Path::new(&path).exists() {
        eprintln!("{path} not found; skipping");
        return None;
    }
    let scripts = scripts.then(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../out/ni-res")).filter(|p| p.exists());
    let mut app =
        App { scripts, model: "M3".into(), show_controller: true, follow: true, grid: PPQ / 4, prop_set: 1, ..Default::default() };
    // (Maschine's scripts when asked for: a new install runs DECKARD's own layer.)
    if app.scripts.is_some() {
        app.settings.controller = settings::ControllerChoice::Automatic;
    }
    app.open(Path::new(&path));
    Some(harness_of(app, song_view))
}

/// Click the entry `label` of an open menu. A menu's list scrolls inside the window,
/// so an entry past its end is brought into view first.
pub(crate) fn click_in_menu(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(label).click();
}

/// [`harness`] on a new project (one group of 16 empty sounds, one scene), so the
/// test runs anywhere, CI included: no library project needed.
pub(crate) fn blank_harness(song_view: bool) -> Harness<'static, App> {
    let mut app = App {
        settings: settings::Settings::default(),
        model: "M3".into(),
        show_controller: true,
        follow: true,
        grid: PPQ / 4,
        prop_set: 1,
        ..Default::default()
    };
    app.new_project();
    harness_of(app, song_view)
}

fn harness_of(mut app: App, song_view: bool) -> Harness<'static, App> {
    app.song_view = song_view;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0 + layout::CONTROLLER_WIDTH, 930.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(3);
    h
}

/// [`harness`] for a test of Maschine's own controller scripts: `None` (skipped) without
/// the extract from the user's install in `out/ni-res`, which is never committed.
pub(super) fn scripted_harness(song_view: bool) -> Option<Harness<'static, App>> {
    let scripts = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../out/ni-res");
    if !scripts.exists() {
        eprintln!("{} not found; skipping", scripts.display());
        return None;
    }
    harness(true, song_view)
}

fn click(h: &mut Harness<'static, App>, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
}

/// Centre of scene tab `s` in the Ideas view (header 33, panel margin 3, strip 32 + 1).
fn scene_tab(s: usize) -> Pos2 {
    Pos2::new(3.0 + 33.0 + s as f32 * 99.0 + 50.0, 33.0 + 3.0 + 16.0)
}

const WIDTH: f32 = 1500.0 + layout::CONTROLLER_WIDTH;

/// Centre of section `i`'s header in the Song view (same layout maths as the view).
fn section_header(h: &Harness<'static, App>, i: usize) -> Pos2 {
    let d = h.state().doc.as_ref().unwrap().borrow();
    let p = d.project();
    let left = 3.0 + 33.0 + 163.0 + 1.0;
    let right = if h.state().controller.is_some() { WIDTH - layout::CONTROLLER_WIDTH } else { WIDTH };
    let width = right - 3.0 - left;
    let bar = p.bar_length() as f32;
    let total = p.arrangement_length() as f32 / bar;
    let ppb = ((width - 40.0) / total.max(16.0)).max(12.0);
    let x0 = left + p.section_start(i) as f32 / bar * ppb;
    let x1 = left + (p.section_start(i) + p.sections[i].length) as f32 / bar * ppb;
    Pos2::new((x0 + x1) / 2.0, 33.0 + 3.0 + 16.0)
}

fn play(h: &mut Harness<'static, App>) -> bool {
    h.state_mut().transport_play();
    h.state_mut().sync_transport();
    h.run_steps(2);
    matches!(h.state().output, Some(Ok(_)))
}

/// Click the widget labelled `label`: a button if there is one (the last, when a
/// screen button shares the hardware button's name), else any widget.
fn press(h: &mut Harness<'static, App>, label: &str) {
    let buttons: Vec<_> = h.query_all_by_role_and_label(egui::accesskit::Role::Button, label).collect();
    match buttons.last() {
        Some(b) => b.click(),
        None => h.get_by_label(label).click(),
    }
    h.run_steps(3);
}

/// SAMPLE on the controller makes the focused sound a lone Sampler and shows the
/// Sampling view; leaving the page hides it.
/// The controller's EDIT, SLICE and ZONE screens show the focused zone's sample and
/// work it: EDIT's knob 1 moves the play range's start, the tabs follow each other,
/// SLICE shows the app's slices.
/// AUTO LOOP loops a steady tone inside the zone's play range and switches the loop
/// on, as one undo step.
/// A file dropped from the desktop.
#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn right_click(h: &mut Harness<'static, App>, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Secondary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
}

fn project_of(h: &Harness<'static, App>) -> deckard_model::Project {
    h.state().doc.as_ref().unwrap().borrow().project().clone()
}

/// Centre of pattern cell (group, pattern) in the Ideas view.
fn cell(g: usize, pi: usize) -> Pos2 {
    Pos2::new(3.0 + 33.0 + g as f32 * 99.0 + 49.0, 33.0 + 3.0 + 32.0 + 4.0 + 4.0 + pi as f32 * 24.0 + 12.0)
}

fn drag(h: &mut Harness<'static, App>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        h.event(Event::PointerMoved(from + (to - from) * t));
        h.step();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.step();
    h.run_steps(3);
}

/// Where the pattern editor puts tick `t` (from the pattern start) of row `row`,
/// with the panel sizes of a 930-high window and no controller panel.
fn grid_pos(h: &Harness<'static, App>, row: usize, t: i64) -> Pos2 {
    let p = project_of(h);
    let (g, pi) = (h.state().group, h.state().pattern);
    let start = p.groups[g].patterns.get(pi).map_or(0, |pt| pt.start);
    let grid: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("grid drawn");
    let (from, scale): (f64, f32) = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid-time"))).expect("time axis drawn");
    Pos2::new(grid.left() + ((start + t) as f64 - from) as f32 * scale, grid.top() + row as f32 * 24.0 + 12.0)
}

fn expression_of(h: &Harness<'static, App>, sound: usize) -> Option<deckard_model::Expression> {
    let n = notes_of(h).into_iter().find(|n| n.sound == sound)?;
    h.state().doc.as_ref().unwrap().borrow().expression(n.expr?).cloned()
}

/// The lane under the note area: (inner bottom, inner height).
fn lane(h: &Harness<'static, App>) -> (f32, f32) {
    let lane: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-lane"))).expect("lane drawn");
    (lane.bottom() - 7.0, lane.height() - 14.0)
}

/// The rows of the lane list (the last is "+").
fn lane_list(h: &Harness<'static, App>) -> Vec<(layout::Lane, egui::Rect)> {
    h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-lane-list"))).expect("lane list drawn")
}

/// Show `lane` by clicking it in the list.
fn pick_lane(h: &mut Harness<'static, App>, lane: layout::Lane) {
    let r = lane_list(h).into_iter().find(|(l, _)| *l == lane).expect("lane listed").1;
    click(h, r.center());
    assert_eq!(h.state().lane, lane);
}

fn notes_of(h: &Harness<'static, App>) -> Vec<Note> {
    let (g, pi) = (h.state().group, h.state().pattern);
    project_of(h).groups[g].patterns[pi].notes.clone()
}

/// A pattern in group 0, on in the scene, if it has none (a new project has none).
fn a_pattern(h: &mut Harness<'static, App>) {
    let doc = h.state().doc.clone().unwrap();
    let mut d = doc.borrow_mut();
    if d.project().groups[0].patterns.is_empty() {
        let pi = d.add_pattern(0, usize::MAX, "Pattern 1").unwrap();
        super::play_in_scene(&mut d, 0, 0, pi).unwrap();
    }
}

/// Sound `s`'s audio offset in the pattern in focus.
fn offset_of(h: &Harness<'static, App>, s: usize) -> Option<i64> {
    project_of(h).groups[0].patterns[h.state().pattern].audio.iter().find(|c| c.sound == s).map(|c| c.offset)
}

fn pedal_before(p: &deckard_model::Project, g: usize, pi: usize) -> usize {
    p.groups[g].patterns[pi].midi.iter().filter(|m| layout::Lane::of(&m.kind) == layout::Lane::Controller(64)).count()
}

fn double_click(h: &mut Harness<'static, App>, pos: Pos2) {
    h.run_steps(40);
    h.hover_at(pos);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
    }
    h.run_steps(3);
}

fn type_text(h: &mut Harness<'static, App>, text: &str) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(Event::Text(text.into()));
    h.step();
    h.run_steps(2);
}

/// What `make_plugin_pictures` writes after the pictures' list.
const PICTURE_HELPERS: &str = "\ninclude!(\"ni_pictures.rs\");\n";

fn render_dir() -> Option<PathBuf> {
    std::env::var_os("DECKARD_RENDER_DIR").map(PathBuf::from)
}
