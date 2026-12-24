//! The pattern editor's Audition and Pad View buttons under the group's name, and the
//! Pad view: the group's sounds as the controller's 16 pads, with the selected sounds'
//! Key, Choke, Link and the pads' Focus mode under them (software manual: "The Pad
//! view", "Auditioning Sounds"; sizes in `docs/ui-layout.md` §6).

use super::{
    Act, ContextMenu, DROP_ROWS, KeyFocus, font, grey, label, lcd_readable, lighter, menu_style, note_rect, rename_editor, s03,
    sound_color, sound_menu, white,
};
use crate::App;
use crate::pad_view::PadAct;
use deckard_model::Project;
use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, Vec2};

/// Choke's and Link's groups and modes, and the pads' Focus modes, as Maschine lists them.
const GROUPS: [&str; 9] = ["None", "1", "2", "3", "4", "5", "6", "7", "8"];
const MODES: [&str; 2] = ["Send", "Receive"];
const FOCUS: [&str; 2] = ["On Trigger", "Pinned"];
/// A settings row's height, and how far the pointer travels for a semitone of Key.
const SETTING: f32 = 20.0;
const KEY_STEP: f32 = 4.0;

/// A loudspeaker: its box and cone, and two waves.
fn speaker_icon(p: &Painter, r: Rect, c: Color32) {
    let at = |x: f32, y: f32| r.center() + Vec2::new(x, y);
    p.add(egui::Shape::convex_polygon(
        vec![at(-7.0, -2.5), at(-4.0, -2.5), at(0.0, -6.0), at(0.0, 6.0), at(-4.0, 2.5), at(-7.0, 2.5)],
        c,
        Stroke::NONE,
    ));
    for (x, h) in [(3.0, 3.0), (6.0, 5.5)] {
        p.add(egui::Shape::line(vec![at(x - 1.0, -h), at(x, 0.0), at(x - 1.0, h)], Stroke::new(1.5, c)));
    }
}

/// The controller's pads: a block of squares.
fn pads_icon(p: &Painter, r: Rect, c: Color32) {
    for i in 0..9 {
        let o = Vec2::new((i % 3) as f32 * 5.0 - 7.0, (i / 3) as f32 * 5.0 - 7.0);
        p.rect_filled(Rect::from_min_size(r.center() + o, Vec2::splat(4.0)), 1.0, c);
    }
}

/// The speaker (Audition) and Pad View buttons, in the 24-high strip under the group's
/// name at the top of the sound column `col`.
pub(super) fn title_buttons(ui: &mut Ui, app: &App, col: Rect, acts: &mut Vec<Act>) {
    type Button = (&'static str, bool, &'static str, fn(&Painter, Rect, Color32), fn(bool) -> PadAct);
    let buttons: [Button; 2] = [
        (
            "audition button",
            app.settings.audition,
            "Audition: play a sound when you click it, and notes as you select them",
            speaker_icon,
            PadAct::Audition,
        ),
        ("pad view button", app.settings.pad_view, "Pad View", pads_icon, PadAct::Open),
    ];
    for (i, (name, on, tip, draw, act)) in buttons.into_iter().enumerate() {
        let r = Rect::from_min_size(Pos2::new(col.left() + 4.0 + i as f32 * 24.0, col.top() + 32.0), Vec2::splat(24.0));
        note_rect(ui, name, r);
        let resp = ui.interact(r, ui.id().with(name), Sense::click()).on_hover_text(tip);
        if on {
            ui.painter().rect_filled(r.shrink(2.0), 3.0, s03());
        } else if resp.hovered() {
            ui.painter().rect_filled(r.shrink(2.0), 3.0, white(20));
        }
        draw(ui.painter(), r, if on { white(245) } else { white(143) });
        if resp.clicked() {
            acts.push(Act::Pad(act(!on)));
        }
    }
}

/// The sound list in both the pattern editor and Sampling auditions the row outside its mute box.
pub(super) fn sound_row_input(ui: &mut Ui, app: &App, p: &Project, row: Rect, list: Rect, sound: usize, name: &str, acts: &mut Vec<Act>) {
    super::row_input(ui, app, p, row, list, deckard_doc::Target::Sound(app.group, sound), name, Act::FocusSound(sound), acts);
    audition_press(ui, app, p, row.with_max_x(super::mute_box(row).left() - 3.0).intersect(list), sound, acts);
}

/// With Audition on, pressing `rect` plays `sound` at its base key while it's held.
/// (It only reads the pointer: a click or a drag there goes where it went before. A
/// press on something over `rect`, a menu or a window, is that thing's; so is one in
/// the box the sound's name is typed into.)
fn audition_press(ui: &Ui, app: &App, p: &Project, rect: Rect, sound: usize, acts: &mut Vec<Act>) {
    if !app.settings.audition || app.renaming == Some(deckard_doc::Target::Sound(app.group, sound)) {
        return;
    }
    let Some(key) = p.groups.get(app.group).and_then(|g| g.sounds.get(sound)).map(|s| s.channel.base_key) else { return };
    let at = ui.input(|i| i.pointer.press_origin().filter(|o| i.pointer.primary_pressed() && rect.contains(*o)));
    if at.is_some_and(|o| ui.ctx().layer_id_at(o) == Some(ui.layer_id())) {
        acts.push(Act::HoldPitch(app.group, sound, key.clamp(0, 127)));
    }
}

/// Pad `i`'s place (0-based) in the 4 by 4 `grid`: pad 1 at the bottom left, 16 at the
/// top right, as the controller's; 2 between pads and 1 round them.
fn pad_rect(grid: Rect, i: usize) -> Rect {
    let size = (grid.size() - Vec2::splat(2.0 + 3.0 * 2.0)) / 4.0;
    let (col, row) = ((i % 4) as f32, (3 - i / 4) as f32);
    Rect::from_min_size(grid.min + Vec2::splat(1.0) + Vec2::new(col, row) * (size + Vec2::splat(2.0)), size)
}

/// What a test reads to see a setting as the Pad view shows it.
pub(crate) fn shown_id(setting: &str) -> egui::Id {
    egui::Id::new(("pad-view-shown", setting))
}

/// The Pad view, in place of the sound list in `rect`: the group's sounds as pads, and
/// the selected sounds' settings under them. Returns the list's rows left to draw: none.
pub(super) fn panel(ui: &mut Ui, app: &App, p: &Project, rect: Rect, acts: &mut Vec<Act>) -> std::ops::Range<usize> {
    let Some(group) = p.groups.get(app.group) else { return 0..0 };
    // The pads fill the column's width, as tall as leaves room for the settings (square
    // at most).
    let height = (rect.height() - 4.0 * SETTING - 6.0).clamp(4.0 * 16.0, rect.width());
    let grid = Rect::from_min_size(rect.min, Vec2::new(rect.width(), height));
    let painter = ui.painter_at(rect);
    for i in 0..16 {
        let r = pad_rect(grid, i);
        note_rect(ui, &format!("pad {}", i + 1), r);
        let sound = group.sounds.get(i);
        let used = sound.is_some_and(|s| !s.name.is_empty() || !s.instrument.is_empty());
        let selected = sound.is_some() && app.is_sound_selected(app.group, i);
        let lit = app.lit.contains(&(app.group, i));
        let color = sound_color(p, app.group, i);
        let fill = match sound {
            _ if lit => lighter(if used { color } else { grey(0x9B) }),
            Some(s) if s.muted && used => grey(0x40),
            Some(_) if used && selected => color,
            Some(_) if used => color.gamma_multiply(0.5),
            _ => white(12),
        };
        painter.rect_filled(r, 2.0, fill);
        if selected && !used {
            painter.rect_stroke(r, 2.0, Stroke::new(1.0, white(142)), StrokeKind::Inside);
        }
        let ink = lcd_readable(fill).filter(|_| used || lit).unwrap_or(white(if selected { 245 } else { 142 }));
        painter.text(r.left_bottom() + Vec2::new(4.0, -3.0), Align2::LEFT_BOTTOM, (i + 1).to_string(), font(11.0), ink);
        let target = deckard_doc::Target::Sound(app.group, i);
        if let Some(s) = sound.filter(|_| app.renaming == Some(target)) {
            // (Rename, from the pad's menu or ⌘R: the name's box over the pad.)
            let wide = Rect::from_center_size(r.center(), Vec2::new(r.width().max(96.0), 20.0));
            rename_editor(
                ui,
                wide.translate(Vec2::new((rect.left() - wide.left()).max(0.0) + (rect.right() - wide.right()).min(0.0), 0.0)),
                target,
                &s.name,
                acts,
            );
        } else if sound.is_some() {
            pad_input(ui, app, p, r.intersect(rect), i, acts);
        }
    }
    settings(ui, app, Rect::from_min_max(Pos2::new(rect.left(), grid.bottom() + 6.0), rect.max), acts);
    0..0
}

/// A pad's clicks: as its row's in the sound list (focus, the selection, the sound's
/// menu, a sample or sound dropped on it), and Audition's press.
fn pad_input(ui: &mut Ui, app: &App, p: &Project, r: Rect, sound: usize, acts: &mut Vec<Act>) {
    ui.ctx().data_mut(|d| d.get_temp_mut_or_default::<Vec<(Rect, (usize, usize))>>(egui::Id::new(DROP_ROWS)).push((r, (app.group, sound))));
    let over = app.file_drag.is_some_and(|at| r.contains(at))
        || ui.input(|i| i.pointer.hover_pos()).is_some_and(|at| r.contains(at))
            && (egui::DragAndDrop::payload::<super::browser::Dragged>(ui.ctx()).is_some()
                || egui::DragAndDrop::payload::<super::browser::DraggedFile>(ui.ctx()).is_some()
                || egui::DragAndDrop::payload::<super::sampling::DraggedTake>(ui.ctx()).is_some()
                || egui::DragAndDrop::payload::<super::sampling::DraggedSlice>(ui.ctx()).is_some()
                || egui::DragAndDrop::payload::<crate::scrolling_sampler::DraggedSelection>(ui.ctx()).is_some());
    if over {
        ui.painter().rect_stroke(r.shrink(1.0), 2.0, Stroke::new(2.0, Color32::WHITE), StrokeKind::Inside);
    }
    let flash = ui.ctx().data(|d| d.get_temp::<(f64, Color32, f32)>(egui::Id::new(("slice-drop-flash-pad", app.group, sound))));
    let dt = flash.map(|(t0, _, _)| (ui.input(|i| i.time) - t0) as f32).unwrap_or(-1.0);
    let dur = flash.map(|(_, _, d)| d).unwrap_or(0.225);
    let progress = (dt >= 0.0 && dt < dur).then(|| (dt / dur).clamp(0.0, 1.0));
    if let (Some((_, col, _)), Some(prog)) = (flash, progress) {
        let bar = Rect::from_min_max(Pos2::new(r.min.x + 2.0, r.max.y - 6.0), Pos2::new(r.max.x - 2.0, r.max.y - 2.0));
        let fill = Rect::from_min_max(bar.min, Pos2::new(bar.min.x + bar.width() * prog, bar.max.y));
        ui.painter().rect_filled(fill, 1.0, col.gamma_multiply(0.45));
        ui.ctx().request_repaint();
    }
    let resp = ui.interact(r, ui.id().with(("pad", sound)), Sense::click());
    if resp.clicked() || resp.secondary_clicked() {
        acts.push(Act::KeyFocus(KeyFocus::Sounds));
    }
    if resp.clicked() {
        let (shift, toggle) = ui.input(|i| (i.modifiers.shift, i.modifiers.command));
        acts.push(Act::ClickSound { sound, shift, toggle });
    } else if resp.secondary_clicked() {
        acts.push(Act::FocusSelectedSound(sound));
    }
    resp.menu_on_right_click(|ui| sound_menu(ui, app, p, app.group, sound, acts));
    audition_press(ui, app, p, r, sound, acts);
}

/// A value of a settings row in `r`: what it shows, and its clicks.
fn value(ui: &mut Ui, r: Rect, name: &str, shown: &str, sense: Sense) -> egui::Response {
    ui.ctx().data_mut(|d| d.insert_temp(shown_id(name), shown.to_string()));
    note_rect(ui, &format!("pad setting {name}"), r);
    let resp = ui.interact(r, ui.id().with(("pad setting", name)), sense);
    if resp.hovered() || resp.dragged() {
        ui.painter().rect_filled(r, 2.0, white(20));
    }
    label(ui.painter(), r, 4.0, shown, 11.0, white(245));
    resp
}

/// A value picked from `list` (`None` shown: the selected sounds differ, MULTI).
fn choice(ui: &mut Ui, r: Rect, name: &str, list: &[&str], at: Option<i64>, acts: &mut Vec<Act>, act: impl Fn(i64) -> PadAct) {
    let shown = at.map_or("MULTI", |i| list.get(i as usize).copied().unwrap_or("?"));
    let resp = value(ui, r, name, shown, Sense::click());
    egui::Popup::menu(&resp).style(menu_style).show(|ui| {
        for (i, item) in list.iter().enumerate() {
            if ui.selectable_label(at == Some(i as i64), *item).clicked() {
                acts.push(Act::Pad(act(i as i64)));
                ui.close();
            }
        }
    });
}

/// Key: a drag up or down moves it by semitones, a double-click types it. With several
/// sounds of different keys (MULTI) the drag transposes them all, and shows by how much.
fn key(ui: &mut Ui, app: &App, r: Rect, acts: &mut Vec<Act>) {
    let at = app.pad_setting_shown("base_key");
    let id = ui.id().with("pad key drag");
    // Where the drag began and the semitones it has moved the key by since.
    let drag: Option<(f32, i64)> = ui.data(|d| d.get_temp(id));
    let shown = match (at, drag) {
        (Some(key), _) => crate::keys::note_name(key),
        (None, Some((_, by))) if by != 0 => format!("{by:+}"),
        (None, _) => "MULTI".to_string(),
    };
    let resp = value(ui, r, "base_key", &shown, Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
    let y = resp.interact_pointer_pos().map(|at| at.y);
    if resp.drag_started() {
        ui.data_mut(|d| d.insert_temp(id, (y.unwrap_or(r.center().y), 0i64)));
    } else if resp.dragged()
        && let (Some((from, done)), Some(y)) = (drag, y)
    {
        let by = ((from - y) / KEY_STEP) as i64;
        if by != done {
            acts.push(Act::Pad(PadAct::KeyBy(by - done)));
            ui.data_mut(|d| d.insert_temp(id, (from, by)));
            // (What's shown was worked out before this: show the new value next frame.)
            ui.ctx().request_repaint();
        }
    } else if drag.is_some() && !resp.dragged() {
        ui.data_mut(|d| d.remove::<(f32, i64)>(id));
    }
    if let Some(typed) = super::value_entry::entry(ui, &resp, &shown)
        && let Some(key) = crate::pad_view::key_typed(&typed)
    {
        acts.push(Act::Pad(PadAct::Setting("base_key", key)));
    }
}

/// The selected sounds' Key, Choke and Link, and the pads' Focus mode, in rows from
/// the top of `rect`.
fn settings(ui: &mut Ui, app: &App, rect: Rect, acts: &mut Vec<Act>) {
    let painter = ui.painter_at(rect);
    let row = |i: usize| Rect::from_min_size(Pos2::new(rect.left(), rect.top() + i as f32 * SETTING), Vec2::new(rect.width(), SETTING));
    // A row's values: one over the rest of the row, or two side by side.
    let (x, mid) = (rect.left() + 56.0, rect.left() + 56.0 + (rect.width() - 60.0) * 0.42);
    let whole = |i: usize| Rect::from_min_max(Pos2::new(x, row(i).top() + 1.0), Pos2::new(rect.right() - 4.0, row(i).bottom() - 1.0));
    let halves = |i: usize| (whole(i).with_max_x(mid - 2.0), whole(i).with_min_x(mid));
    for (i, name) in ["Key", "Choke", "Link", "On Focus"].into_iter().enumerate() {
        label(&painter, row(i), 8.0, name, 11.0, white(142));
    }
    key(ui, app, whole(0), acts);
    for (i, group, mode) in [(1, "choke_group", "choke_mode"), (2, "link_group", "link_mode")] {
        let (a, b) = halves(i);
        choice(ui, a, group, &GROUPS, app.pad_setting_shown(group), acts, |v| PadAct::Setting(group, v));
        choice(ui, b, mode, &MODES, app.pad_setting_shown(mode), acts, |v| PadAct::Setting(mode, v));
    }
    choice(ui, whole(3), "focus", &FOCUS, Some(i64::from(app.settings.focus_pinned)), acts, |v| PadAct::FocusPinned(v == 1));
}
