//! The top bar: menus, transport, project display and audio meters.

use super::{
    Act, Edit, PLAY_ON, REC_ON, SwingField, apply, db, deckard_logo, field, font, grey, ink, label, note_rect, position_string, s02, s03,
    scene_color, scene_name, section_at, sync_lcd, triangle, value_entry, white,
};
use crate::App;
use deckard_doc::Target;
use deckard_engine::Mode;
use deckard_model::{Project, Swing};
use eframe::egui::{self, Align2, Color32, Painter, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2};

#[cfg(test)]
#[path = "header_icon_tests.rs"]
mod header_icon_tests;

const HEADER: f32 = 33.0;

pub fn header(app: &mut App, ui: &mut Ui) {
    sync_lcd(ui.ctx(), app);
    let mut acts = Vec::new();
    egui::Panel::top("header")
        .exact_size(HEADER)
        .frame(egui::Frame::new().fill(field()).inner_margin(egui::Margin { left: 6, right: 6, top: 0, bottom: 0 }))
        .show_separator_line(false)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
            let full = ui.max_rect();
            // Where the middle group (the transport, centred) starts.
            let t = Vec2::new(32.0, 24.0);
            let display = if app.doc.is_some() { 2.0 * DISPLAY_GAP + DISPLAY_SIZE.x } else { DISPLAY_GAP };
            let group = t.x * 6.0 + LINK_WIDTH + METRONOME_GAP + t.x + display + t.x * 2.0 + 2.0;
            // Centred, as Maschine's, but between the left group and the right one (where
            // they ended last frame): in a narrow window (a laptop's 1280 px) the transport
            // moves over rather than covering Save. Where it can't fit between them at all,
            // it stays centred.
            let (left_end, right_start) = ui.ctx().data(|d| {
                (
                    d.get_temp::<f32>(egui::Id::new("header-left-end")).unwrap_or(0.0),
                    d.get_temp::<f32>(egui::Id::new("header-right-start")).unwrap_or(full.right()),
                )
            });
            let centred = full.center().x - group / 2.0;
            // (The right group's own spacing already ends it with a gap.)
            let hi = right_start - group;
            // A new release's button has its room kept before the transport: all of it
            // where that fits, else its icon alone (it went unseen in a laptop's window).
            let rooms = if app.update.available().is_some() { update_button_rooms(ui) } else { [0.0; 2] };
            let room = rooms.into_iter().find(|r| left_end + r + 8.0 <= hi).unwrap_or(0.0);
            let lo = left_end + room + 8.0;
            let mid_left = if lo <= hi { centred.clamp(lo, hi) } else { centred };
            // Left: the menus, the browser, the Mixer, then save (undo and redo are in Edit),
            // and a new release's button.
            ui.horizontal_centered(|ui| {
                // The DECKARD wordmark and its menu arrow. As Maschine's, clicking it opens
                // the menus.
                let (r, resp) = ui.allocate_exact_size(Vec2::new(124.0, HEADER), Sense::click());
                let resp = resp.on_hover_text("Menus: File, Edit, View, Controller, Help");
                if resp.hovered() {
                    ui.painter().rect_filled(
                        Rect::from_min_max(Pos2::new(r.left() + 6.0, r.center().y - 11.0), Pos2::new(r.right() - 4.0, r.center().y + 11.0)),
                        3.0,
                        white(16),
                    );
                }
                let t = deckard_logo(ui.painter(), r.left_center());
                let c = Pos2::new(t.right() + 9.0, r.center().y + 1.0);
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![c + Vec2::new(-4.0, -2.5), c + Vec2::new(4.0, -2.5), c + Vec2::new(0.0, 2.5)],
                    white(142),
                    Stroke::NONE,
                ));
                // Where the update button has no room at all (a narrow window), a green dot
                // by the menus' arrow says there's a release: Help ▸ About has it.
                if app.update.available().is_some() && room == 0.0 {
                    let dot = Rect::from_center_size(Pos2::new(c.x + 9.0, r.center().y - 6.0), Vec2::splat(7.0));
                    ui.painter().circle_filled(dot.center(), 3.5, Color32::from_rgb(0x2e, 0x9e, 0x4f));
                    note_rect(ui, "update-dot", dot);
                }
                let mut chosen = Vec::new();
                egui::Popup::menu(&resp).style(crate::layout::menu_style).show(|ui| {
                    ui.set_min_width(150.0);
                    for (title, items) in &crate::menu::menus(app) {
                        ui.menu_button(*title, |ui| crate::menu::show(ui, items, &mut chosen, app.settings.small_screen_workarounds));
                    }
                });
                if !chosen.is_empty() {
                    ui.ctx().request_repaint();
                }
                app.menu_commands.extend(chosen);
                ui.add_space(2.0);
                // The browser (F4): a magnifier over a shelf.
                if icon_button(ui, Vec2::new(32.0, 24.0), app.browser.open, white(245), "Show or hide the browser (F4)", draw_browser_icon)
                    .clicked()
                {
                    acts.push(Act::Browse(crate::browser::BrowseAct::Toggle));
                }
                ui.add_space(2.0);
                if app.doc.is_some() {
                    let on = app.mixer;
                    if icon_button(ui, Vec2::new(32.0, 24.0), on, white(245), "Show or hide the Mixer", draw_mixer_icon).clicked() {
                        acts.push(Act::ToggleMixer);
                    }
                    ui.add_space(2.0);
                    let on = app.lfos;
                    if icon_button(ui, Vec2::new(32.0, 24.0), on, white(245), "Show or hide the LFOs", |p, r, c| {
                        // A circle with a sine through it.
                        p.circle_stroke(r.center(), 8.0, Stroke::new(1.0, c));
                        let pts: Vec<Pos2> = (0..=16)
                            .map(|i| {
                                let t = i as f32 / 16.0;
                                Pos2::new(r.center().x - 8.0 + 16.0 * t, r.center().y - 4.0 * (t * std::f32::consts::TAU).sin())
                            })
                            .collect();
                        p.add(egui::Shape::line(pts, Stroke::new(1.0, c)));
                    })
                    .clicked()
                    {
                        acts.push(Act::ToggleLfos);
                    }
                    ui.add_space(4.0);
                }
                separator(ui);
                if let Some(doc) = app.doc.clone() {
                    let t = Vec2::new(32.0, 24.0);
                    ui.add_space(4.0);
                    let d = doc.borrow();
                    let dirty = d.is_dirty();
                    let save_tip =
                        if dirty { "Save (⌘S); the first save keeps the original as .mxprj.bak" } else { "No unsaved changes" };
                    let save = icon_button(ui, t, dirty, PLAY_ON, save_tip, |p, r, c| {
                        let b = Rect::from_center_size(r.center(), Vec2::splat(12.0));
                        p.rect_stroke(b, 1.0, Stroke::new(1.5, c), StrokeKind::Inside);
                        p.rect_filled(Rect::from_min_size(b.min + Vec2::new(3.0, 0.0), Vec2::new(6.0, 4.0)), 0.0, c);
                    });
                    note_rect(ui, "save", save.rect);
                    if save.clicked() {
                        acts.push(Act::Save);
                    }
                }
                // (Before the update button, which only shows where there's room for it.)
                let end = ui.cursor().left();
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("header-left-end"), end));
                if let Some(rel) = app.update.available()
                    && update_button(ui, mid_left, rel.version_text()).is_some_and(|r| r.clicked())
                {
                    app.menu_commands.push(crate::menu::Command::About);
                }
            });
            // The middle, centred as Maschine's: the transport and LINK, the metronome, the
            // display (BPM, SWING, SIG, the position and scene), then follow and the
            // computer keyboard.
            let mid_rect = Rect::from_min_size(Pos2::new(mid_left, full.top()), Vec2::new(group, HEADER));
            let mut mid = ui.new_child(UiBuilder::new().max_rect(mid_rect).layout(egui::Layout::left_to_right(egui::Align::Center)));
            {
                let ui = &mut mid;
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                let playing = app.playing.is_some();
                let restart = icon_button(ui, t, false, PLAY_ON, "Restart: play from the beginning (Ctrl+Space)", |p, r, c| {
                    p.rect_filled(Rect::from_center_size(r.center() - Vec2::new(6.0, 0.0), Vec2::new(2.0, 10.0)), 0.0, c);
                    triangle(p, r.center() + Vec2::new(2.0, 0.0), 5.0, c);
                });
                note_rect(ui, "restart", restart.rect);
                if restart.clicked() {
                    acts.push(Act::Restart);
                }
                // (While MIDI clock leads, it starts and stops the song: PLAY is greyed.)
                let receiving = app.receiving_clock();
                let play_tip = if receiving { "Play: the external MIDI clock starts and stops the song" } else { "Play (Space)" };
                let play = ui.add_enabled_ui(!receiving, |ui| {
                    icon_button(ui, t, playing, PLAY_ON, play_tip, |p, r, c| triangle(p, r.center(), 6.0, c))
                });
                note_rect(ui, "play", play.inner.rect);
                if play.inner.clicked() {
                    acts.push(Act::Play);
                }
                if icon_button(ui, t, false, PLAY_ON, "Stop", |p, r, c| {
                    p.rect_filled(Rect::from_center_size(r.center(), Vec2::splat(10.0)), 1.0, c);
                })
                .clicked()
                {
                    acts.push(Act::Stop);
                }
                let rec = icon_button(
                    ui,
                    t,
                    app.recording,
                    REC_ON,
                    "Record: notes played go into the patterns playing. Stopped, it arms (PLAY starts it); Shift+Space starts or toggles recording. Shift-click or Ctrl+Shift+Space counts in first",
                    |p, r, c| {
                        p.circle_filled(r.center(), 5.5, c);
                    },
                );
                note_rect(ui, "record", rec.rect);
                if rec.clicked() {
                    acts.push(if ui.input(|i| i.modifiers.shift) { Act::RecordCountIn } else { Act::Record });
                }
                if icon_button(
                    ui,
                    t,
                    app.auto_write,
                    REC_ON,
                    "Auto-write (MK3: AUTO). Red: on, knob moves while the song plays are recorded as modulation, \
                     overwriting what's there while the knob is touched. Grey: off, knobs just change their value \
                     (a drag started on a knob's ring still records). Right-click a knob to remove its modulation.",
                    |p, r, c| {
                        // A bullseye: two rings and a dot.
                        let o = r.center();
                        p.circle_stroke(o, 6.5, Stroke::new(1.3, c));
                        p.circle_stroke(o, 3.8, Stroke::new(1.3, c));
                        p.circle_filled(o, 1.5, c);
                    },
                )
                .clicked()
                {
                    acts.push(Act::ToggleAutoWrite);
                }
                let loop_tip = "Loop: the song starts over at its end (scenes always loop)";
                let looping = icon_button(ui, t, app.looping, PLAY_ON, loop_tip, |p, r, c| {
                    // A loop: a rounded frame, an arrowhead on its top edge.
                    let b = Rect::from_center_size(r.center(), Vec2::new(14.0, 9.0));
                    p.rect_stroke(b, 3.0, Stroke::new(1.5, c), StrokeKind::Middle);
                    let tip = Pos2::new(b.center().x + 2.5, b.top());
                    p.add(egui::Shape::convex_polygon(
                        vec![tip + Vec2::new(0.0, -3.5), tip + Vec2::new(3.5, 0.0), tip + Vec2::new(0.0, 3.5)],
                        c,
                        Stroke::NONE,
                    ));
                });
                note_rect(ui, "loop", looping.rect);
                if looping.clicked() {
                    acts.push(Act::ToggleLoop);
                }
                let link = link_button(ui, app.link_view());
                note_rect(ui, "link", link.rect);
                if link.clicked() {
                    acts.push(Act::ToggleLink);
                }
                ui.add_space(METRONOME_GAP);
                let metronome = icon_button(ui, t, app.metronome, PLAY_ON, "Metronome (SHIFT + TAP)", |p, r, c| {
                    // A metronome: its body, and the pendulum leaning over.
                    let (b, w) = (r.center().y + 6.0, r.center().y - 7.0);
                    let body = [Pos2::new(r.center().x - 2.5, w), Pos2::new(r.center().x + 2.5, w)];
                    let s = Stroke::new(1.5, c);
                    p.line_segment([body[0], Pos2::new(r.center().x - 6.0, b)], s);
                    p.line_segment([body[1], Pos2::new(r.center().x + 6.0, b)], s);
                    p.line_segment([body[0], body[1]], s);
                    p.line_segment([Pos2::new(r.center().x - 6.0, b), Pos2::new(r.center().x + 6.0, b)], s);
                    p.line_segment([Pos2::new(r.center().x, b - 2.0), Pos2::new(r.center().x + 5.0, w + 1.0)], s);
                });
                note_rect(ui, "metronome", metronome.rect);
                if metronome.clicked() {
                    acts.push(Act::ToggleMetronome);
                }
                ui.add_space(DISPLAY_GAP);
                if let Some(doc) = app.doc.clone() {
                    display_box(ui, app, doc.borrow().project(), &mut acts);
                    ui.add_space(DISPLAY_GAP);
                }
                let tip = if app.follow { "Follow playback: on (the focus moves with the playing scene)" } else { "Follow playback: off" };
                let follow = icon_button(ui, t, app.follow, white(245), tip, |p, r, c| {
                    // An arrow on to dots: the view following the play position.
                    let y = r.center().y;
                    p.line_segment([Pos2::new(r.center().x - 8.0, y), Pos2::new(r.center().x + 1.0, y)], Stroke::new(1.5, c));
                    triangle(p, Pos2::new(r.center().x + 1.0, y), 4.0, c);
                    for i in 0..3 {
                        p.circle_filled(Pos2::new(r.center().x + 5.0 + i as f32 * 3.0, y), 1.0, c);
                    }
                });
                note_rect(ui, "follow", follow.rect);
                if follow.clicked() {
                    acts.push(Act::ToggleFollow);
                }
                ui.add_space(2.0);
                let keys_tip = if app.keys.on {
                    format!("Computer keyboard: playing notes ({}) (⌘K)", app.keys.summary())
                } else {
                    "Computer keyboard: play notes with the letter keys (⌘K)".to_string()
                };
                let keys = icon_button(ui, t, app.keys.on, white(245), &keys_tip, |p, r, c| {
                    // A keyboard: its outline, two rows of keys and the space bar.
                    let b = Rect::from_center_size(r.center(), Vec2::new(18.0, 12.0));
                    p.rect_stroke(b, 2.0, Stroke::new(1.2, c), StrokeKind::Inside);
                    for row in 0..2 {
                        for k in 0..5 {
                            let at = Pos2::new(b.left() + 3.5 + k as f32 * 2.75, b.top() + 3.5 + row as f32 * 2.5);
                            p.rect_filled(Rect::from_center_size(at, Vec2::splat(1.4)), 0.0, c);
                        }
                    }
                    p.hline((b.left() + 5.0)..=(b.right() - 5.0), b.bottom() - 3.0, Stroke::new(1.2, c));
                });
                note_rect(ui, "keys", keys.rect);
                if keys.clicked() {
                    acts.push(Act::ToggleKeys);
                }
                ui.add_space(2.0);
                let sampler_tip =
                    if app.scroll_collapsed { "Show scrolling sampler" } else { "Hide scrolling sampler (capture continues)" };
                let sampler = icon_button(ui, t, !app.scroll_collapsed, white(245), sampler_tip, |p, r, c| {
                    let center = r.center();
                    let left = center + Vec2::new(-5.0, 0.0);
                    let right = center + Vec2::new(5.0, 0.0);
                    let reel_stroke = Stroke::new(1.2, c);
                    p.line_segment([left + Vec2::new(3.8, 0.0), right - Vec2::new(3.8, 0.0)], Stroke::new(1.0, c));
                    p.line_segment([left + Vec2::new(0.0, -4.0), right + Vec2::new(0.0, -4.0)], Stroke::new(1.0, c));
                    p.circle_stroke(left, 4.2, reel_stroke);
                    p.circle_stroke(right, 4.2, reel_stroke);
                    p.circle_stroke(left, 1.4, Stroke::new(1.0, c));
                    p.circle_stroke(right, 1.4, Stroke::new(1.0, c));
                    p.line_segment([left + Vec2::new(-2.0, -2.0), left + Vec2::new(2.0, 2.0)], Stroke::new(0.9, c));
                    p.line_segment([right + Vec2::new(-2.0, 2.0), right + Vec2::new(2.0, -2.0)], Stroke::new(0.9, c));
                });
                note_rect(ui, "scrolling-sampler-toggle", sampler.rect);
                if sampler.clicked() {
                    app.scroll_collapsed = !app.scroll_collapsed;
                }
            }
            let middle_end = mid_rect.right();
            // Right, as Maschine's: the controller view, the master fader, the CPU meter.
            let r = Rect::from_min_max(Pos2::new(middle_end + 8.0, full.top()), full.right_bottom());
            let mut right = ui.new_child(UiBuilder::new().max_rect(r).layout(egui::Layout::right_to_left(egui::Align::Center)));
            {
                let ui = &mut right;
                ui.spacing_mut().item_spacing = Vec2::new(0.0, 0.0);
                let cpu = cpu_meter(ui, app.output.as_ref().is_some_and(|o| o.is_ok()).then_some(app.cpu_load));
                note_rect(ui, "cpu", cpu.rect);
                if cpu.clicked() {
                    app.audio_monitor = !app.audio_monitor;
                }
                ui.add_space(10.0);
                if let Some(doc) = &app.doc {
                    let level = doc.borrow().project().master_level;
                    let master = master_fader(ui, level, app.master_meter, &mut acts);
                    note_rect(ui, "master", master.rect);
                    ui.add_space(10.0);
                }
                if app.controller.is_some() {
                    let on = app.show_controller;
                    if icon_button(ui, Vec2::new(32.0, 24.0), on, white(245), "Show or hide the controller", |p, r, c| {
                        for i in 0..4 {
                            let x = r.center().x - 7.5 + (i % 2) as f32 * 9.0;
                            let y = r.center().y - 7.5 + (i / 2) as f32 * 9.0;
                            p.rect_stroke(
                                Rect::from_min_size(Pos2::new(x, y), Vec2::splat(6.0)),
                                1.0,
                                Stroke::new(1.0, c),
                                StrokeKind::Inside,
                            );
                        }
                    })
                    .clicked()
                    {
                        acts.push(Act::ToggleController);
                    }
                    ui.add_space(8.0);
                }
                // (Before an error's text, which takes whatever room is left.)
                let start = ui.cursor().max.x;
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("header-right-start"), start));
                if let Some(e) = &app.error {
                    let path = app.path.as_deref().map(|p| p.display().to_string()).unwrap_or_default();
                    ui.colored_label(REC_ON, format!("{path}: {e}"));
                }
            }
        });
    apply(app, acts);
}

/// The header's LINK button's width.
const LINK_WIDTH: f32 = 44.0;

/// The header's display (BPM, SWING, SIG, position, scene), and its gap either side;
/// the gap before the metronome.
const DISPLAY_SIZE: Vec2 = Vec2::new(430.0, 27.0);
const DISPLAY_GAP: f32 = 6.0;
const METRONOME_GAP: f32 = 8.0;

/// The header's master fader's width.
const MASTER_FADER_W: f32 = 100.0;

/// The master level: the master meter's left and right, with a white line across them
/// at the level (the stored level along them, 0 dB at three quarters), which is what's
/// dragged (Shift: fine); double-click: 0 dB.
fn master_fader(ui: &mut Ui, level: f64, meter: (f32, f32), acts: &mut Vec<Act>) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::new(MASTER_FADER_W, HEADER), Sense::click_and_drag());
    let resp = resp.on_hover_text(format!("Master: {} (drag; Shift: fine; double-click: 0 dB)", db(level)));
    let p = ui.painter();
    let bars = Rect::from_center_size(r.center(), Vec2::new(r.width(), 10.0));
    let x = |v: f64| bars.left() + bars.width() * v.clamp(0.0, 1.0) as f32;
    for (k, a) in [meter.0, meter.1].into_iter().enumerate() {
        let m = Rect::from_min_size(Pos2::new(bars.left(), bars.top() + k as f32 * 6.0), Vec2::new(bars.width(), 4.0));
        p.rect_filled(m, 1.0, white(28));
        if a > 1e-5 {
            let v = deckard_model::level_from_db(20.0 * f64::from(a).log10());
            let col = if a >= 1.0 { REC_ON } else { PLAY_ON };
            p.rect_filled(Rect::from_min_max(m.min, Pos2::new(x(v), m.bottom())), 1.0, col);
        }
    }
    // 0 dB: a tick under the meters.
    p.vline(x(0.75), (bars.bottom() + 2.0)..=(bars.bottom() + 4.0), Stroke::new(1.0, white(90)));
    // The level: a white line through both.
    let lit = resp.hovered() || resp.dragged();
    let line = Rect::from_center_size(Pos2::new(x(level), bars.center().y), Vec2::new(if lit { 3.0 } else { 2.0 }, bars.height() + 8.0));
    p.rect_filled(line, 1.0, if lit { ink() } else { white(230) });
    value_entry::gestures(
        ui,
        &resp,
        value_entry::What::Edit(Edit::Level(Target::Song)),
        &format!("{:.1}", deckard_model::level_db(level)),
        acts,
    );
    if resp.dragged() {
        let fine = ui.input(|i| i.modifiers.shift);
        let dx = resp.drag_delta().x / if fine { 40.0 } else { 4.0 };
        if dx != 0.0 {
            acts.push(Act::SetLevel(Target::Song, (level + f64::from(dx / bars.width())).clamp(0.0, 1.0)));
        }
    }
    resp
}

/// Draws the browser header icon (three equidistant shelf lines on the left and a magnifying glass on the right).
fn draw_browser_icon(p: &Painter, r: Rect, c: Color32) {
    let x0 = (r.center().x - 9.0).floor() + 0.5;
    for i in 0..3 {
        let x = x0 + i as f32 * 3.0;
        p.vline(x, (r.center().y - 6.0)..=(r.center().y + 6.0), Stroke::new(1.0, c));
    }
    p.circle_stroke(r.center() + Vec2::new(5.5, -1.0), 3.5, Stroke::new(1.2, c));
    p.line_segment([r.center() + Vec2::new(8.0, 1.5), r.center() + Vec2::new(10.0, 4.5)], Stroke::new(1.5, c));
}

/// Draws the mixer header icon (three vertical fader tracks with pixel-centred fader caps).
fn draw_mixer_icon(p: &Painter, r: Rect, c: Color32) {
    for i in 0..3 {
        let x = (r.center().x - 6.0 + i as f32 * 6.0).floor() + 0.5;
        p.vline(x, (r.center().y - 7.0)..=(r.center().y + 7.0), Stroke::new(1.0, c));
        let y = r.center().y + [3.0, -3.0, 1.0][i];
        p.rect_filled(Rect::from_center_size(Pos2::new(x, y), Vec2::new(5.0, 2.5)), 0.5, c);
    }
}

/// A 32×24-style button drawing its own icon; `on` lights it in `on_color`.
fn icon_button(ui: &mut Ui, size: Vec2, on: bool, on_color: Color32, tip: &str, draw: impl FnOnce(&Painter, Rect, Color32)) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let color = if on {
        on_color
    } else if resp.hovered() {
        white(200)
    } else {
        white(143)
    };
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink(1.0), 3.0, white(20));
    }
    draw(ui.painter(), rect, color);
    resp.on_hover_text(tip)
}

/// The CPU meter: the audio thread's load as a bar over "CPU" (`None`: no audio out).
fn cpu_meter(ui: &mut Ui, load: Option<f32>) -> Response {
    let (r, _) = ui.allocate_exact_size(Vec2::new(42.0, HEADER), Sense::hover());
    let resp = ui.interact(r, egui::Id::new("header-cpu-meter"), Sense::click());
    let tip = match load {
        Some(l) => format!("CPU: the audio is {:.0} % of the time it has to play in", l * 100.0),
        None => "CPU: no audio output".to_string(),
    };
    let resp = resp.on_hover_text(format!("{tip}\nClick for Audio & CPU Monitor"));
    let p = ui.painter();
    let bar = Rect::from_center_size(r.center() - Vec2::new(0.0, 2.5), Vec2::new(r.width() - 4.0, 5.0));
    p.rect_filled(bar, 1.0, white(28));
    if let Some(l) = load.filter(|l| *l > 0.0) {
        let col = if l > 0.9 {
            REC_ON
        } else if l > 0.7 {
            Color32::from_rgb(0xF0, 0xA0, 0x30)
        } else {
            white(200)
        };
        p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * l.min(1.0), bar.height())), 1.0, col);
    }
    p.text(r.center() + Vec2::new(0.0, 6.5), Align2::CENTER_CENTER, "CPU", font(8.0), white(142));
    resp
}

/// LINK: lit while in the session (`view`: its peers, and the phase in the bar), with a
/// bar under the word filling over each bar of the session, as Maschine's does.
fn link_button(ui: &mut Ui, view: Option<(u64, f64)>) -> Response {
    let tip = match view {
        None => "Ableton Link: join a session with other applications on the network".to_string(),
        Some((0, _)) => "Ableton Link: in the session, alone so far".to_string(),
        Some((1, _)) => "Ableton Link: in a session with 1 other application".to_string(),
        Some((n, _)) => format!("Ableton Link: in a session with {n} other applications"),
    };
    icon_button(ui, Vec2::new(LINK_WIDTH, 24.0), view.is_some(), PLAY_ON, &tip, |p, r, c| {
        p.text(r.center() - Vec2::new(0.0, 2.0), Align2::CENTER_CENTER, "LINK", font(10.0), c);
        if let Some((_, phase)) = view {
            let bar = Rect::from_min_size(Pos2::new(r.left() + 7.0, r.bottom() - 6.0), Vec2::new(r.width() - 14.0, 2.0));
            p.rect_filled(bar, 0.0, white(40));
            p.rect_filled(Rect::from_min_size(bar.min, Vec2::new(bar.width() * phase.clamp(0.0, 1.0) as f32, 2.0)), 0.0, c);
        }
    })
}

/// The gap either side of the header's update button.
const UPDATE_GAP: f32 = 10.0;
/// The update button's width with its icon alone.
const UPDATE_ICON_ONLY: f32 = 10.0 + 14.0 + 10.0;

/// The room the header's update button takes with its gaps: in full, and with its icon
/// alone.
fn update_button_rooms(ui: &Ui) -> [f32; 2] {
    let text = ui.painter().layout_no_wrap("Update available".into(), font(12.0), ink());
    [UPDATE_ICON_ONLY + 6.0 + text.size().x, UPDATE_ICON_ONLY].map(|w| UPDATE_GAP + w + UPDATE_GAP)
}

/// A new release's button in the header: green, with an update icon and "Update
/// available", or the icon alone where only that fits before `before` (the transport);
/// `None` (not drawn) when neither does.
fn update_button(ui: &mut Ui, before: f32, version: String) -> Option<Response> {
    const GREEN: Color32 = Color32::from_rgb(0x2e, 0x9e, 0x4f);
    const GREEN_HOVER: Color32 = Color32::from_rgb(0x38, 0xb4, 0x5c);
    let text = ui.painter().layout_no_wrap("Update available".into(), font(12.0), ink());
    let gap = UPDATE_GAP;
    let fits = |w: f32| ui.cursor().left() + gap + w + gap <= before + 0.5;
    let full = UPDATE_ICON_ONLY + 6.0 + text.size().x;
    let words = fits(full);
    if !words && !fits(UPDATE_ICON_ONLY) {
        return None;
    }
    let size = Vec2::new(if words { full } else { UPDATE_ICON_ONLY }, 22.0);
    ui.add_space(gap);
    let (r, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    p.rect_filled(r, 11.0, if resp.hovered() { GREEN_HOVER } else { GREEN });
    // The icon: a circular arrow.
    let c = Pos2::new(r.left() + 10.0 + 7.0, r.center().y);
    let rad = 5.0;
    let (a0, a1) = (-0.35 * std::f32::consts::PI, 1.35 * std::f32::consts::PI);
    let pts: Vec<Pos2> = (0..=20).map(|i| a0 + (a1 - a0) * i as f32 / 20.0).map(|a| c + rad * Vec2::new(a.cos(), a.sin())).collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6, ink())));
    let tip = c + rad * Vec2::new(a0.cos(), a0.sin());
    p.add(egui::Shape::convex_polygon(
        vec![tip + Vec2::new(-3.5, -2.0), tip + Vec2::new(2.5, -3.0), tip + Vec2::new(1.0, 3.0)],
        ink(),
        Stroke::NONE,
    ));
    if words {
        p.galley(Pos2::new(r.left() + 10.0 + 14.0 + 6.0, r.center().y - text.size().y / 2.0), text, ink());
    }
    note_rect(ui, "update", r);
    Some(resp.on_hover_text(format!("DECKARD {version} is out: click to see it and update (Help ▸ About)")))
}

fn separator(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(3.0, HEADER), Sense::hover());
    ui.painter().vline(r.center().x, r.y_range().shrink(6.5), Stroke::new(1.0, s02()));
}

/// The rounded display: tempo, signature, position and the scene name.
fn display_box(ui: &mut Ui, app: &App, p: &Project, acts: &mut Vec<Act>) {
    let head = app.shown_playhead();
    let pos = head.map_or(0.0, |h| h.position);
    let (scene, scene_col) = match head.map(|h| h.mode) {
        Some(Mode::Arrangement) => match section_at(p, pos).and_then(|i| p.sections[i].scene) {
            Some(s) if s < p.scenes.len() => (scene_name(p, s), scene_color(p, s)),
            _ => (String::new(), white(142)),
        },
        Some(Mode::Scene(s)) if s < p.scenes.len() => (scene_name(p, s), scene_color(p, s)),
        _ if app.scene < p.scenes.len() => (scene_name(p, app.scene), scene_color(p, app.scene)),
        _ => (String::new(), white(142)),
    };
    let (rect, _) = ui.allocate_exact_size(DISPLAY_SIZE, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 5.0, grey(10));
    // The cells, left to right, each with a divider after it.
    let mut x = rect.left() + 4.0;
    let mut cell = |w: f32| {
        let r = Rect::from_min_size(Pos2::new(x, rect.top()), Vec2::new(w, rect.height()));
        x += w;
        painter.vline(x, rect.y_range().shrink(5.0), Stroke::new(1.0, s03()));
        r
    };
    let (bpm, swing, sig, position) = (cell(96.0), cell(100.0), cell(64.0), cell(66.0));
    let scene_cell = Rect::from_min_max(Pos2::new(x + 2.0, rect.top() + 2.0), Pos2::new(rect.right() - 4.0, rect.bottom() - 2.0));
    let y = rect.center().y;
    // A value, then its caption (as "120.00 BPM").
    let value = |r: Rect, v: &str, caption: &str| {
        let t = painter.text(Pos2::new(r.left() + 8.0, y), Align2::LEFT_CENTER, v, font(12.0), white(245));
        painter.text(Pos2::new(t.right() + 6.0, y), Align2::LEFT_CENTER, caption, font(10.0), white(142));
    };
    // A value dragged up and down (Shift: fine).
    let drag = |ui: &mut Ui, r: Rect, name: &str, tip: &str| {
        note_rect(ui, name, r);
        let resp = ui.interact(r, ui.id().with(name), Sense::click_and_drag()).on_hover_text(tip);
        if resp.hovered() || resp.dragged() {
            painter.rect_filled(r.shrink(3.0), 3.0, white(16));
        }
        let fine = ui.input(|i| i.modifiers.shift);
        let dy = if resp.dragged() { -resp.drag_delta().y as f64 } else { 0.0 };
        (dy, fine, resp)
    };
    // A scene playing at its own tempo: that's the tempo shown and changed.
    let tempo = app.playing_scene_tempo(p).map_or(p.tempo, |t| t.1);
    let (_, _, resp) = drag(ui, bpm, "bpm", "Drag to change the tempo (Shift: its decimals); double-click to type it; ⌘-click for 120");
    value_entry::gestures(ui, &resp, value_entry::What::Tempo, &format!("{tempo:.2}"), acts);
    if let Some(to) = crate::tempo_drag::dragged(ui, &resp, tempo, -resp.drag_delta().y) {
        acts.push(Act::SetTempo(to));
    }
    if tempo == p.tempo {
        value(bpm, &format!("{tempo:.2}"), "BPM");
    } else {
        // The scene's tempo, then the song's it replaces, under a red line.
        let t = painter.text(Pos2::new(bpm.left() + 8.0, y), Align2::LEFT_CENTER, format!("{tempo:.2}"), font(12.0), white(245));
        let song = painter.text(Pos2::new(t.right() + 6.0, y), Align2::LEFT_CENTER, format!("{:.2}", p.tempo), font(10.0), white(142));
        painter.line_segment(
            [Pos2::new(song.left() - 1.0, y), Pos2::new(song.right() + 1.0, y)],
            egui::Stroke::new(1.5, egui::Color32::from_rgb(235, 60, 60)),
        );
        note_rect(ui, "bpm-song-struck", song);
    }
    let (dy, fine, resp) =
        drag(ui, swing, "swing", "The master swing: drag to change it (Shift: fine); double-click to type it; ⌘-click for 0 %");
    value_entry::gestures(
        ui,
        &resp,
        value_entry::What::Edit(Edit::Swing(Target::Song, p.swing, SwingField::Amount)),
        &format!("{:.1} %", p.swing.amount),
        acts,
    );
    if dy != 0.0 {
        let amount = ((p.swing.amount + dy * if fine { 0.05 } else { 0.5 }) * 10.0).round() / 10.0;
        acts.push(Act::SetSwing(Target::Song, Swing { amount: amount.clamp(0.0, 100.0), ..p.swing }));
    }
    value(swing, &format!("{:.1} %", p.swing.amount), "SWING");
    // The time signature: a menu.
    note_rect(ui, "sig", sig);
    let sig_label = format!("{} / {}  SIG", p.numerator, p.denominator);
    let sig_resp = ui.interact(sig, ui.id().with("sig"), Sense::click()).on_hover_text("Time signature");
    sig_resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &sig_label));
    if sig_resp.hovered() {
        painter.rect_filled(sig.shrink(3.0), 3.0, white(16));
    }
    value(sig, &format!("{}/{}", p.numerator, p.denominator), "SIG");
    egui::Popup::menu(&sig_resp).style(crate::layout::menu_style).show(|ui| time_signature_menu(ui, p, acts));
    painter.text(Pos2::new(position.left() + 8.0, y), Align2::LEFT_CENTER, position_string(p, pos), font(12.0), white(245));
    label(&painter, scene_cell, 2.0, &scene, 12.0, scene_col);
}

fn time_signature_menu(ui: &mut Ui, p: &Project, acts: &mut Vec<Act>) {
    for (n, d) in [(2, 4), (3, 4), (4, 4), (5, 4), (6, 8), (7, 8), (9, 8), (12, 8)] {
        if ui.selectable_label((p.numerator, p.denominator) == (n, d), format!("{n} / {d}")).clicked() {
            acts.push(Act::TimeSignature(n, d));
            ui.close();
        }
    }
    ui.separator();
    ui.horizontal(|ui| {
        ui.label("Beats");
        if ui.small_button("−").clicked() && p.numerator > 1 {
            acts.push(Act::TimeSignature(p.numerator - 1, p.denominator));
        }
        ui.label(p.numerator.to_string());
        if ui.small_button("+").clicked() && p.numerator < 32 {
            acts.push(Act::TimeSignature(p.numerator + 1, p.denominator));
        }
    });
    ui.horizontal(|ui| {
        ui.label("Note");
        for d in [2, 4, 8, 16] {
            if ui.selectable_label(p.denominator == d, format!("1/{d}")).clicked() {
                acts.push(Act::TimeSignature(p.numerator, d));
            }
        }
    });
}
