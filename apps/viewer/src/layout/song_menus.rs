//! The Song view's right-click menus, as Maschine's (docs/context-menus.md §5 and
//! §7): a section's header, a clip, a pattern block, a lane's empty space and the
//! timeline. What they ask for that no other [`Act`] does is a [`SongAct`], done by
//! `App::song_act`.

use super::*;
use deckard_doc::CLIP;

/// What the Song view's menus ask for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SongAct {
    /// The "+" of the sections bar: an empty section (no scene) at the end, four bars
    /// long.
    AppendSection,
    /// Section ▸ Create: a section after section `.0`, playing a new empty scene.
    CreateSection(usize),
    /// Section ▸ Insert: a section playing scene `.1`, before section `.0`.
    InsertSection(usize, usize),
    /// Section ▸ Insert as Clips: the patterns of scene `.1` as clips over section `.0`.
    InsertAsClips(usize, usize),
    /// Section ▸ Clear (Select ▸ None): the section plays no scene.
    ClearSection(usize),
    /// Give the scene independent copies of its patterns in place.
    UniqueScene(usize),
    /// Section ▸ Unique: a scene (and patterns) of the section's own.
    UniqueSection(usize),
    /// Section ▸ Rename: pick the section and edit its scene's name in place.
    RenameSection(usize),
    /// Insert as Clip: pattern `.1` of group `.0` as a clip at tick `.2`.
    InsertClip(usize, usize, i64),
    /// A pattern block ▸ Convert to Clip: pattern `.1` of group `.0` over section `.2`.
    PatternToClip(usize, usize, usize),
    /// Clip ▸ Clear: clip `.1` of group `.0` loses its notes.
    ClearClip(usize, usize),
    /// Timeline ▸ Auto-Loop Selection: loop the selected clip, or the picked section.
    AutoLoop,
    /// Timeline ▸ Loop All.
    LoopAll,
}

/// What Auto-Loop Selection would loop: the selected clip's span, else the picked
/// section's.
pub fn selection_span(app: &App, p: &Project) -> Option<(i64, i64)> {
    if let Some((g, c)) = app.clip
        && let Some(clip) = p.groups.get(g).and_then(|x| x.clips.get(c))
    {
        return Some((clip.position, clip.position + clip.length));
    }
    let i = app.section.filter(|&i| i < p.sections.len())?;
    let start = p.section_start(i);
    Some((start, start + p.sections[i].length))
}

/// A submenu listing the scenes; `checked` marks one, `enabled` greys the others out.
fn scenes_menu(
    ui: &mut Ui,
    title: &str,
    p: &Project,
    checked: Option<usize>,
    enabled: impl Fn(usize) -> bool,
    act: impl Fn(usize) -> Act,
    acts: &mut Vec<Act>,
) {
    for s in 0..p.scenes.len() {
        let label = egui::Button::selectable(checked == Some(s), scene_name(p, s));
        if ui.add_enabled(enabled(s), label).clicked() {
            acts.push(act(s));
            ui.close();
        }
    }
    if p.scenes.is_empty() {
        ui.add_enabled(false, egui::Button::new(format!("(no scenes to {title})")));
    }
}

/// The name and Unique action at the top of the Ideas scene menu.
pub(super) fn scene_header(ui: &mut Ui, p: &Project, s: usize, acts: &mut Vec<Act>) {
    let id = ui.id().with(("rename-scene", s));
    let mut name: String = ui.data(|d| d.get_temp(id)).unwrap_or_else(|| p.scenes[s].name.clone());
    ui.horizontal(|ui| {
        ui.label("Name");
        let r = ui.text_edit_singleline(&mut name);
        if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            acts.push(Act::RenameScene(s, name.clone()));
            ui.data_mut(|d| d.remove::<String>(id));
            ui.close();
        }
    });
    ui.data_mut(|d| d.insert_temp(id, name));
    item(ui, "Unique", p.shared_scene_patterns(s).next().is_some(), || Act::Song(SongAct::UniqueScene(s)), acts);
}

/// A section header's menu (docs/context-menus.md §5), then DECKARD's own Length and
/// Move items.
pub fn section_menu(ui: &mut Ui, app: &App, p: &Project, i: usize, acts: &mut Vec<Act>) {
    ui.set_min_width(170.0);
    let sec = p.sections[i];
    let scene = sec.scene.filter(|&s| s < p.scenes.len());
    let song = |a: SongAct| move || Act::Song(a);
    item(ui, "Create", true, song(SongAct::CreateSection(i)), acts);
    ui.menu_button("Select", |ui| {
        menu_scroll(ui, app.settings.small_screen_workarounds, |ui| {
            if ui.selectable_label(scene.is_none(), "None").clicked() {
                acts.push(Act::Song(SongAct::ClearSection(i)));
                ui.close();
            }
            scenes_menu(ui, "select", p, scene, |_| true, |s| Act::SectionScene(i, s), acts);
        });
    });
    ui.menu_button("Insert", |ui| {
        menu_scroll(ui, app.settings.small_screen_workarounds, |ui| {
            scenes_menu(ui, "insert", p, None, |_| true, |s| Act::Song(SongAct::InsertSection(i, s)), acts)
        });
    });
    ui.menu_button("Insert as Clips", |ui| {
        menu_scroll(ui, app.settings.small_screen_workarounds, |ui| {
            let plays = |s: usize| !p.scenes[s].patterns.is_empty();
            scenes_menu(ui, "insert", p, None, plays, |s| Act::Song(SongAct::InsertAsClips(i, s)), acts);
        });
    });
    item(ui, "Clear", scene.is_some(), song(SongAct::ClearSection(i)), acts);
    ui.separator();
    item(ui, "Rename", scene.is_some(), song(SongAct::RenameSection(i)), acts);
    let shared = scene.is_some_and(|s| p.sections.iter().enumerate().any(|(k, x)| k != i && x.scene == Some(s)));
    item(ui, "Unique", shared, song(SongAct::UniqueSection(i)), acts);
    if let Some(s) = scene {
        color_menu(ui, p.scenes[s].color, vec![Target::Scene(s)], acts);
        scene_tempo(ui, p, s, app.scene_tempo_available(), acts);
    }
    ui.separator();
    item(ui, "Auto Length", !sec.auto && scene.is_some(), || Act::SectionLength(i, None), acts);
    item(ui, "Duplicate", true, || Act::DuplicateSection(i), acts);
    let plays = scene.is_some_and(|s| !p.scenes[s].patterns.is_empty());
    item(ui, "Convert to Clip(s)", plays, || Act::ConvertSectionToClips(i), acts);
    item(ui, "Delete", true, || Act::DeleteSection(i), acts);
    ui.separator();
    let bar = p.bar_length().max(1);
    let len = sec.length;
    ui.menu_button(format!("Length ({} bars)", len as f64 / bar as f64), |ui| {
        for bars in [1, 2, 4, 8, 16, 32] {
            item(ui, &format!("{bars} bars"), true, || Act::SectionLength(i, Some(bars * bar)), acts);
        }
        ui.separator();
        item(ui, "+1 bar", true, || Act::SectionLength(i, Some(len + bar)), acts);
        item(ui, "-1 bar", len > bar, || Act::SectionLength(i, Some(len - bar)), acts);
    });
    item(ui, "Move left", i > 0, || Act::MoveSection(i, i - 1), acts);
    item(ui, "Move right", i + 1 < p.sections.len(), || Act::MoveSection(i, i + 1), acts);
}

/// Scene Tempo: a checkbox (the menu stays open), and the scene's BPM once it's on.
fn scene_tempo(ui: &mut Ui, p: &Project, s: usize, available: bool, acts: &mut Vec<Act>) {
    let tempo = p.scenes[s].tempo;
    let mut on = tempo.is_some();
    let r = ui
        .add_enabled(available, egui::Checkbox::new(&mut on, "Scene Tempo"))
        .on_disabled_hover_text("Link or incoming MIDI clock sets the tempo");
    if r.changed() {
        acts.push(Act::SetSceneTempo(s, on.then_some(p.tempo)));
    }
    if let Some(mut bpm) = tempo {
        ui.add_enabled_ui(available, |ui| {
            ui.horizontal(|ui| {
                ui.label("BPM");
                let r = ui.add(egui::DragValue::new(&mut bpm).range(5.0..=999.0).speed(0.25).fixed_decimals(2));
                if r.changed() {
                    acts.push(Act::SetSceneTempo(s, Some(bpm)));
                }
            });
        });
    }
}

/// A clip's menu (docs/context-menus.md §7).
pub fn clip_menu(ui: &mut Ui, p: &Project, g: usize, c: usize, acts: &mut Vec<Act>) {
    ui.set_min_width(150.0);
    let Some(clip) = p.groups.get(g).and_then(|x| x.clips.get(c)) else { return };
    let target = Target::Pattern(g, CLIP + clip.pattern);
    item(ui, "Clear", true, || Act::Song(SongAct::ClearClip(g, c)), acts);
    ui.separator();
    item(ui, "Rename", true, || Act::StartRename(target), acts);
    let color = p.groups[g].clip_patterns.get(clip.pattern).map_or(Color::Default, |x| x.color);
    color_menu(ui, color, vec![target], acts);
    ui.separator();
    item(ui, "Double", true, || Act::Clip(g, c, ClipAct::Double), acts);
    item(ui, "Duplicate", true, || Act::Clip(g, c, ClipAct::Duplicate), acts);
    item(ui, "Delete", true, || Act::Clip(g, c, ClipAct::Delete), acts);
}

/// The menu of pattern `pi` of group `g` where section `section` plays it: the
/// pattern's own menu, then Convert to Clip and Remove (from the section's scene).
pub fn pattern_block_menu(ui: &mut Ui, p: &Project, section: usize, g: usize, pi: usize, acts: &mut Vec<Act>) {
    pattern_menu(ui, p, g, pi, acts);
    ui.separator();
    item(ui, "Convert to Clip", true, || Act::Song(SongAct::PatternToClip(g, pi, section)), acts);
    if let Some(s) = p.sections.get(section).and_then(|x| x.scene) {
        item(ui, "Remove", true, || Act::AssignPattern(s, g, None), acts);
    }
}

/// The tick a right-click on `resp` was at: `tick` is where the pointer is now, which
/// is no longer over the lane once its menu is open.
pub fn menu_tick(ui: &Ui, resp: &Response, tick: i64) -> i64 {
    let at = resp.id.with("menu-tick");
    if resp.secondary_clicked() {
        ui.data_mut(|d| d.insert_temp(at, tick));
    }
    ui.data(|d| d.get_temp::<i64>(at)).unwrap_or(tick)
}

/// The section at `tick` and the pattern it plays for group `g`: the pattern block
/// drawn there.
fn block_at(p: &Project, g: usize, tick: i64) -> Option<(usize, usize)> {
    let i = section_at(p, tick as f64)?;
    let scene = p.scenes.get(p.sections[i].scene?)?;
    scene.patterns.iter().find(|(pg, _)| *pg == g).map(|x| (i, x.1))
}

/// A stretch of group `g`'s lane with no clip on it (`resp`), the pointer at `raw`
/// ticks: a click picks the pattern block there (the lane lies over the blocks), a
/// right-click opens the block's menu and the lane's, for the bar nearest the click.
pub fn lane_gap(ui: &mut Ui, app: &App, p: &Project, g: usize, resp: Response, raw: f32, acts: &mut Vec<Act>) {
    let bar = p.bar_length().max(1);
    let raw = menu_tick(ui, &resp, raw.max(0.0) as i64);
    if resp.clicked() && !resp.double_clicked() {
        match resp.interact_pointer_pos().and(block_at(p, g, raw)) {
            Some((i, pi)) => acts.extend([Act::FocusPattern(g, pi), Act::LaunchSection(i)]),
            None => acts.push(Act::FocusGroup(g)),
        }
    }
    let tick = (raw as f32 / bar as f32).round() as i64 * bar;
    resp.menu_on_right_click(|ui| {
        if let Some((i, pi)) = block_at(p, g, raw) {
            pattern_block_menu(ui, p, i, g, pi, acts);
            ui.separator();
        }
        lane_menu(ui, app, p, g, tick, acts);
    });
}

/// A lane's menu at `tick`: Insert Clip and Add Scene, the pattern the section there
/// plays for this group (any of the group's patterns, whichever scene they were made
/// in), and Insert as Clip.
fn lane_menu(ui: &mut Ui, app: &App, p: &Project, g: usize, tick: i64, acts: &mut Vec<Act>) {
    ui.set_min_width(170.0);
    let Some(grp) = p.groups.get(g) else { return };
    item(ui, "Insert Clip", true, || Act::CreateClipIn(g, tick), acts);
    item(ui, "Add Scene", true, || Act::AddSceneToSong, acts);
    ui.separator();
    let scene = section_at(p, tick as f64).and_then(|i| p.sections[i].scene).filter(|&s| s < p.scenes.len());
    ui.add_enabled_ui(scene.is_some(), |ui| {
        ui.menu_button("Pattern", |ui| {
            menu_scroll(ui, app.settings.small_screen_workarounds, |ui| {
                let Some(s) = scene else { return };
                let playing = p.scenes[s].patterns.iter().find(|(pg, _)| *pg == g).map(|x| x.1);
                item(ui, "Create", true, || Act::NewPattern(s, g), acts);
                if ui.selectable_label(playing.is_none(), "None").clicked() {
                    acts.push(Act::AssignPattern(s, g, None));
                    ui.close();
                }
                for (pi, pat) in grp.patterns.iter().enumerate() {
                    if ui.selectable_label(playing == Some(pi), &pat.name).clicked() {
                        acts.push(Act::AssignPattern(s, g, Some(pi)));
                        ui.close();
                    }
                }
            });
        });
    });
    ui.add_enabled_ui(!grp.patterns.is_empty(), |ui| {
        ui.menu_button("Insert as Clip", |ui| {
            menu_scroll(ui, app.settings.small_screen_workarounds, |ui| {
                for (pi, pat) in grp.patterns.iter().enumerate() {
                    item(ui, &pat.name, true, || Act::Song(SongAct::InsertClip(g, pi, tick)), acts);
                }
            });
        });
    });
}

/// The name of clip `c` of group `g` over `r`: the editor while it is being renamed.
/// `false` when it isn't, and the caller draws the name.
pub fn clip_rename(ui: &mut Ui, app: &App, p: &Project, g: usize, c: usize, r: Rect, acts: &mut Vec<Act>) -> bool {
    let Some(clip) = p.groups.get(g).and_then(|x| x.clips.get(c)) else { return false };
    let target = Target::Pattern(g, CLIP + clip.pattern);
    if app.renaming != Some(target) {
        return false;
    }
    let name = p.groups[g].clip_patterns.get(clip.pattern).map_or("", |x| x.name.as_str());
    rename_editor(ui, r, target, name, acts);
    true
}

/// The "+" after the last section (`rect`, in `clip`): an empty section at the end.
pub fn add_section(ui: &mut Ui, rect: Rect, clip: Rect, acts: &mut Vec<Act>) {
    let resp = ui.interact(rect.intersect(clip), ui.id().with("add-section"), Sense::click());
    let painter = ui.painter_at(clip);
    painter.rect_filled(rect, 0.0, if resp.hovered() { s03() } else { s01() });
    plus_glyph(&painter, rect.center(), 16.0, white(if resp.hovered() { 245 } else { 142 }));
    if resp.on_hover_text("New empty section: right-click it to pick or create its scene").clicked() {
        acts.push(Act::Song(SongAct::AppendSection));
    }
}

/// The timeline's menu (docs/context-menus.md §7).
pub fn timeline_menu(ui: &mut Ui, app: &App, p: &Project, acts: &mut Vec<Act>) {
    ui.set_min_width(170.0);
    ui.separator();
    item(ui, if app.looping { "Disable Loop" } else { "Enable Loop" }, true, || Act::ToggleLoop, acts);
    ui.separator();
    item(ui, "Auto-Loop Selection", selection_span(app, p).is_some(), || Act::Song(SongAct::AutoLoop), acts);
    item(ui, "Loop All", !p.sections.is_empty(), || Act::Song(SongAct::LoopAll), acts);
    ui.separator();
    let picked = app
        .section
        .filter(|&i| p.sections.get(i).and_then(|x| x.scene).and_then(|s| p.scenes.get(s)).is_some_and(|s| !s.patterns.is_empty()));
    item(ui, "Convert to Clip(s)", picked.is_some(), || Act::ConvertSectionToClips(picked.unwrap_or(0)), acts);
}
