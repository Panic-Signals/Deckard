//! Audio clips (regions) on the Song view's Sound rows (docs/superpowers/specs,
//! "Arranger tracks"). Each is a block in its Sound's colour with its file's name and
//! waveform, hatched when the file isn't found. A click selects one; dragging its body
//! moves it along its row or onto another open Sound's row, dragging an edge trims it,
//! a right-click opens its menu. Files from the Browser, the Sampling page's takes and
//! files from the desktop dropped on a Sound's row become regions there. Moves, trims
//! and drops snap to bars; with Alt held, they don't. The selected one takes Delete, ⌘D
//! (Duplicate) and ⌘E (Split at the song's position).

use super::song_rows::{Row, Rows, SOUND_ROW};
use super::*;
use crate::regions_ui::{self, Peaks, RegionAct};
use deckard_model::region::{Region, resolved_path};
use std::path::Path;

/// How wide each edge's trim handle is.
const EDGE: f32 = 8.0;

/// Which part of a region a drag holds.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Grip {
    Body,
    Start,
    End,
}

/// The regions on the open Groups' Sound rows (`rows`, from `top`, in `tracks`), the
/// drops onto those rows, and the selected region's keys. `head` is the song's position.
#[allow(clippy::too_many_arguments)]
pub(super) fn regions(
    ui: &mut Ui,
    app: &App,
    p: &Project,
    tracks: Rect,
    rows: &Rows,
    top: f32,
    x_of: &dyn Fn(f64) -> f32,
    ppb: f32,
    head: Option<Playhead>,
    acts: &mut Vec<Act>,
) {
    let bar = p.bar_length().max(1);
    let free = ui.input(|i| i.modifiers.alt);
    let tick_at = |x: f32| ((x - x_of(0.0)) / ppb * bar as f32).round() as i64;
    let snap = |t: i64| if free { t.max(0) } else { ((t as f64 / bar as f64).round() as i64 * bar).max(0) };
    // The Sound row under `pos`, if it's on the tracks.
    let sound_at = |pos: Pos2| match rows.at(pos.y - top) {
        Some(Row::Sound(g, s)) if tracks.contains(pos) => Some((g, s)),
        _ => None,
    };
    let painter = ui.painter_at(tracks);
    let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("region-ghost")));
    let selected = app.selected_region();
    let doc_path = app.doc.as_ref().and_then(|d| d.try_borrow().ok().and_then(|d| d.path().map(Path::to_path_buf)));
    // A drag in progress, one at a time: the region (group, sound, index) and the part
    // it holds, and where the press was.
    let held = egui::Id::new("deckard-region-drag");
    let released = ui.input(|i| i.pointer.any_released() || !i.pointer.primary_down());
    let mut drawn = false;
    for (row, y) in rows.iter() {
        let Row::Sound(g, s) = row else { continue };
        let y = top + y;
        for (i, r) in p.groups[g].sounds[s].regions.iter().enumerate() {
            let x0 = x_of(r.position as f64);
            let rect = Rect::from_min_max(Pos2::new(x0, y + 2.0), Pos2::new(x_of(r.end(p) as f64).max(x0 + 2.0), y + SOUND_ROW - 3.0));
            note_rect(ui, &format!("region {g} {s} {i}"), rect);
            if !rect.intersects(tracks) {
                continue;
            }
            let file = resolved_path(doc_path.as_deref(), &r.path);
            let peaks = regions_ui::peaks(ui.ctx(), &file, r.start, r.frames);
            draw(&painter, p, (g, s), r, rect, &peaks, selected == Some((g, s, i)));

            let id = ui.id().with(("song-region", g, s, i));
            let body = ui.interact(rect.intersect(tracks), id, Sense::click_and_drag());
            let handle = |x: f32| Rect::from_min_max(Pos2::new(x - EDGE / 2.0, rect.top()), Pos2::new(x + EDGE / 2.0, rect.bottom()));
            let start = ui.interact(handle(rect.left()).intersect(tracks), id.with("start"), Sense::drag());
            let end = ui.interact(handle(rect.right()).intersect(tracks), id.with("end"), Sense::drag());
            for e in [&start, &end] {
                if e.hovered() || e.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
            }
            for (resp, grip) in [(&body, Grip::Body), (&start, Grip::Start), (&end, Grip::End)] {
                if resp.drag_started()
                    && let Some(origin) = ui.input(|i| i.pointer.press_origin())
                {
                    ui.data_mut(|d| d.insert_temp(held, ((g, s, i), grip, origin)));
                }
            }
            if body.clicked() || body.drag_started() || body.secondary_clicked() {
                acts.push(Act::Region(g, s, i, RegionAct::Select));
            }
            if let Some((at, grip, origin)) = ui.data(|d| d.get_temp::<((usize, usize, usize), Grip, Pos2)>(held))
                && at == (g, s, i)
                && let Some(pos) = ui.ctx().pointer_latest_pos()
            {
                drawn = true;
                if released {
                    ui.data_mut(|d| d.remove::<((usize, usize, usize), Grip, Pos2)>(held));
                }
                match grip {
                    Grip::Body => {
                        let to = snap(r.position + ((pos.x - origin.x) / ppb * bar as f32).round() as i64);
                        // Only onto a Sound's row: a Group's row (or a closed Group) refuses it.
                        let onto = sound_at(pos);
                        if released {
                            if let Some(onto) = onto
                                && (onto != (g, s) || to != r.position)
                            {
                                acts.push(Act::Region(g, s, i, RegionAct::Move(onto, to)));
                            }
                        } else if let Some(row_top) = onto.and_then(|(og, os)| rows.sound_top(og, os)) {
                            let ghost = rect.translate(Vec2::new(x_of(to as f64) - rect.left(), top + row_top - y));
                            fg.rect_stroke(ghost, 3.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
                        }
                    }
                    Grip::Start => {
                        let to = snap(tick_at(pos.x));
                        if released {
                            if to != r.position {
                                acts.push(Act::Region(g, s, i, RegionAct::TrimStart(to)));
                            }
                        } else {
                            let ghost = Rect::from_min_max(Pos2::new(x_of(to as f64).min(rect.right() - 1.0), rect.top()), rect.max);
                            fg.rect_stroke(ghost, 3.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
                        }
                    }
                    Grip::End => {
                        let to = snap(tick_at(pos.x));
                        if released {
                            if to != r.end(p) {
                                acts.push(Act::Region(g, s, i, RegionAct::TrimEnd(to)));
                            }
                        } else {
                            let ghost = Rect::from_min_max(rect.min, Pos2::new(x_of(to as f64).max(rect.left() + 1.0), rect.bottom()));
                            fg.rect_stroke(ghost, 3.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
                        }
                    }
                }
            }
            let pointer = ui.ctx().pointer_latest_pos().map_or(r.position, |pos| tick_at(pos.x));
            let tick = song_menus::menu_tick(ui, &body, pointer);
            let hint = match peaks {
                Peaks::Missing => format!("{}: the file isn't found", r.path),
                _ => "An audio clip: drag to move it, drag an edge to trim it, right-click for more".into(),
            };
            body.on_hover_text(hint).menu_on_right_click(|ui| song_menus::region_menu(ui, p, (g, s, i), tick, acts));
        }
    }
    // Let go of where its region wasn't drawn (scrolled away, its Group closed): it does
    // nothing, then or when it's drawn again.
    if !drawn && released {
        ui.data_mut(|d| d.remove::<((usize, usize, usize), Grip, Pos2)>(held));
    }
    drops(ui, app, tracks, &sound_at, &|x| snap(tick_at(x)), rows, top, acts);
    keys(ui, app, p, head, acts);
}

/// Region `r` of Sound (`g`, `s`) in `rect`: its colour, waveform and file's name, or
/// hatched with its name when the file is missing; outlined when selected.
fn draw(painter: &Painter, p: &Project, (g, s): (usize, usize), r: &Region, rect: Rect, peaks: &Peaks, selected: bool) {
    let name = Path::new(&r.path).file_name().map_or_else(|| r.path.clone(), |n| n.to_string_lossy().into_owned());
    let title = Rect::from_min_size(rect.min, Vec2::new(rect.width(), 14.0));
    match peaks {
        Peaks::Missing => {
            painter.rect_filled(rect, 3.0, s03());
            hatch(painter, rect, Stroke::new(1.0, white(40)));
            label(painter, title, 5.0, &name, 11.0, white(142));
        }
        _ => {
            let color = sound_color(p, g, s);
            painter.rect_filled(rect, 3.0, color);
            if let Peaks::Ready(peaks) = peaks
                && !peaks.is_empty()
            {
                let band = Rect::from_min_max(Pos2::new(rect.left(), title.bottom()), Pos2::new(rect.right(), rect.bottom() - 1.0));
                let (mid, half) = (band.center().y, band.height() * 0.5);
                let clip = painter.clip_rect();
                let (x0, x1) = (rect.left().max(clip.left()).floor(), rect.right().min(clip.right()));
                let mut x = x0;
                while x < x1 {
                    let f = ((x + 0.5 - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    let (lo, hi) = peaks[((f * peaks.len() as f32) as usize).min(peaks.len() - 1)];
                    painter.vline(x + 0.5, (mid - hi * half)..=(mid - lo * half).max(mid - hi * half + 1.0), Stroke::new(1.0, black(150)));
                    x += 1.0;
                }
            }
            label(painter, title, 5.0, &name, 11.0, black(245));
        }
    }
    if selected {
        painter.rect_stroke(rect, 3.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
    }
}

/// Diagonal lines across `rect`, each cut to it.
fn hatch(painter: &Painter, rect: Rect, stroke: Stroke) {
    let h = rect.height();
    let mut c = rect.left() - h;
    while c < rect.right() {
        // The line through (c, bottom) and (c + h, top).
        let (a, b) = (c.max(rect.left()), (c + h).min(rect.right()));
        if b > a {
            painter.line_segment([Pos2::new(a, rect.bottom() - (a - c)), Pos2::new(b, rect.bottom() - (b - c))], stroke);
        }
        c += 7.0;
    }
}

/// Files dropped on a Sound's row: the Browser's (its files and its sample results), the
/// Sampling page's takes and the desktop's, at the tick `tick_at` gives for the pointer. The row lights while they're
/// over it.
#[allow(clippy::too_many_arguments)]
fn drops(
    ui: &Ui,
    app: &App,
    tracks: Rect,
    sound_at: &dyn Fn(Pos2) -> Option<(usize, usize)>,
    tick_at: &dyn Fn(f32) -> i64,
    rows: &Rows,
    top: f32,
    acts: &mut Vec<Act>,
) {
    let lit = |(g, s): (usize, usize)| {
        if let Some(y) = rows.sound_top(g, s) {
            let lane = Rect::from_x_y_ranges(tracks.x_range(), (top + y)..=(top + y + SOUND_ROW));
            ui.painter_at(tracks).rect_stroke(lane.shrink(1.0), 0.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
        }
    };
    let ctx = ui.ctx();
    // A Browser result only if it's a sample (another kind is left for its own drop).
    let browsed = egui::DragAndDrop::payload::<browser::Dragged>(ctx).and_then(|d| app.browser_sample(d.0));
    let carried = egui::DragAndDrop::has_payload_of_type::<browser::DraggedFile>(ctx)
        || egui::DragAndDrop::has_payload_of_type::<sampling::DraggedTake>(ctx)
        || browsed.is_some();
    if carried
        && let Some(pos) = ctx.pointer_latest_pos()
        && let Some((g, s)) = sound_at(pos)
    {
        lit((g, s));
        // (`take_payload` empties the payload whatever its type: only the right one.)
        if ui.input(|i| i.pointer.any_released()) {
            let file = if egui::DragAndDrop::has_payload_of_type::<browser::DraggedFile>(ctx) {
                egui::DragAndDrop::take_payload::<browser::DraggedFile>(ctx).map(|f| f.0.clone())
            } else if browsed.is_some() {
                egui::DragAndDrop::take_payload::<browser::Dragged>(ctx).and(browsed)
            } else {
                egui::DragAndDrop::take_payload::<sampling::DraggedTake>(ctx).map(|f| f.0.clone())
            };
            if let Some(file) = file {
                acts.push(Act::DropAudio(g, s, tick_at(pos.x), file));
            }
        }
    }
    // From the desktop: the first audio file (the app's own drop handling then leaves
    // them all alone, see `App::drop_audio`).
    if let Some(pos) = app.file_drag
        && let Some((g, s)) = sound_at(pos)
    {
        lit((g, s));
        let file = ui.input(|i| {
            i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).find(|p| !p.as_os_str().is_empty() && crate::is_sample_file(p))
        });
        if let Some(file) = file {
            acts.push(Act::DropAudio(g, s, tick_at(pos.x), file));
        }
    }
}

/// The selected region's keys, while the keyboard isn't the Sound or Group list's (or
/// typing): Delete / Backspace delete it, ⌘D duplicates it, ⌘E splits it at the song's
/// position.
///
/// They're the region's only while selecting it was the user's last pick: selecting it
/// lets go of the pattern clip, the notes and the lane's span, so one of those picked
/// since, or a press in the Pattern Editor, is a newer pick, and the region is
/// deselected (this is the one place that decides).
fn keys(ui: &Ui, app: &App, p: &Project, head: Option<Playhead>, acts: &mut Vec<Act>) {
    let Some((g, s, i)) = app.selected_region() else { return };
    let editor = ui.data(|d| [d.get_temp::<Rect>(egui::Id::new("deckard-grid")), d.get_temp::<Rect>(egui::Id::new("deckard-lane"))]);
    let in_editor =
        ui.input(|i| i.pointer.any_pressed() && i.pointer.press_origin().is_some_and(|at| editor.iter().flatten().any(|r| r.contains(at))));
    if app.clip.is_some() || !app.selected.is_empty() || app.lane_span.is_some() || in_editor {
        regions_ui::deselect();
        return;
    }
    if ui.ctx().egui_wants_keyboard_input() || app.renaming.is_some() || app.key_focus != KeyFocus::Events {
        return;
    }
    let Some(r) = p.groups.get(g).and_then(|x| x.sounds.get(s)).and_then(|x| x.regions.get(i)) else { return };
    if ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
        acts.push(Act::Region(g, s, i, RegionAct::Delete));
        return;
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::D)) {
        acts.push(Act::Region(g, s, i, RegionAct::Duplicate));
        return;
    }
    if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::E))
        && let Some(h) = head.filter(|h| h.mode == Mode::Arrangement)
    {
        let at = h.position.round() as i64;
        if at > r.position && at < r.end(p) {
            acts.push(Act::Region(g, s, i, RegionAct::Split(at)));
        }
    }
}
