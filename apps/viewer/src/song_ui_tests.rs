//! The Song view's menus and lanes (`song_ui`, `layout::song_menus`).

use crate::App;
use crate::layout::song_menus::SongAct;
use crate::layout::{Act, ClipAct, apply_acts};
use deckard_doc::{CLIP, Target};
use deckard_model::{Clip, Color, Note, PPQ, Project};
use eframe::egui::{self, Event, PointerButton, Pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

const SIZE: egui::Vec2 = egui::vec2(1400.0, 900.0);
/// Where the Song view's lanes start (margin 3, strip 33, column 163, a line), and the
/// middles of the sections bar and of the first lane.
const LEFT: f32 = 3.0 + 33.0 + 163.0 + 1.0;
const SECTIONS_Y: f32 = 33.0 + 3.0 + 16.0;
const LANE_Y: f32 = 33.0 + 3.0 + 50.0 + 12.0;

/// A new project in the Song view with no sections: pattern 1 of group 1, with a note,
/// in scene 1.
fn app() -> App {
    let mut app = App::default();
    app.new_project();
    let doc = app.doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        if d.project().groups[0].patterns.is_empty() {
            d.add_pattern(0, usize::MAX, "Pattern 1").unwrap();
        }
        let n = Note {
            ratchet: Default::default(),
            expr: None,
            sound: 0,
            position: 0,
            length: PPQ,
            pitch: 60,
            velocity: 100,
            probability: 100,
        };
        d.edit_notes("Notes", 0, 0, &[], &[n]).unwrap();
        d.assign_pattern(0, 0, Some(0)).unwrap();
        while !d.project().sections.is_empty() {
            d.delete_section(0).unwrap();
        }
    }
    app.song_view = true;
    app.section = None;
    app
}

fn project(app: &App) -> Project {
    app.doc.as_ref().unwrap().borrow().project().clone()
}

fn song(app: &mut App, a: SongAct) {
    apply_acts(app, vec![Act::Song(a)]);
}

/// A section at the end playing scene 1.
fn section(app: &mut App) {
    app.doc.as_ref().unwrap().borrow_mut().add_section(0).unwrap();
}

/// Sections from the menus: "+", Create, Insert, Clear, Select and Unique.
#[test]
fn sections_are_made_cleared_and_made_unique() {
    let mut app = app();
    // "+": an empty section, four bars long; then it is given scene 1.
    song(&mut app, SongAct::AppendSection);
    let p = project(&app);
    assert_eq!(p.sections.len(), 1, "{}", app.status);
    assert_eq!((p.sections[0].scene, p.sections[0].length), (None, 4 * p.bar_length()));
    assert_eq!((p.scenes.len(), app.section), (1, Some(0)));
    apply_acts(&mut app, vec![Act::SectionScene(0, 0)]);
    assert_eq!(project(&app).sections[0].scene, Some(0));

    // Create: after the section, playing a new empty scene.
    song(&mut app, SongAct::CreateSection(0));
    let p = project(&app);
    assert_eq!(p.scenes.len(), 2, "{}", app.status);
    assert_eq!(p.sections.iter().map(|s| s.scene).collect::<Vec<_>>(), [Some(0), Some(1)]);
    assert!(p.scenes[1].patterns.is_empty());
    assert_eq!(app.section, Some(1));

    // Insert: before the section, playing the scene picked.
    song(&mut app, SongAct::InsertSection(0, 1));
    assert_eq!(project(&app).sections.iter().map(|s| s.scene).collect::<Vec<_>>(), [Some(1), Some(0), Some(1)], "{}", app.status);

    // Clear, and a scene picked again.
    song(&mut app, SongAct::ClearSection(2));
    assert_eq!(project(&app).sections[2].scene, None, "{}", app.status);
    apply_acts(&mut app, vec![Act::SectionScene(2, 0)]);
    assert_eq!(project(&app).sections[2].scene, Some(0));

    // Unique: sections 1 and 2 play scene 1; section 2 gets its own.
    song(&mut app, SongAct::UniqueSection(2));
    let p = project(&app);
    assert_eq!(p.scenes.len(), 3, "{}", app.status);
    assert_eq!(p.sections[1].scene, Some(0));
    assert_eq!(p.sections[2].scene, Some(app.scene), "its scene is focused");
    assert_ne!(p.sections[2].scene, Some(0));
    assert_ne!(p.sections[2].scene, p.sections[0].scene);

    // Rename picks the section and edits its scene's name.
    song(&mut app, SongAct::RenameSection(1));
    assert_eq!((app.section, app.renaming), (Some(1), Some(Target::Scene(0))));
}

/// Clips from the lane and the menus: made empty, inserted from a pattern and from a
/// scene, converted from a pattern block; cleared, renamed and coloured.
#[test]
fn clips_are_made_and_dressed() {
    let mut app = app();
    section(&mut app);
    let bar = project(&app).bar_length();
    app.create_empty_clip_in(0, 2 * bar);
    let g = &project(&app).groups[0];
    assert_eq!(g.clips, [Clip { position: 2 * bar, length: bar, pattern: 0 }], "{}", app.status);
    assert_eq!(app.clip, Some((0, 0)));

    song(&mut app, SongAct::InsertClip(0, 0, 4 * bar));
    let g = &project(&app).groups[0];
    assert_eq!(g.clips[1].position, 4 * bar, "{}", app.status);
    assert_eq!(g.clip_patterns[1].notes.len(), 1, "the pattern's notes, copied");
    assert_eq!(app.clip, Some((0, 1)));

    song(&mut app, SongAct::ClearClip(0, 1));
    assert!(project(&app).groups[0].clip_patterns[1].notes.is_empty());
    assert_eq!(project(&app).groups[0].patterns[0].notes.len(), 1, "the pattern keeps its notes");

    let target = Target::Pattern(0, CLIP + 1);
    apply_acts(&mut app, vec![Act::StartRename(target)]);
    assert_eq!(app.renaming, Some(target));
    apply_acts(&mut app, vec![Act::Rename(target, "Fill".into()), Act::SetColor(vec![target], Color::Palette(7))]);
    let g = &project(&app).groups[0];
    assert_eq!((g.clip_patterns[1].name.as_str(), g.clip_patterns[1].color), ("Fill", Color::Palette(7)), "{}", app.status);

    apply_acts(&mut app, vec![Act::Clip(0, 1, ClipAct::Duplicate)]);
    let g = &project(&app).groups[0];
    assert_eq!(g.clips.len(), 3);
    assert_eq!(g.clip_patterns[2].color, Color::Palette(7), "a copy keeps the colour");

    song(&mut app, SongAct::PatternToClip(0, 0, 0));
    assert_eq!(project(&app).groups[0].clips[0], Clip { position: 0, length: bar, pattern: 3 }, "{}", app.status);
    song(&mut app, SongAct::InsertAsClips(0, 0));
    assert_eq!(project(&app).groups[0].clips.len(), 5, "{}", app.status);
}

/// With a clip selected, the editor is given the notes of the group's other clips,
/// placed in the selected clip's time.
#[test]
fn the_editor_shows_the_other_clips_notes() {
    use crate::layout::other_clips;
    let mut app = app();
    let bar = project(&app).bar_length();
    song(&mut app, SongAct::InsertClip(0, 0, 0));
    song(&mut app, SongAct::InsertClip(0, 0, 4 * bar));
    let doc = app.doc.clone().unwrap();
    let late = Note { position: bar / 2, pitch: 62, ..project(&app).groups[0].clip_patterns[1].notes[0] };
    doc.borrow_mut().edit_notes("Notes", 0, CLIP + 1, &[], &[late]).unwrap();

    app.clip = Some((0, 0));
    let seen: Vec<_> = other_clips::notes(&project(&app), &app).iter().map(|n| (n.position, n.pitch)).collect();
    assert_eq!(seen, [(4 * bar, 60), (4 * bar + bar / 2, 62)], "clip 2's notes, four bars on");
    app.clip = Some((0, 1));
    let seen: Vec<_> = other_clips::notes(&project(&app), &app).iter().map(|n| (n.position, n.pitch)).collect();
    assert_eq!(seen, [(-4 * bar, 60)], "clip 1's note, four bars back");
    app.clip = None;
    assert!(other_clips::notes(&project(&app), &app).is_empty());
}

/// In the window: with clip 1 selected, a double-click in the editor inside clip 2's
/// span selects clip 2 and adds the note to it.
#[test]
fn a_click_in_the_editor_edits_the_clip_there() {
    let mut h = harness();
    let bar = project(h.state()).bar_length();
    song(h.state_mut(), SongAct::InsertClip(0, 0, 0));
    song(h.state_mut(), SongAct::InsertClip(0, 0, 4 * bar));
    h.state_mut().clip = Some((0, 0));
    h.run_steps(3);
    let grid: egui::Rect = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("the editor's grid");
    let (from, scale): (f64, f32) = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid-time"))).expect("its time axis");
    let at = Pos2::new(grid.left() + ((4 * bar + bar / 2) as f64 - from) as f32 * scale + 2.0, grid.top() + 8.0);
    click(&mut h, at, PointerButton::Primary, 2);
    assert_eq!(h.state().clip, Some((0, 1)), "the clip under the click is selected");
    let g = &project(h.state()).groups[0];
    assert_eq!(g.clip_patterns[0].notes.len(), 1, "clip 1 is as it was");
    let added: Vec<_> = g.clip_patterns[1].notes.iter().map(|n| n.position).collect();
    assert_eq!(added.len(), 2, "the note is clip 2's ({})", h.state().status);
    assert!((bar / 2..bar / 2 + 120).contains(&added[1]), "half a bar into the clip: {added:?}");
}

/// The timeline's loop items.
#[test]
fn the_timeline_loops_the_selection_or_everything() {
    let mut app = app();
    section(&mut app);
    section(&mut app);
    let bar = project(&app).bar_length();
    app.clip = None;
    app.section = Some(1);
    song(&mut app, SongAct::AutoLoop);
    assert!(app.looping);
    assert_eq!(app.song_loop, Some((bar, 2 * bar)));
    song(&mut app, SongAct::LoopAll);
    assert_eq!(app.song_loop, Some((0, 2 * bar)));
}

fn harness() -> Harness<'static, App> {
    let mut h = Harness::builder().with_size(SIZE).with_step_dt(1.0 / 60.0).build_ui_state(|ui, app: &mut App| app.frame(ui), app());
    h.run_steps(3);
    h
}

fn click(h: &mut Harness<'static, App>, pos: Pos2, button: PointerButton, times: usize) {
    // Long enough after the last click not to count as one more of it.
    h.run_steps(40);
    h.hover_at(pos);
    h.step();
    for _ in 0..times {
        for pressed in [true, false] {
            h.event(Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
            h.step();
        }
    }
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    let buttons: Vec<_> = h.query_all_by_role_and_label(egui::accesskit::Role::Button, label).collect();
    match buttons.last() {
        Some(b) => b.click(),
        None => h.get_by_label(label).click(),
    }
    h.run_steps(3);
}

#[test]
fn unique_scene_keeps_focus_while_another_scene_finishes() {
    use crate::Mode;
    use std::time::{Duration, Instant};

    let mut app = app();
    app.song_view = false;
    let other = app.doc.as_ref().unwrap().borrow_mut().duplicate_scene(0).unwrap();
    app.focus_scene(other);
    app.transport_play();
    let Some(Ok(_)) = &app.output else {
        eprintln!("no audio output; skipping");
        return;
    };
    let ctx = egui::Context::default();
    let wait = Instant::now();
    while app.playhead().is_none_or(|h| h.mode != Mode::Scene(other)) && wait.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(app.playhead().unwrap().mode, Mode::Scene(other));
    song(&mut app, SongAct::UniqueScene(0));
    let wait = Instant::now();
    loop {
        app.background(&ctx);
        assert_eq!((app.scene, app.editor_pattern()), (0, 1));
        if app.playhead().is_some_and(|h| h.mode == Mode::Scene(0)) {
            break;
        }
        assert!(wait.elapsed() < Duration::from_secs(60), "the chosen scene never started");
        std::thread::sleep(Duration::from_millis(5));
    }
    app.stop();
}

#[test]
fn unique_scene_leaves_an_unassigned_group_to_edit_the_copy() {
    let mut app = app();
    app.song_view = false;
    let doc = app.doc.clone().unwrap();
    let other = doc.borrow_mut().duplicate_scene(0).unwrap();
    let g = doc.borrow_mut().add_group().unwrap();
    doc.borrow_mut().add_pattern(g, 0, "Other").unwrap();
    doc.borrow_mut().assign_pattern(other, g, Some(0)).unwrap();
    app.focus_scene(other);
    app.focus_group(g);
    song(&mut app, SongAct::UniqueScene(0));
    assert_eq!((app.scene, app.group, app.editor_pattern()), (0, 0, 1));
}

#[test]
fn unique_scene_edits_the_right_clicked_scene_after_duplicate() {
    let mut h = harness();
    h.state_mut().song_view = false;
    h.state_mut().settings.duplicate_patterns = false;
    apply_acts(h.state_mut(), vec![Act::DuplicateScene(0)]);
    let before = project(h.state());
    assert_eq!(h.state().scene, 1);
    assert_eq!(before.scenes[0].patterns, before.scenes[1].patterns);
    let original = &before.groups[0].patterns[0];
    open_scene_menu(&mut h);
    press(&mut h, "Unique");

    let note = original.notes[0];
    let edited = Note { pitch: 67, ..note };
    let app = h.state_mut();
    let edit = Act::EditNotes { g: app.group, p: app.editor_pattern(), label: "Transpose", remove: vec![note], add: vec![edited] };
    apply_acts(app, vec![edit]);
    let p = project(app);
    assert_eq!(p.scenes[1].patterns, vec![(0, 0)]);
    assert_eq!(&p.groups[0].patterns[0], original);
    assert_eq!(p.scenes[0].patterns, vec![(0, 1)]);
    assert_eq!(p.groups[0].patterns[1].notes, [edited]);
    assert_eq!(app.scene, 0);
}

#[test]
fn scene_menu_makes_shared_patterns_independent() {
    let mut h = harness();
    let doc = h.state().doc.clone().unwrap();
    let other = doc.borrow_mut().duplicate_scene(0).unwrap();
    doc.borrow_mut().add_section(0).unwrap();
    open_scene_menu(&mut h);
    press(&mut h, "Unique");
    let p = project(h.state());
    assert_eq!(p.scenes.len(), 2);
    assert_eq!(p.sections[0].scene, Some(0));
    assert_eq!(p.scenes[other].patterns, vec![(0, 0)]);
    assert_eq!(p.scenes[0].patterns, vec![(0, 1)]);
    assert_eq!(h.state().pattern, 1);
    assert_eq!(p.groups[0].patterns[1].notes, p.groups[0].patterns[0].notes);
    open_scene_menu(&mut h);
    assert!(h.get_by_label("Unique").accesskit_node().is_disabled());
    h.state_mut().undo();
    let p = project(h.state());
    assert_eq!(p.scenes[0].patterns, p.scenes[other].patterns);
    assert_eq!(p.groups[0].patterns.len(), 1);
}

/// The middle of bar `b` (from 0) of the first lane.
fn lane(b: f32) -> Pos2 {
    let ppb = ((SIZE.x - 3.0 - LEFT - 40.0) / 16.0).max(12.0);
    Pos2::new(LEFT + (b + 0.5) * ppb, LANE_Y)
}

/// In the window: an empty song has a "+" at its start; a double-click on a lane makes
/// a clip there; the clip's, the lane's and the section's menus are Maschine's.
#[test]
fn the_window() {
    let mut h = harness();
    assert!(project(h.state()).sections.is_empty());
    click(&mut h, Pos2::new(LEFT + 14.0, SECTIONS_Y), PointerButton::Primary, 1);
    assert_eq!(project(h.state()).sections.len(), 1, "{}", h.state().status);
    assert_eq!(project(h.state()).sections[0].scene, None, "the new section is empty");
    apply_acts(h.state_mut(), vec![Act::SectionScene(0, 0)]);
    let bar = project(h.state()).bar_length();

    // A double-click in bar 4 of the lane: an empty clip there.
    click(&mut h, lane(3.0), PointerButton::Primary, 2);
    assert_eq!(project(h.state()).groups[0].clips, [Clip { position: 3 * bar, length: bar, pattern: 0 }], "{}", h.state().status);

    // The clip's menu.
    click(&mut h, lane(3.0), PointerButton::Secondary, 1);
    for label in ["Clear", "Rename", "Color ⏵", "Double", "Delete"] {
        assert!(h.query_by_label(label).is_some(), "the clip's menu has {label}");
    }
    press(&mut h, "Duplicate");
    assert_eq!(project(h.state()).groups[0].clips.len(), 2, "{}", h.state().status);

    // The lane's menu, in bar 7: a pattern of the group as a clip there.
    click(&mut h, lane(6.0), PointerButton::Secondary, 1);
    assert!(h.query_by_label("Insert Clip").is_some());
    press(&mut h, "Insert as Clip ⏵");
    press(&mut h, "Pattern 1");
    let clips = project(h.state()).groups[0].clips.clone();
    assert_eq!(clips.len(), 3, "{}", h.state().status);
    assert_eq!(clips[2].position, 6 * bar);

    // The section's menu.
    click(&mut h, Pos2::new(LEFT + 20.0, SECTIONS_Y), PointerButton::Secondary, 1);
    for label in
        ["Select ⏵", "Insert ⏵", "Insert as Clips ⏵", "Rename", "Unique", "Auto Length", "Duplicate", "Convert to Clip(s)", "Delete"]
    {
        assert!(h.query_by_label(label).is_some(), "the section's menu has {label}");
    }
    press(&mut h, "Create");
    assert_eq!(project(h.state()).sections.len(), 2, "{}", h.state().status);

    // The pattern block under the first section: the pattern's menu, and the Song's.
    click(&mut h, lane(0.0), PointerButton::Secondary, 1);
    for label in ["Duplicate", "Convert to Clip", "Remove"] {
        assert!(h.query_by_label(label).is_some(), "the pattern block's menu has {label}");
    }
    press(&mut h, "Convert to Clip");
    assert_eq!(project(h.state()).groups[0].clips.len(), 4, "{}", h.state().status);

    // The timeline's menu stays open, and loops the song.
    click(&mut h, Pos2::new(lane(9.0).x, SECTIONS_Y + 25.0), PointerButton::Secondary, 1);
    h.run_steps(10);
    for label in ["Insert Clip", "Enable Loop", "Auto-Loop Selection"] {
        assert!(h.query_by_label(label).is_some(), "the timeline's menu has {label}");
    }
    press(&mut h, "Loop All");
    assert!(h.state().looping);

    // DECKARD_PICTURE=file.png: a picture of the Song view.
    if let Ok(out) = std::env::var("DECKARD_PICTURE") {
        h.run_steps(2);
        h.render().unwrap().save(out).unwrap();
    }
}

fn open_scene_menu(h: &mut Harness<'static, App>) {
    h.state_mut().song_view = false;
    h.run_steps(3);
    let tab: egui::Rect = h.ctx.data(|d| d.get_temp(crate::layout::header_rect("scene-tab-0"))).unwrap();
    click(h, tab.center(), PointerButton::Secondary, 1);
}

#[test]
fn scene_menu_resets_the_scene_color() {
    let mut h = harness();
    // Keep the initial color out of the undo step for a rapid second color pick.
    let doc = h.state().doc.clone().unwrap();
    doc.borrow_mut().transaction("Setup", |d| d.set_color(&[Target::Scene(0)], Color::Palette(7))).unwrap();
    assert_eq!(project(h.state()).scenes[0].color, Color::Palette(7));
    open_scene_menu(&mut h);
    h.get_by_label("Color ⏵").hover();
    h.run_steps(5);
    press(&mut h, "Default");
    assert_eq!(project(h.state()).scenes[0].color, Color::Default);
    h.state_mut().undo();
    assert_eq!(project(h.state()).scenes[0].color, Color::Palette(7));
}

#[test]
fn scene_menu_appends_after_existing_sections() {
    let mut h = harness();
    song(h.state_mut(), SongAct::AppendSection);
    open_scene_menu(&mut h);
    press(&mut h, "Append to Song");
    let p = project(h.state());
    assert_eq!(p.sections.len(), 2);
    assert_eq!(p.sections[0].scene, None);
    assert_eq!(p.sections[1].scene, Some(0));
    assert!(p.sections[1].auto);
    h.state_mut().undo();
    assert_eq!(project(h.state()).sections.len(), 1);
}

#[test]
fn scene_menu_clears_all_assignments_in_one_step() {
    let mut h = harness();
    let doc = h.state().doc.clone().unwrap();
    {
        let mut d = doc.borrow_mut();
        let g = d.add_group().unwrap();
        let pi = d.add_pattern(g, usize::MAX, "Bass").unwrap();
        d.assign_pattern(0, g, Some(pi)).unwrap();
        d.add_section(0).unwrap();
    }
    let before = project(h.state());
    open_scene_menu(&mut h);
    press(&mut h, "Clear");
    let p = project(h.state());
    assert!(p.scenes[0].patterns.is_empty());
    assert_eq!(p.sections[0].scene, Some(0));
    assert_eq!(p.groups[0].patterns[0].notes, before.groups[0].patterns[0].notes);
    assert_eq!(doc.borrow().undo_label(), Some("Clear Scene"));
    h.state_mut().undo();
    assert_eq!(project(h.state()).scenes[0].patterns, before.scenes[0].patterns);
}
