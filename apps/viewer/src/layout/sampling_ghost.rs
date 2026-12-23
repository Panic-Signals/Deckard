use super::sampling::DraggedSlice;
use super::*;

#[derive(Clone, Copy, Debug)]
struct DragGhostAnim {
    pos: Option<egui::Pos2>,
    vel: egui::Vec2,
    tilt: f32,
    born: f64,
    scale: f32,
    alpha: f32,
    active: bool,
    gone_at: Option<f64>,
    start: usize,
    end: usize,
}

impl Default for DragGhostAnim {
    fn default() -> Self {
        Self {
            pos: None,
            vel: egui::Vec2::ZERO,
            tilt: 0.0,
            born: 0.0,
            scale: 0.12,
            alpha: 0.0,
            active: false,
            gone_at: None,
            start: 0,
            end: 0,
        }
    }
}

/// Paint a floating waveform ghost while dragging a slice.
pub fn paint_slice_drag_ghost(ctx: &egui::Context, app: &crate::App) {
    let id = egui::Id::new("slice-drag-ghost");
    let payload = egui::DragAndDrop::payload::<DraggedSlice>(ctx);
    let mut anim = ctx.data(|d| d.get_temp::<DragGhostAnim>(id)).unwrap_or_default();
    let now = ctx.input(|i| i.time);
    let dt = ctx.input(|i| i.stable_dt).clamp(1.0 / 120.0, 0.05);

    if let Some(drag) = payload {
        if !anim.active {
            anim = DragGhostAnim {
                born: now,
                active: true,
                scale: 0.12,
                alpha: 0.0,
                start: (*drag).start,
                end: (*drag).end,
                ..Default::default()
            };
        }
        anim.active = true;
        anim.gone_at = None;
        anim.start = (*drag).start;
        anim.end = (*drag).end;
    } else {
        if anim.active {
            anim.active = false;
            anim.gone_at = Some(now);
        }
        if anim.gone_at.is_none() {
            ctx.data_mut(|d| d.remove::<DragGhostAnim>(id));
            return;
        }
    }

    let pointer = ctx.pointer_interact_pos().or_else(|| ctx.input(|i| i.pointer.latest_pos())).or(anim.pos);
    let Some(pointer) = pointer else {
        if !anim.active {
            ctx.data_mut(|d| d.remove::<DragGhostAnim>(id));
        }
        return;
    };
    let Some(sample) = &app.sampling.sample else {
        if !anim.active {
            ctx.data_mut(|d| d.remove::<DragGhostAnim>(id));
        }
        return;
    };
    let len = sample.frames.len();
    let a = anim.start.min(len);
    let b = anim.end.min(len);
    if b <= a {
        ctx.data_mut(|d| d.remove::<DragGhostAnim>(id));
        return;
    }

    let target = pointer + egui::vec2(18.0, -58.0);
    let pos = if let Some(p) = anim.pos {
        let follow = 1.0 - (-18.0 * dt).exp();
        p + (target - p) * follow
    } else {
        target
    };
    let raw_vel = (pos - anim.pos.unwrap_or(pos)) / dt.max(0.001);
    anim.vel = anim.vel * 0.82 + raw_vel * 0.18;
    let target_tilt = (-anim.vel.x * 0.0018).clamp(-0.22, 0.22);
    anim.tilt += (target_tilt - anim.tilt) * (1.0 - (-14.0 * dt).exp());
    anim.pos = Some(pos);

    let (target_scale, target_alpha) = if anim.active { (1.0f32, 1.0f32) } else { (0.05f32, 0.0f32) };
    let speed = if anim.active { 14.0 } else { 18.0 };
    let k = 1.0 - (-speed * dt).exp();
    anim.scale += (target_scale - anim.scale) * k;
    anim.alpha += (target_alpha - anim.alpha) * k;
    // Slight pickup overshoot.
    if anim.active {
        let age = (now - anim.born) as f32;
        let pop = (1.0 - (age * 10.0).clamp(0.0, 1.0)) * (-(age * 16.0)).exp() * 0.08;
        anim.scale = (anim.scale + pop).clamp(0.05, 1.12);
    }

    if !anim.active {
        if let Some(gone) = anim.gone_at {
            if (now - gone) > 0.18 || anim.scale < 0.08 || anim.alpha < 0.03 {
                ctx.data_mut(|d| d.remove::<DragGhostAnim>(id));
                return;
            }
        }
    }
    ctx.data_mut(|d| d.insert_temp(id, anim));
    ctx.request_repaint();

    let base = egui::vec2(176.0, 58.0);
    let size = base * anim.scale.max(0.05);
    let rect = egui::Rect::from_center_size(pos, size);
    let age = (now - anim.born) as f32;
    let bounce = if anim.active { (1.0 - (age / 0.12).clamp(0.0, 1.0)) * (-(age * 18.0)).exp() * 4.0 } else { 0.0 };
    let rect = rect.translate(egui::vec2(0.0, -bounce));

    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("slice-drag-ghost-layer")));
    let a8 = |a: u8| -> u8 { ((a as f32) * anim.alpha.clamp(0.0, 1.0)).round() as u8 };

    let angle = anim.tilt;
    let rot = |p: egui::Pos2| {
        let c = rect.center();
        let v = p - c;
        let (s, co) = angle.sin_cos();
        c + egui::vec2(v.x * co - v.y * s, v.x * s + v.y * co)
    };
    // Shadow follows the same swing/rotation.
    let shadow_rect = rect.translate(egui::vec2(1.5 * anim.scale, 5.0 * anim.scale)).expand(1.5 * anim.scale);
    let shadow_corners = [shadow_rect.left_top(), shadow_rect.right_top(), shadow_rect.right_bottom(), shadow_rect.left_bottom()].map(rot);
    painter.add(egui::Shape::convex_polygon(shadow_corners.to_vec(), Color32::from_black_alpha(a8(70)), Stroke::NONE));

    let corners = [rect.left_top(), rect.right_top(), rect.right_bottom(), rect.left_bottom()].map(rot);
    // Transparent fill, white outline.
    painter.add(egui::Shape::convex_polygon(
        corners.to_vec(),
        Color32::from_white_alpha(a8(10)),
        Stroke::new((1.5 * anim.scale).max(1.0), Color32::from_white_alpha(a8(235))),
    ));

    // White waveform.
    let pad_x = 10.0 * anim.scale;
    let pad_y = 12.0 * anim.scale;
    let wave = rect.shrink2(egui::vec2(pad_x, pad_y)).translate(egui::vec2(0.0, 2.0 * anim.scale));
    let cols = (wave.width() / (1.8 * anim.scale.max(0.2))).clamp(20.0, 140.0) as usize;
    let mid = wave.center().y;
    let amp = wave.height() * 0.46;
    let mut pts_top = Vec::with_capacity(cols);
    let mut pts_bot = Vec::with_capacity(cols);
    for i in 0..cols {
        let fa = a + (b - a) * i / cols;
        let fb = (a + (b - a) * (i + 1) / cols).max(fa + 1).min(b);
        let mut lo = 1.0f32;
        let mut hi = -1.0f32;
        let step = ((fb - fa) / 48).max(1);
        let mut f = fa;
        while f < fb {
            let sv = sample.frames[f];
            let v = (sv[0] + sv[1]) * 0.5;
            lo = lo.min(v);
            hi = hi.max(v);
            f += step;
        }
        if lo > hi {
            lo = 0.0;
            hi = 0.0;
        }
        let x = wave.left() + wave.width() * (i as f32 + 0.5) / cols as f32;
        let p = egui::pos2(x, mid - hi.clamp(-1.0, 1.0) * amp);
        let q = egui::pos2(x, mid - lo.clamp(-1.0, 1.0) * amp);
        pts_top.push(rot(p));
        pts_bot.push(rot(q));
    }
    let color = Color32::from_white_alpha(a8(240));
    let sw = (1.2 * anim.scale).max(1.0);
    for (p, q) in pts_top.iter().zip(pts_bot.iter()) {
        painter.line_segment([*p, *q], Stroke::new(sw, color));
    }

    let secs = (b - a) as f32 / sample.rate.max(1) as f32;
    let label = format!("{secs:.2}s");
    let text_pos = rot(rect.left_top() + egui::vec2(10.0 * anim.scale, 5.0 * anim.scale));
    painter.text(text_pos, Align2::LEFT_TOP, label, font((9.0 * anim.scale).max(7.0)), Color32::from_white_alpha(a8(210)));
}
