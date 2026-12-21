//! The LFOs page with the modulation matrix: the LFO panel in the top half, scrolled
//! up and down, and under a divider that drags, every modulation route of the project
//! as a table, a row a route: the sound, its source, the module and parameter it
//! drives, and its mode, low, high and curve. "+ Add route" makes one on the focused
//! sound. The routes are the sounds' own (`mod_routes`, the Assignment area's MOD tab
//! edits the same ones); an edit gives a sound's whole list, as [`Act::ModRoutes`].

use super::*;
use crate::mod_slots::{Destination, destinations};
use deckard_model::mod_matrix::{ModRoute, ModSource, choices};

/// The divider's height, and the least height of either half.
const DIVIDER: f32 = 7.0;
const LEAST: f32 = 90.0;
/// The table's row height and its columns' widths (Sound, Source, Module, Parameter,
/// Depth, Curve).
const ROW: f32 = 24.0;
const COLUMNS: [(&str, f32); 6] =
    [("SOUND", 190.0), ("SOURCE", 120.0), ("MODULE", 150.0), ("PARAMETER", 150.0), ("DEPTH", 90.0), ("CURVE", 70.0)];

/// The page in `r`: the LFO panel over the matrix.
pub fn page(ui: &mut Ui, app: &App, d: &deckard_doc::Document, r: Rect, acts: &mut Vec<Act>) {
    // Where the divider is, as a share of the page (kept while the app runs).
    let key = egui::Id::new("deckard-matrix-split");
    let mut share: f32 = ui.data(|x| x.get_temp(key)).unwrap_or(0.5);
    let least = (LEAST / r.height().max(1.0)).min(0.5);
    let bar_at =
        |share: f32| Rect::from_min_size(Pos2::new(r.left(), r.top() + r.height() * share - DIVIDER / 2.0), Vec2::new(r.width(), DIVIDER));
    let resp = ui.interact(bar_at(share), key.with("bar"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
    if resp.dragged()
        && let Some(pos) = ui.ctx().pointer_latest_pos()
    {
        share = (pos.y - r.top()) / r.height().max(1.0);
    }
    if resp.double_clicked() {
        share = 0.5;
    }
    share = share.clamp(least, 1.0 - least);
    ui.data_mut(|x| x.insert_temp(key, share));
    let bar = bar_at(share);
    let top = Rect::from_min_max(r.min, Pos2::new(r.right(), bar.top()));
    let bottom = Rect::from_min_max(Pos2::new(r.left(), bar.bottom()), r.max);
    ui.data_mut(|x| x.insert_temp(egui::Id::new("deckard-matrix"), bottom));

    // The LFO panel, as tall as it needs (at least the page), scrolled in the top half.
    let content = lfo_panel::content_height(d.project()).max(r.height());
    let off = scroll(ui, "lfo-panel-y", top, content);
    let mut child = ui.new_child(UiBuilder::new().max_rect(top));
    child.set_clip_rect(top.intersect(ui.clip_rect()));
    let whole = Rect::from_min_size(Pos2::new(top.left(), top.top() - off), Vec2::new(top.width(), content));
    lfo_panel::lfo_panel(&mut child, app, d, whole, acts);

    let painter = ui.painter_at(r);
    painter.rect_filled(bar, 0.0, if resp.hovered() || resp.dragged() { s03() } else { Color32::BLACK });
    matrix(ui, app, d.project(), bottom, acts);
}

/// A sound as the table names it: "A1 / S3 – name".
fn sound_label(p: &Project, g: usize, s: usize) -> String {
    let name = p.groups.get(g).and_then(|x| x.sounds.get(s)).map_or("", |x| x.name.as_str());
    format!("{} / S{} \u{2013} {name}", group_id(g), s + 1)
}

/// A slot of a sound as the table names it: "2 Filter".
fn slot_label(sound: &deckard_model::Sound, i: usize) -> String {
    sound.slots.get(i).map_or_else(|| format!("Slot {}", i + 1), |x| format!("{} {}", i + 1, x.name))
}

/// The first parameter of sound (`g`, `s`) a route can drive that `taken` doesn't hold
/// (else the first), from slot `from` on: its slot and what it is.
fn first_destination(app: &App, p: &Project, g: usize, s: usize, from: usize, taken: &[ModRoute]) -> Option<(usize, Destination)> {
    let n = p.groups.get(g)?.sounds.get(s)?.slots.len();
    let all: Vec<(usize, Destination)> =
        (0..n).map(|k| (from + k) % n).flat_map(|i| destinations(app, g, s, i).into_iter().map(move |x| (i, x))).collect();
    let free = all.iter().find(|(i, x)| !taken.iter().any(|r| r.slot == *i && r.param == x.param)).cloned();
    free.or_else(|| all.into_iter().next())
}

/// A new route on sound (`g`, `s`): from the LFO shown (else Pressure) to its first free
/// parameter. None when the sound has nothing to drive.
pub fn new_route(app: &App, p: &Project, g: usize, s: usize) -> Option<ModRoute> {
    let taken = &p.groups.get(g)?.sounds.get(s)?.mod_routes;
    let (slot, to) = first_destination(app, p, g, s, 0, taken)?;
    let source = lfo_panel::focused(&p.lfos, app.lfo_focus).map_or(ModSource::Pressure, |l| ModSource::Lfo(l.pad));
    Some(ModRoute::new(source, slot, &to.module, to.param))
}

/// The matrix in `r`: its heading, the routes and "+ Add route".
fn matrix(ui: &mut Ui, app: &App, p: &Project, r: Rect, acts: &mut Vec<Act>) {
    ui.painter_at(r).rect_filled(r, 0.0, s00());
    let mut child =
        ui.new_child(UiBuilder::new().max_rect(r.shrink2(Vec2::new(14.0, 8.0))).layout(egui::Layout::top_down(egui::Align::Min)));
    child.set_clip_rect(r.intersect(ui.clip_rect()));
    let ui = &mut child;
    let count: usize = p.groups.iter().flat_map(|g| &g.sounds).map(|s| s.mod_routes.len()).sum();
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(format!("MOD MATRIX ({count})")).size(11.0).color(white(140)));
        ui.add_space(12.0);
        let focus = sound_label(p, app.group, app.sound);
        let route = new_route(app, p, app.group, app.sound);
        let add = ui
            .add_enabled(route.is_some(), egui::Button::new("+ Add route"))
            .on_hover_text(format!("A route on the focused sound ({focus}): pick what drives which knob"))
            .on_disabled_hover_text(format!("{focus} has no module with a knob to modulate: load an instrument or effect first"));
        if add.clicked()
            && let Some(route) = route
        {
            let mut list = p.groups[app.group].sounds[app.sound].mod_routes.clone();
            list.push(route);
            acts.push(Act::ModRoutes(app.group, app.sound, list));
        }
    });
    ui.add_space(4.0);
    egui::ScrollArea::both()
        .id_salt("mod-matrix")
        .scroll_bar_visibility(egui::containers::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                for (name, w) in COLUMNS {
                    ui.add_sized(
                        Vec2::new(w, 16.0),
                        egui::Label::new(egui::RichText::new(name).size(10.0).color(white(110))).selectable(false),
                    );
                }
            });
            if count == 0 {
                ui.label(egui::RichText::new("No routes yet: + Add route makes one on the focused sound.").weak());
            }
            for (g, grp) in p.groups.iter().enumerate() {
                for (s, snd) in grp.sounds.iter().enumerate() {
                    for i in 0..snd.mod_routes.len() {
                        ui.push_id((g, s, i), |ui| row(ui, app, p, (g, s, i), acts));
                    }
                }
            }
        });
}

/// A drop-down `w` wide showing `text`; `list` fills it when it is open.
fn pick(ui: &mut Ui, id: &str, w: f32, text: String, list: impl FnOnce(&mut Ui)) {
    egui::ComboBox::from_id_salt(id).width(w - 8.0).selected_text(text).show_ui(ui, list);
}

/// A percentage `w` wide; the new value (0..1) when it was changed.
/// Route `r`'s Depth, dragged: around the knob, negative the other way. An LFO or pitch
/// reads ±50 at most (half its Depth either side), a push ±100.
fn depth(ui: &mut Ui, w: f32, r: &ModRoute) -> Option<f32> {
    let unit = if r.swings() { 50.0 } else { 100.0 };
    let mut pct = (r.depth() * unit).round() as i32;
    let reach = unit as i32;
    let drag = egui::DragValue::new(&mut pct).range(-reach..=reach).prefix(if r.swings() { "±" } else { "" }).suffix(" %");
    let resp = ui.add_sized(Vec2::new(w - 8.0, ROW - 4.0), drag);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::DragValue, true, "Depth"));
    resp.on_hover_text("How far it moves the parameter from its knob; negative turns it the other way")
        .changed()
        .then_some(pct as f32 / unit)
}

/// Route `i` of sound (`g`, `s`) as a row; its edits as acts.
fn row(ui: &mut Ui, app: &App, p: &Project, (g, s, i): (usize, usize, usize), acts: &mut Vec<Act>) {
    let snd = &p.groups[g].sounds[s];
    let r = &snd.mod_routes[i];
    let mut n = r.clone();
    let mut gone = false;
    // The sound it moves to, and the route it is there.
    let mut moved: Option<(usize, usize, ModRoute)> = None;
    ui.horizontal(|ui| {
        ui.set_height(ROW);
        pick(ui, "sound", COLUMNS[0].1, sound_label(p, g, s), |ui| {
            for (og, grp) in p.groups.iter().enumerate() {
                for (os, other) in grp.sounds.iter().enumerate().filter(|(_, x)| !x.slots.is_empty()) {
                    if ui.selectable_label((og, os) == (g, s), sound_label(p, og, os)).clicked()
                        && (og, os) != (g, s)
                        && let Some((slot, to)) = first_destination(app, p, og, os, 0, &other.mod_routes)
                    {
                        moved = Some((og, os, ModRoute { slot, module: to.module, param: to.param, ..r.clone() }));
                    }
                }
            }
        });
        pick(ui, "source", COLUMNS[1].1, mod_routes::lfo_name(&p.lfos, r.source), |ui| {
            for src in choices(&p.lfos) {
                ui.selectable_value(&mut n.source, src, mod_routes::lfo_name(&p.lfos, src));
            }
        });
        pick(ui, "module", COLUMNS[2].1, slot_label(snd, r.slot), |ui| {
            for k in 0..snd.slots.len() {
                if ui.selectable_label(k == r.slot, slot_label(snd, k)).clicked()
                    && k != r.slot
                    && let Some((slot, to)) = first_destination(app, p, g, s, k, &snd.mod_routes).filter(|x| x.0 == k)
                {
                    (n.slot, n.module, n.param) = (slot, to.module, to.param);
                }
            }
        });
        // The parameter by its knob's name (a plug-in's parameter is only a number in the route).
        let knobs = destinations(app, g, s, r.slot);
        let name = knobs.iter().find(|x| x.param == r.param).map_or_else(|| mod_routes::param_name(r), |x| x.name.clone());
        pick(ui, "param", COLUMNS[3].1, name, |ui| {
            for to in knobs {
                if ui.selectable_label(to.param == r.param, &to.name).clicked() {
                    (n.module, n.param) = (to.module, to.param);
                }
            }
        });
        if let Some(v) = depth(ui, COLUMNS[4].1, r) {
            n.set_depth(v);
        }
        let mut curve = i32::from(r.curve);
        if ui.add_sized(Vec2::new(COLUMNS[5].1 - 8.0, ROW - 4.0), egui::DragValue::new(&mut curve).range(0..=100)).changed() {
            n.curve = curve as u8;
        }
        gone = ui.small_button("×").on_hover_text("Remove this route").clicked();
        if !mod_routes::route_live(snd, r) {
            ui.label(egui::RichText::new("inactive: another module is in that slot").weak());
        }
    });
    let mut list = snd.mod_routes.clone();
    if let Some((og, os, route)) = moved {
        list.remove(i);
        let mut there = p.groups[og].sounds[os].mod_routes.clone();
        there.push(route);
        acts.push(Act::ModRoutes(g, s, list));
        acts.push(Act::ModRoutes(og, os, there));
    } else if gone {
        list.remove(i);
        acts.push(Act::ModRoutes(g, s, list));
    } else if n != *r {
        list[i] = n;
        acts.push(Act::ModRoutes(g, s, list));
    }
}
