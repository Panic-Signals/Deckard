//! An LFO's wave drawn as a tube draws it: a line with a soft glow round it, smeared
//! over where it travelled since the last frame. A fast wave then reads as one soft
//! trace, not as the sharp copies successive frames leave behind.

use deckard_model::lfo::trace_core;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, Stroke};

/// The glow round the line: each stroke's width and how much of the ink it has.
const GLOW: [(f32, f32); 3] = [(11.0, 0.05), (6.5, 0.09), (3.5, 0.16)];
/// How much of the ink the smear has.
const SMEAR: f32 = 0.2;

/// The wave `line` (0..1, bottom to top, across `r`) in `ink`, over its `smear` (each
/// column's lowest and highest while it travelled `blur` of the width).
pub fn draw(painter: &Painter, r: Rect, line: &[f32], smear: &[(f32, f32)], blur: f32, ink: Color32) {
    if line.len() < 2 {
        return;
    }
    let at = |i: usize, n: usize, v: f32| {
        Pos2::new(r.left() + r.width() * i as f32 / (n - 1) as f32, r.bottom() - r.height() * v.clamp(0.0, 1.0))
    };
    // The smear: the band the wave swept, once it moved more than the line is wide.
    if blur * r.width() > 1.5 && smear.len() >= 2 {
        let mut mesh = egui::Mesh::default();
        let fill = ink.gamma_multiply(SMEAR);
        for (i, (lo, hi)) in smear.iter().enumerate() {
            mesh.colored_vertex(at(i, smear.len(), *hi), fill);
            mesh.colored_vertex(at(i, smear.len(), *lo), fill);
            if i > 0 {
                let k = (i * 2) as u32;
                mesh.add_triangle(k - 2, k - 1, k);
                mesh.add_triangle(k - 1, k, k + 1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    let pts: Vec<Pos2> = line.iter().enumerate().map(|(i, v)| at(i, line.len(), *v)).collect();
    for (width, share) in GLOW {
        painter.add(egui::Shape::line(pts.clone(), Stroke::new(width, ink.gamma_multiply(share))));
    }
    painter.add(egui::Shape::line(pts, Stroke::new(1.5, ink.gamma_multiply(trace_core(blur)))));
}
