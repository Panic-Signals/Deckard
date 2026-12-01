//! Song arranger and clip-lane rendering.

use super::*;

/// Actions available when creating content directly from an absolute Song
/// timeline position.
pub(super) fn song_timeline_menu(ui: &mut Ui, tick: i64, acts: &mut Vec<Act>) {
    if ui.button("Insert Clip").clicked() {
        acts.push(Act::CreateClip(tick));
        ui.close();
    }
    if ui.button("Add Scene").clicked() {
        acts.push(Act::AddSceneToSong);
        ui.close();
    }
}

fn song_group_lane_menu(ui: &mut Ui, group: usize, tick: i64, acts: &mut Vec<Act>) {
    if ui.button("Insert Clip").clicked() {
        acts.push(Act::CreateClipIn(group, tick));
        ui.close();
    }
    if ui.button("Add Scene").clicked() {
        acts.push(Act::AddSceneToSong);
        ui.close();
    }
}
pub(super) fn song_view(ui: &mut Ui, app: &App, p: &Project, rect: Rect, head: Option<Playhead>, acts: &mut Vec<Act>) {
    view_switch(ui, app, rect, acts);
    let col = Rect::from_min_size(Pos2::new(rect.left() + STRIP + 1.0, rect.top()), Vec2::new(COLUMN, rect.height()));
    let ed = Rect::from_min_max(Pos2::new(col.right() + 1.0, rect.top()), rect.max);
    let painter = ui.painter_at(rect);
    painter.rect_filled(col, 0.0, s05());
    painter.rect_filled(ed, 0.0, s05());

    // Column title: 32 + timeline 18.
    let title = Rect::from_min_size(col.min, Vec2::new(COLUMN, 32.0));
    label(&painter, title, 8.0, "Song", 15.0, white(245));
    let rows_top = col.top() + 50.0;
    let rows = Rect::from_min_max(Pos2::new(rect.left(), rows_top), rect.max);
    let y0 = scroll(ui, "song-rows", rows, (p.groups.len() + 1) as f32 * ROW);
    let row_painter = painter.with_clip_rect(Rect::from_min_max(Pos2::new(col.left(), rows_top), col.max));
    for g in 0..p.groups.len() {
        let r = Rect::from_min_size(Pos2::new(col.left(), rows_top + g as f32 * ROW - y0), Vec2::new(COLUMN, ROW));
        if !r.intersects(rows) {
            continue;
        }
        let gr = &p.groups[g];
        group_row(
            &row_painter,
            r,
            &group_id(g),
            &group_name(p, g),
            Some(group_color(p, g)),
            g == app.group,
            gr.muted,
            app.lit.iter().any(|&(lg, _)| lg == g),
            s05(),
            app.meter(g, None),
        );
        row_input(ui, app, p, r, rows, Target::Group(g), &gr.name, Act::FocusGroup(g), acts);
    }
    // "+" after the last group: a new empty group.
    let plus = Rect::from_min_size(Pos2::new(col.left(), rows_top + p.groups.len() as f32 * ROW - y0), Vec2::new(COLUMN, ROW));
    if plus.intersects(rows) {
        let resp = ui.interact(plus.intersect(rows), ui.id().with("song-add-group"), Sense::click());
        if resp.hovered() {
            row_painter.rect_filled(plus.shrink(1.0), 2.0, s03());
        }
        plus_glyph(&row_painter, Pos2::new(plus.left() + 16.0, plus.center().y), 16.0, white(if resp.hovered() { 245 } else { 142 }));
        if resp.on_hover_text("New group").clicked() {
            acts.push(Act::AddGroup);
        }
    }

    // Editor: sections bar (32), timeline (18), tracks.
    let bar = p.bar_length().max(1) as f32;
    let clips_end = p.groups.iter().flat_map(|g| &g.clips).map(|c| c.position + c.length).max().unwrap_or(0);
    let loop_end = app.song_loop.map_or(0, |(_, end)| end);
    // Keep enough editable Song canvas past the arrangement for an empty
    // section/loop tail to remain visible and draggable.
    let song_end = p.arrangement_length().max(clips_end).max(loop_end);
    let total = song_end as f32 / bar;
    let secs = Rect::from_min_size(ed.min, Vec2::new(ed.width(), 32.0));
    ui.data_mut(|d| d.insert_temp(egui::Id::new("deckard-sections"), secs));
    let timeline = Rect::from_min_size(Pos2::new(ed.left(), secs.bottom()), Vec2::new(ed.width(), 18.0));
    // Leave room for the "+" after the last section.
    let ppb = ((ed.width() - 40.0) / total.max(16.0)).max(12.0);
    let hx = hscroll(ui, "song-x", ed, total.max(16.0) * ppb);
    let x_of = |ticks: f64| ed.left() + ticks as f32 / bar * ppb - hx;
    let tl_resp = ui.interact(timeline, ui.id().with("song-timeline"), Sense::click());
    if app.playing.is_none()
        && tl_resp.double_clicked()
        && let Some(pos) = tl_resp.interact_pointer_pos()
    {
        let raw = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
        let snap = app.grid.max(1);
        let tick = (raw as f64 / snap as f64).round() as i64 * snap;
        acts.push(Act::CreateClip(tick.max(0)));
    } else if tl_resp.clicked()
        && let Some(pos) = tl_resp.interact_pointer_pos()
    {
        let free = ui.input(|i| i.modifiers.shift);
        let raw = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
        let snap = app.grid.max(1);
        let tick = if free { raw } else { (raw as f64 / snap as f64).round() as i64 * snap };
        acts.push(Act::SeekArrangement(tick.max(0)));
    }
    if let Some(pos) = tl_resp.interact_pointer_pos() {
        let raw = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
        let snap = app.grid.max(1);
        let tick = (raw as f64 / snap as f64).round() as i64 * snap;
        tl_resp.menu_on_right_click(|ui| song_timeline_menu(ui, tick.max(0), acts));
    }
    let tracks = Rect::from_min_max(Pos2::new(ed.left(), rows_top), ed.max);
    if app.looping && app.song_view {
        let (loop_start, loop_end) = app.song_loop.unwrap_or((0, p.arrangement_length().max(0)));
        let region = Rect::from_min_max(
            Pos2::new(x_of(loop_start as f64).max(ed.left()), timeline.top()),
            Pos2::new(x_of(loop_end as f64).min(ed.right()), timeline.bottom()),
        );
        let edge_zone = if region.width() < 48.0 { region.width() * 0.22 } else { 14.0 };
        let region_fill = Color32::from_rgba_unmultiplied(PLAY_ON.r(), PLAY_ON.g(), PLAY_ON.b(), 38);
        let region_outline = Color32::from_rgba_unmultiplied(PLAY_ON.r(), PLAY_ON.g(), PLAY_ON.b(), 255);
        painter.rect_filled(region, 2.0, region_fill);
        painter.rect_stroke(region, 2.0, Stroke::new(1.0, region_outline), egui::StrokeKind::Inside);
        painter.hline(region.x_range(), region.top(), Stroke::new(1.0, region_outline));
        painter.hline(region.x_range(), region.bottom() - 1.0, Stroke::new(1.0, region_outline));
        let id = ui.id().with("song-loop-region");
        let handle_y = 10.0;
        let left_handle = Rect::from_min_max(
            Pos2::new(region.left() - edge_zone, region.top() - handle_y),
            Pos2::new(region.left() + edge_zone, region.bottom() + handle_y),
        );
        let right_handle = Rect::from_min_max(
            Pos2::new(region.right() - edge_zone, region.top() - handle_y),
            Pos2::new(region.right() + edge_zone, region.bottom() + handle_y),
        );
        // Loop controls should capture drags, not ordinary clicks. A plain click
        // must fall through to the ruler and seek the Song playhead.
        let left_resp = ui.interact(left_handle, id.with("left"), Sense::click_and_drag());
        let right_resp = ui.interact(right_handle, id.with("right"), Sense::click_and_drag());
        let body_region =
            Rect::from_min_max(Pos2::new(region.left() + edge_zone, region.top()), Pos2::new(region.right() - edge_zone, region.bottom()));
        let body_resp = if body_region.width() > 0.0 {
            ui.interact(body_region, id.with("body"), Sense::click_and_drag())
        } else {
            ui.interact(Rect::NOTHING, id.with("body"), Sense::click_and_drag())
        };
        if left_resp.hovered() || left_resp.dragged() || right_resp.hovered() || right_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        let resp = if left_resp.dragged() || left_resp.drag_stopped() {
            left_resp.clone()
        } else if right_resp.dragged() || right_resp.drag_stopped() {
            right_resp.clone()
        } else {
            body_resp.clone()
        };
        // The painted loop is an interaction layer above the ruler. Forward a
        // plain click from it as a Song seek; only an actual drag belongs to
        // loop movement or resizing.
        if !left_resp.dragged()
            && !right_resp.dragged()
            && !body_resp.dragged()
            && (left_resp.clicked() || right_resp.clicked() || body_resp.clicked())
            && !left_resp.double_clicked()
            && !right_resp.double_clicked()
            && !body_resp.double_clicked()
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            let raw = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
            let free = ui.input(|i| i.modifiers.shift);
            let snap = app.grid.max(1);
            let tick = if free { raw } else { (raw as f64 / snap as f64).round() as i64 * snap };
            acts.push(Act::SeekArrangement(tick.max(0)));
        }
        if (resp.dragged() || resp.drag_stopped())
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            let raw = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
            let snap = p.bar_length().max(1);
            let tick = (raw as f64 / snap as f64).round() as i64 * snap;
            let length = loop_end - loop_start;
            if resp.drag_started() {
                let edge = if resp.id == left_resp.id {
                    -1i8
                } else if resp.id == right_resp.id {
                    1
                } else {
                    0
                };
                ui.data_mut(|d| d.insert_temp(id.with("edge"), edge));
                if edge == 0 {
                    let grab = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
                    ui.data_mut(|d| d.insert_temp(id.with("grab"), grab - loop_start));
                }
            }
            let edge = ui.data(|d| d.get_temp::<i8>(id.with("edge"))).unwrap_or(0);
            let (start, end) = if edge < 0 {
                (tick.min(loop_end - snap).max(0), loop_end)
            } else if edge > 0 {
                (loop_start, tick.max(loop_start + snap))
            } else {
                let grab = ui.data(|d| d.get_temp::<i64>(id.with("grab"))).unwrap_or(length / 2);
                let pointer_tick = ((pos.x + hx - ed.left()) / ppb * bar).round() as i64;
                let start = ((pointer_tick - grab) as f32 / snap as f32).round() as i64 * snap;
                let start = start.max(0);
                (start, start + length)
            };
            let vertical = resp.drag_delta().y.abs() > resp.drag_delta().x.abs();
            if !vertical || edge != 0 {
                acts.push(Act::SongLoop(start, end));
            }
        }
    }
    let ep = painter.with_clip_rect(ed);
    ep.hline(timeline.x_range(), timeline.top(), Stroke::new(1.0, Color32::BLACK));
    ep.hline(timeline.x_range(), timeline.bottom(), Stroke::new(1.0, Color32::BLACK));
    // The divider is drawn after the loop fill/outline above. Restore the loop's
    // top edge on top of it so a newly painted Song loop does not appear clipped
    // by the ruler divider.
    if app.looping && app.song_view {
        let (loop_start, loop_end) = app.song_loop.unwrap_or((0, p.arrangement_length().max(0)));
        ep.hline(
            x_of(loop_start as f64).max(ed.left())..=x_of(loop_end as f64).min(ed.right()),
            timeline.top(),
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(PLAY_ON.r(), PLAY_ON.g(), PLAY_ON.b(), 255)),
        );
    }
    painter.hline(col.x_range(), rows_top - 0.5, Stroke::new(1.0, Color32::BLACK));
    let end_x = x_of(p.arrangement_length() as f64);
    ep.rect_filled(Rect::from_min_max(Pos2::new(end_x, tracks.top()), tracks.max), 0.0, s00());
    // Bars and beats.
    let step = (40.0 / ppb).ceil().max(1.0) as i64;
    for b in 0..=(total.max(16.0) as i64) {
        let x = x_of(b as f64 * bar as f64);
        ep.vline(x, tracks.y_range(), Stroke::new(1.0, white(20)));
        if b % step == 0 {
            ep.vline(x, timeline.y_range(), Stroke::new(1.0, white(40)));
            ep.text(Pos2::new(x + 6.0, timeline.center().y - 1.0), Align2::LEFT_CENTER, (b + 1).to_string(), font(12.0), white(142));
        }
    }
    let tp = painter.with_clip_rect(tracks);
    for g in 0..p.groups.len() {
        let y = rows_top + g as f32 * ROW - y0;
        if g == app.group {
            tp.rect_filled(Rect::from_min_size(Pos2::new(ed.left(), y), Vec2::new(ed.width(), ROW)), 0.0, white(12));
        }
        tp.hline(ed.x_range(), y + ROW - 0.5, Stroke::new(1.0, white(10)));
    }
    let playing_section = head.filter(|h| h.mode == Mode::Arrangement).and_then(|h| section_at(p, h.position));
    let queued = app.queued_section();
    let time = ui.input(|i| i.time);
    let mut start = 0i64;
    for (i, sec) in p.sections.iter().enumerate() {
        let (x0, x1) = (x_of(start as f64), x_of((start + sec.length) as f64));
        start += sec.length;
        if x1 < ed.left() || x0 > ed.right() {
            continue;
        }
        let r = Rect::from_min_max(Pos2::new(x0, secs.top() + 4.0), Pos2::new(x1, secs.bottom() - 4.0));
        let resp = ui.interact(r.intersect(secs), ui.id().with(("section", i)), Sense::click_and_drag());
        ui.data_mut(|d| d.insert_temp(egui::Id::new(("deckard-section", i)), r));
        // Drag the header to move the section; a line shows where it goes.
        if (resp.dragged() || resp.drag_stopped())
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            let mut acc = 0i64;
            let mut to = p.sections.len() - 1;
            for (k, sk) in p.sections.iter().enumerate() {
                if pos.x < x_of((acc + sk.length) as f64) {
                    to = k;
                    break;
                }
                acc += sk.length;
            }
            if pos.x < x_of(0.0) {
                to = 0;
            }
            if resp.drag_stopped() {
                if to != i {
                    acts.push(Act::MoveSection(i, to));
                }
            } else if to != i {
                let edge: i64 = p.sections.iter().take(if to > i { to + 1 } else { to }).map(|x| x.length).sum();
                ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("section-drop"))).vline(
                    x_of(edge as f64),
                    Rect::from_min_max(secs.min, tracks.max).y_range(),
                    Stroke::new(2.0, ink()),
                );
            }
        }
        let scene = sec.scene.filter(|&s| s < p.scenes.len());
        // The picked section is focused; a picked section waiting for the playing one
        // to end blinks.
        let blink = queued == Some(i) && (time * 4.0).sin() < 0.0;
        let focused = (app.section == Some(i) || (app.section.is_none() && playing_section == Some(i))) && !blink;
        ep.rect_filled(
            r,
            0.0,
            if focused {
                grey(0x46)
            } else if resp.hovered() {
                s03()
            } else {
                s02()
            },
        );
        if queued == Some(i) {
            ui.ctx().request_repaint_after(crate::BACKGROUND_PACE);
        }
        if playing_section == Some(i) {
            triangle(&ep, Pos2::new(r.left() + 8.0, r.center().y), 3.5, white(245));
        }
        ep.vline(x1, r.y_range(), Stroke::new(1.0, Color32::BLACK));
        if let Some(s) = scene {
            if focused {
                ep.rect_filled(Rect::from_min_max(Pos2::new(x0, r.bottom() - 3.0), r.max), 0.0, scene_color(p, s));
            }
            let indent = if playing_section == Some(i) { 16.0 } else { 7.0 };
            // A double-click (which also picks the section) renames its scene.
            if app.renaming == Some(Target::Scene(s)) && app.section == Some(i) {
                let er = Rect::from_min_max(Pos2::new(r.left() + indent, r.top() + 1.0), Pos2::new(r.right() - 2.0, r.bottom() - 4.0));
                rename_editor(ui, er.intersect(secs), Target::Scene(s), &p.scenes[s].name, acts);
            } else {
                label(&ep, r, indent, &scene_name(p, s), 12.0, white(245));
            }
            for &(g, pi) in &p.scenes[s].patterns {
                let y = rows_top + g as f32 * ROW - y0;
                let plen = pattern_len(p, g, pi);
                let mut t = 0;
                while t < sec.length {
                    let c0 = x_of((start - sec.length + t) as f64);
                    let c1 = x_of((start - sec.length + (t + plen).min(sec.length)) as f64);
                    let clip = Rect::from_min_max(Pos2::new(c0 + 0.5, y + 1.0), Pos2::new(c1 - 0.5, y + ROW - 2.0));
                    // The pattern's repeats are dark, as the patterns not in the scene
                    // are in the Ideas view.
                    // Under clips, patterns are dimmed (clips are fully coloured).
                    let c = pattern_color(p, g, pi);
                    let c = if p.groups[g].clips.is_empty() { c } else { dim(c, 0.6) };
                    tp.rect_filled(clip, 3.0, if t == 0 { c } else { dim(c, 0.3) });
                    if t == 0 {
                        label(&tp, clip, 7.0, &p.groups[g].patterns[pi].name, 12.0, black(245));
                    }
                    let cr = ui.interact(clip.intersect(tracks), ui.id().with(("clip", i, g, t)), Sense::click());
                    if cr.clicked() {
                        acts.push(Act::FocusPattern(g, pi));
                        acts.push(Act::LaunchSection(i));
                    }
                    t += plen;
                }
            }
        }
        let resp = resp.on_hover_text(
            "Click to pick the section (while the song plays, it jumps there when the playing section ends); double-click to rename its scene; right-click for more",
        );
        if resp.double_clicked() {
            if let Some(s) = scene {
                acts.push(Act::StartRename(Target::Scene(s)));
            }
        } else if resp.clicked() {
            acts.push(Act::LaunchSection(i));
        }
        resp.menu_on_right_click(|ui| section_menu(ui, p, i, acts));
    }
    clip_lanes(ui, app, p, tracks, rows_top - y0, &x_of, ppb, acts);
    // Section ends, over the headers: drag to make a section longer or shorter.
    let mut start = 0i64;
    for (i, sec) in p.sections.iter().enumerate() {
        let (x0, x1) = (x_of(start as f64), x_of((start + sec.length) as f64));
        start += sec.length;
        if x1 < ed.left() - 4.0 || x0 > ed.right() {
            continue;
        }
        let r = Rect::from_min_max(Pos2::new(x0, secs.top() + 4.0), Pos2::new(x1, secs.bottom() - 4.0));
        let edge = Rect::from_min_max(Pos2::new(x1 - 4.0, r.top()), Pos2::new(x1 + 4.0, r.bottom()));
        let er = ui
            .interact(edge.intersect(secs), ui.id().with(("section-end", i)), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
        let er = if er.dragged() {
            er.on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
        } else {
            er.on_hover_text("Drag to change the section's length")
        };
        if (er.dragged() || er.drag_stopped())
            && let Some(pos) = ui.ctx().pointer_latest_pos()
        {
            let section_start = start - sec.length;
            let ticks_at = (pos.x - x_of(0.0)) / ppb * bar;
            let bars = (((ticks_at as f64 - section_start as f64) / bar as f64).round() as i64).max(1);
            let len = bars * bar as i64;
            if er.drag_stopped() {
                if len != sec.length {
                    acts.push(Act::SectionLength(i, Some(len)));
                }
            } else {
                // The new end, and the length, while dragging.
                let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("section-len")));
                let nx = x_of((section_start + len) as f64);
                let ghost = Rect::from_min_max(Pos2::new(x0, secs.top() + 4.0), Pos2::new(nx, tracks.bottom()));
                fg.rect_stroke(ghost, 0.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
                fg.text(
                    Pos2::new(nx + 6.0, secs.center().y),
                    Align2::LEFT_CENTER,
                    format!("{bars} bar{}", if bars == 1 { "" } else { "s" }),
                    font(12.0),
                    ink(),
                );
            }
        }
    }
    // "+" after the last section: a new section playing the focused scene.
    // It is available as soon as an Idea scene exists, including when the Song
    // arrangement is still empty.
    if !p.scenes.is_empty() {
        let plus = Rect::from_min_size(Pos2::new(end_x + 1.0, secs.top() + 4.0), Vec2::new(27.0, secs.height() - 8.0));
        let resp = ui.interact(plus.intersect(secs), ui.id().with("add-section"), Sense::click());
        ep.rect_filled(plus, 0.0, if resp.hovered() { s03() } else { s01() });
        plus_glyph(&ep, plus.center(), 16.0, white(if resp.hovered() { 245 } else { 142 }));
        if resp.on_hover_text(format!("New section playing {}", scene_name(p, app.scene.min(p.scenes.len() - 1)))).clicked() {
            acts.push(Act::AddSection(app.scene.min(p.scenes.len() - 1)));
        }
    }
    if let Some(h) = head.filter(|h| h.mode == Mode::Arrangement) {
        let x = x_of(h.position);
        ep.vline(x, Rect::from_min_max(timeline.min, ed.max).y_range(), Stroke::new(1.0, ink()));
    }
}

/// The groups' clips over their rows (drawn over the patterns they replace), fully
/// coloured: click to select, drag to move (by bars), drag the end to resize,
/// right-click for Duplicate, Double, Delete.
#[allow(clippy::too_many_arguments)]
fn clip_lanes(ui: &mut Ui, app: &App, p: &Project, tracks: Rect, top: f32, x_of: &dyn Fn(f64) -> f32, ppb: f32, acts: &mut Vec<Act>) {
    let bar = p.bar_length().max(1);
    let tp = ui.painter_at(tracks);
    let snap = |ticks: f32| ((ticks / bar as f32).round() as i64 * bar).max(0);
    for (g, grp) in p.groups.iter().enumerate() {
        let y = top + g as f32 * ROW;
        // Empty portions of a group lane are creation targets. Clip rectangles
        // themselves are deliberately excluded so their drag/resize widgets own
        // all pointer events inside the clip container.
        let mut occupied: Vec<(i64, i64)> = grp.clips.iter().map(|c| (c.position.max(0), (c.position + c.length).max(0))).collect();
        occupied.sort_unstable();
        let mut cursor = 0i64;
        let mut gap = 0usize;
        for (from, to) in occupied.iter().copied() {
            if from > cursor {
                let r = Rect::from_min_max(Pos2::new(x_of(cursor as f64), y), Pos2::new(x_of(from as f64), y + ROW));
                let r = r.intersect(tracks);
                let resp = ui.interact(r, ui.id().with(("song-group-gap", g, gap)), Sense::click());
                if resp.double_clicked()
                    && let Some(pos) = resp.interact_pointer_pos()
                {
                    let tick = snap(((pos.x - x_of(0.0)) / ppb * bar as f32).round());
                    acts.push(Act::CreateClipIn(g, tick));
                }
                let pos = resp.interact_pointer_pos().unwrap_or_else(|| resp.rect.center());
                let tick = snap(((pos.x - x_of(0.0)) / ppb * bar as f32).round());
                resp.menu_on_right_click(|ui| song_group_lane_menu(ui, g, tick, acts));
                gap += 1;
            }
            cursor = cursor.max(to);
        }
        let r = Rect::from_min_max(Pos2::new(x_of(cursor as f64), y), Pos2::new(tracks.right(), y + ROW));
        let r = r.intersect(tracks);
        let resp = ui.interact(r, ui.id().with(("song-group-gap", g, gap)), Sense::click());
        if resp.double_clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let tick = snap(((pos.x - x_of(0.0)) / ppb * bar as f32).round());
            acts.push(Act::CreateClipIn(g, tick));
        }
        let pos = resp.interact_pointer_pos().unwrap_or_else(|| resp.rect.center());
        let tick = snap(((pos.x - x_of(0.0)) / ppb * bar as f32).round());
        resp.menu_on_right_click(|ui| song_group_lane_menu(ui, g, tick, acts));
        for (c, clip) in grp.clips.iter().enumerate() {
            let r = Rect::from_min_max(
                Pos2::new(x_of(clip.position as f64) + 0.5, y + 1.0),
                Pos2::new(x_of((clip.position + clip.length) as f64) - 0.5, y + ROW - 2.0),
            );
            if !r.intersects(tracks) {
                continue;
            }
            let color = inherit(grp.clip_patterns.get(clip.pattern).map_or(Color::Default, |x| x.color), group_color(p, g));
            tp.rect_filled(r, 3.0, color);
            if app.clip == Some((g, c)) {
                tp.rect_stroke(r, 3.0, Stroke::new(2.0, ink()), StrokeKind::Inside);
            }
            let name = grp.clip_patterns.get(clip.pattern).map_or("", |x| x.name.as_str());
            label(&tp, r, 7.0, if name.is_empty() { "Clip" } else { name }, 12.0, black(245));
            let body = ui.interact(r.intersect(tracks), ui.id().with(("song-clip", g, c)), Sense::click_and_drag());
            let edge = Rect::from_min_max(Pos2::new(r.right() - 4.0, r.top()), Pos2::new(r.right() + 4.0, r.bottom()));
            let er = ui
                .interact(edge.intersect(tracks), ui.id().with(("song-clip-end", g, c)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let resize_key = ui.id().with(("song-clip-resize", g, c));
            if er.drag_started() {
                ui.data_mut(|d| d.insert_temp(resize_key, clip.length));
            }
            let fg = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, ui.id().with("clip-ghost")));
            let drag_key = ui.id().with(("song-clip-drag", g, c));
            if body.drag_started()
                && let Some(origin) = ui.input(|i| i.pointer.press_origin())
            {
                ui.data_mut(|d| d.insert_temp(drag_key, (clip.position, origin, false)));
            }
            if body.drag_started() || body.clicked() {
                acts.push(Act::Clip(g, c, ClipAct::Select));
            }
            let released = body.drag_stopped()
                || (ui.input(|i| i.pointer.any_released())
                    && ui.data(|d| d.get_temp::<(i64, Pos2, bool)>(drag_key).is_some_and(|(_, _, moved)| moved)));
            if (body.dragged() || released)
                && let Some(pos) = ui.ctx().pointer_latest_pos()
                && let Some(from) = ui
                    .ctx()
                    .input(|i| i.pointer.press_origin())
                    .or_else(|| ui.data(|d| d.get_temp::<(i64, Pos2, bool)>(drag_key).map(|(_, origin, _)| origin)))
            {
                let base = ui.data(|d| d.get_temp::<(i64, Pos2, bool)>(drag_key).map(|(position, _, _)| position)).unwrap_or(clip.position);
                if body.dragged() {
                    ui.data_mut(|d| d.insert_temp(drag_key, (base, from, true)));
                }
                let to = snap(base as f32 + (pos.x - from.x) / ppb * bar as f32);
                if released {
                    ui.data_mut(|d| d.remove::<(i64, Pos2, bool)>(drag_key));
                    if to != clip.position {
                        acts.push(Act::Clip(g, c, ClipAct::Move(to)));
                    }
                } else {
                    fg.rect_stroke(
                        r.translate(Vec2::new(x_of(to as f64) - x_of(clip.position as f64), 0.0)),
                        3.0,
                        Stroke::new(2.0, ink()),
                        StrokeKind::Inside,
                    );
                }
            }
            let released =
                er.drag_stopped() || (ui.input(|i| i.pointer.any_released()) && ui.data(|d| d.get_temp::<i64>(resize_key).is_some()));
            if (er.dragged() || released)
                && let Some(pos) = ui.ctx().pointer_latest_pos()
            {
                let end = snap((pos.x - x_of(0.0)) / ppb * bar as f32).max(clip.position + bar);
                if released {
                    ui.data_mut(|d| d.remove::<i64>(resize_key));
                    if end - clip.position != clip.length {
                        acts.push(Act::Clip(g, c, ClipAct::Length(end - clip.position)));
                    }
                } else {
                    fg.rect_stroke(
                        Rect::from_min_max(r.min, Pos2::new(x_of(end as f64), r.bottom())),
                        3.0,
                        Stroke::new(2.0, ink()),
                        StrokeKind::Inside,
                    );
                }
            }
            body.on_hover_text("A clip: drag to move it, drag its end to resize, right-click for more").menu_on_right_click(|ui| {
                ui.set_min_width(150.0);
                item(ui, "Duplicate", true, || Act::Clip(g, c, ClipAct::Duplicate), acts);
                item(ui, "Double", true, || Act::Clip(g, c, ClipAct::Double), acts);
                ui.separator();
                item(ui, "Delete", true, || Act::Clip(g, c, ClipAct::Delete), acts);
            });
        }
    }
}
