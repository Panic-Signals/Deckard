//! The pattern editor's Audition and Pad View buttons under the group's name, and the
//! Pad view: the group's sounds as the controller's 16 pads, with the selected sounds'
//! Key, Choke, Link and the pads' Focus mode under them (software manual: "The Pad
//! view", "Auditioning Sounds"; sizes in `docs/ui-layout.md` §6).

use super::{Act, note_rect, s03, white};
use crate::App;
use crate::pad_view::PadAct;
use deckard_model::Project;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Sense, Stroke, Ui, Vec2};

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

/// With Audition on, pressing `rect` plays `sound` at its base key while it's held.
/// (It only reads the pointer: a click or a drag there goes where it went before.)
pub(super) fn audition_press(ui: &Ui, app: &App, p: &Project, rect: Rect, sound: usize, acts: &mut Vec<Act>) {
    if !app.settings.audition {
        return;
    }
    let Some(key) = p.groups.get(app.group).and_then(|g| g.sounds.get(sound)).map(|s| s.channel.base_key) else { return };
    if ui.input(|i| i.pointer.primary_pressed() && i.pointer.press_origin().is_some_and(|o| rect.contains(o))) {
        acts.push(Act::HoldPitch(app.group, sound, key.clamp(0, 127)));
    }
}
