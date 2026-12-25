//! The Looper's panel in the mixer: its cassette (the drawing the MK3 shows,
//! `deckard_surface::widget::cassette`) beside its knobs.

use super::*;
use deckard_surface::widget::cassette::{self, Ink, Pen};

/// What the cassette adds to the panel's width.
pub(super) const WIDTH: f32 = 236.0;
/// The buttons' height and the waveform's.
const BUTTON_H: f32 = 20.0;
const WAVE_H: f32 = 26.0;
/// How often the panel is drawn again while its Looper records or plays.
const PACE: std::time::Duration = std::time::Duration::from_millis(50);

/// Where a part of the panel was last drawn (for tests): `(group, sound, slot)`, and
/// "cassette", "record", "clear", "halve", "double" or "wave".
pub(crate) fn drawn_id(key: (usize, usize, usize), part: &str) -> egui::Id {
    egui::Id::new(("deckard-looper", key, part.to_string()))
}

/// Whether `slot` holds the Looper.
pub(super) fn is(slot: &deckard_model::SlotInfo) -> bool {
    slot.plugin.as_ref().is_some_and(|p| deckard_plugins::looper::is_looper(&p.id))
}

/// For a Looper's panel: at the left of `body` its cassette, under it its buttons
/// (Record, which is Stop while it records; Clear; the bar count halved and doubled)
/// and its loop's waveform, which drags to another sound. The rest of `body` and
/// `inner` is returned for its knobs. Any other panel's are returned as they are.
#[allow(clippy::too_many_arguments)]
pub(super) fn face(
    ui: &Ui,
    app: &App,
    painter: &Painter,
    slot: &deckard_model::SlotInfo,
    key: (usize, usize, usize),
    color: Color32,
    body: Rect,
    inner: Rect,
    acts: &mut Vec<Act>,
) -> (Rect, Rect) {
    if !is(slot) {
        return (body, inner);
    }
    use deckard_plugins::looper::{BARS_DOUBLE, BARS_HALVE, CLEAR, START, STOP};
    use deckard_plugins::native::LooperState;
    let (g, s, i) = key;
    let chain = deckard_doc::Chain::Sound(g, s);
    let at = app.plugin_slot_key(chain, i);
    let view = app.looper_shown(at).unwrap_or_default();
    let tape = app.cassette(at).unwrap_or_default();
    let note = |part: &str, r: Rect| ui.ctx().data_mut(|d| d.insert_temp(drawn_id(key, part), r));
    let room =
        Rect::from_min_max(Pos2::new(body.left() + 12.0, body.top() + 36.0), Pos2::new(body.left() + WIDTH - 8.0, body.bottom() - 8.0));
    // From the foot up: the waveform, the buttons, and the cassette in what is left
    // (as wide as its height allows: a cassette is about 8 by 5).
    let wave = Rect::from_min_max(Pos2::new(room.left(), room.bottom() - WAVE_H), room.max);
    let row = Rect::from_min_max(Pos2::new(room.left(), wave.top() - 6.0 - BUTTON_H), Pos2::new(room.right(), wave.top() - 6.0));
    let top = Rect::from_min_max(room.min, Pos2::new(room.right(), row.top() - 6.0));
    let w = top.width().min(top.height() * 1.6);
    let r = Rect::from_center_size(top.center(), Vec2::new(w, w / 1.6));
    cassette::draw(&mut OnPainter { painter, at: r.min, color }, r.width(), r.height(), &tape);
    note("cassette", r);

    // A press of a trigger: up and down again.
    let mut press = |id: u32| acts.extend([Act::PluginParamIn(chain, i, id, 1.0), Act::PluginParamIn(chain, i, id, 0.0)]);
    let id = ui.id().with(("looper", key));
    let cell = |k: usize, wide: f32| Rect::from_min_size(Pos2::new(row.left() + k as f32 * 54.0, row.top()), Vec2::new(wide, BUTTON_H));
    // Record: a triangle; while it records (or waits to), a square that stops it.
    let recording = matches!(view.state, LooperState::Recording | LooperState::Dubbing | LooperState::Armed);
    let rec = cell(0, 48.0);
    let resp = ui.interact(rec, id.with("record"), Sense::click()).on_hover_text(if recording { "Stop recording" } else { "Record" });
    let red = Color32::from_rgb(0xff, 0x30, 0x30);
    painter.rect_filled(rec, 3.0, crate::layout::grey(if resp.hovered() { 0x40 } else { 0x30 }));
    painter.rect_stroke(rec, 3.0, Stroke::new(1.0, if tape.lit { red } else { crate::layout::grey(0x5a) }), StrokeKind::Inside);
    let c = rec.center();
    if recording {
        painter.rect_filled(Rect::from_center_size(c, Vec2::splat(9.0)), 1.0, if tape.lit { red } else { white(200) });
    } else {
        let tri = vec![c + Vec2::new(-4.0, -5.5), c + Vec2::new(5.5, 0.0), c + Vec2::new(-4.0, 5.5)];
        painter.add(egui::Shape::convex_polygon(tri, white(220), Stroke::NONE));
    }
    if resp.clicked() {
        press(if recording { STOP } else { START });
    }
    note("record", rec);
    for (k, (part, label, tip, param)) in [
        ("clear", "CLEAR", "Empty the loop", CLEAR),
        ("halve", "÷2", "Half as many bars", BARS_HALVE),
        ("double", "×2", "Twice as many bars", BARS_DOUBLE),
    ]
    .into_iter()
    .enumerate()
    {
        let b = cell(k + 1, 48.0);
        let resp = ui.interact(b, id.with(part), Sense::click()).on_hover_text(tip);
        painter.rect_filled(b, 3.0, crate::layout::grey(if resp.hovered() { 0x40 } else { 0x30 }));
        painter.text(b.center(), Align2::CENTER_CENTER, label, font(10.0), white(if resp.hovered() { 245 } else { 190 }));
        if resp.clicked() {
            press(param);
        }
        note(part, b);
    }

    // The loop, its play head, and a drag of it to another sound.
    painter.rect_filled(wave, 2.0, crate::layout::grey(0x16));
    let cols = app.loop_wave(at, wave.width() as usize);
    let resp = ui.interact(wave, id.with("wave"), Sense::drag());
    if !cols.is_empty() {
        let (mid, half) = (wave.center().y, wave.height() / 2.0 - 2.0);
        for (x, (lo, hi)) in cols.iter().enumerate() {
            let x = wave.left() + x as f32 + 0.5;
            let (top, bottom) = (mid - hi.clamp(0.0, 1.0) * half, mid - lo.clamp(-1.0, 0.0) * half);
            painter.line_segment([Pos2::new(x, top.min(mid - 0.5)), Pos2::new(x, bottom.max(mid + 0.5))], Stroke::new(1.0, color));
        }
        let head = wave.left() + view.place.clamp(0.0, 1.0) * wave.width();
        painter.line_segment([Pos2::new(head, wave.top()), Pos2::new(head, wave.bottom())], Stroke::new(1.0, white(230)));
        let resp = resp.on_hover_text("Drag to a sound to put a copy of the loop there");
        if resp.drag_started()
            && let Some(path) = app.loop_take(at)
        {
            resp.dnd_set_drag_payload(crate::layout::sampling::DraggedTake(path));
        }
    }
    note("wave", wave);
    // (Drawn again soon only while something on it moves.)
    if recording || view.rate != 0.0 {
        ui.ctx().request_repaint_after(PACE);
    }
    let left = body.left() + WIDTH;
    (Rect::from_min_max(Pos2::new(left, body.top()), body.max), Rect::from_min_max(Pos2::new(left, inner.top()), inner.max))
}

/// egui's painter as the cassette's [`Pen`], its box at `at`; the label is the sound's
/// `color`.
struct OnPainter<'a> {
    painter: &'a Painter,
    at: Pos2,
    color: Color32,
}

impl OnPainter<'_> {
    fn ink(&self, c: Ink) -> Color32 {
        match c {
            Ink::Shell => crate::layout::grey(0x34),
            Ink::Edge => crate::layout::grey(0x5a),
            Ink::Label => self.color,
            Ink::Text => Color32::BLACK,
            Ink::Window => crate::layout::grey(0x12),
            Ink::Tape => Color32::from_rgb(0x5a, 0x40, 0x30),
            Ink::Hub => crate::layout::grey(0xd0),
            Ink::Spoke => crate::layout::grey(0x12),
            Ink::Light => Color32::from_rgb(0xff, 0x30, 0x30),
        }
    }

    fn pos(&self, p: (f32, f32)) -> Pos2 {
        self.at + Vec2::new(p.0, p.1)
    }

    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pos((x, y)), Vec2::new(w, h))
    }
}

impl Pen for OnPainter<'_> {
    fn fill(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink) {
        self.painter.rect_filled(self.rect(x, y, w, h), 4.0, self.ink(c));
    }

    fn frame(&mut self, x: f32, y: f32, w: f32, h: f32, c: Ink) {
        self.painter.rect_stroke(self.rect(x, y, w, h), 4.0, Stroke::new(1.0, self.ink(c)), StrokeKind::Inside);
    }

    fn line(&mut self, a: (f32, f32), b: (f32, f32), width: f32, c: Ink) {
        self.painter.line_segment([self.pos(a), self.pos(b)], Stroke::new(width, self.ink(c)));
    }

    fn disc(&mut self, centre: (f32, f32), radius: f32, c: Ink) {
        self.painter.circle_filled(self.pos(centre), radius, self.ink(c));
    }

    fn ring(&mut self, centre: (f32, f32), radius: f32, width: f32, c: Ink) {
        self.painter.circle_stroke(self.pos(centre), radius, Stroke::new(width, self.ink(c)));
    }

    fn text(&mut self, x: f32, y: f32, w: f32, h: f32, text: &str, c: Ink) {
        self.painter.text(self.rect(x, y, w, h).center(), Align2::CENTER_CENTER, text, font(11.0), self.ink(c));
    }
}
