//! Slice toolbar artwork, fitted to 20 points on the original SVG canvas.

use eframe::egui::{Color32, Mesh, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

mod geometry;

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Slice,
    Eraser,
    Cue,
    Drag,
    Export,
    Apply,
    Reroll,
    ZeroX,
}

impl Icon {
    /// Paint above the label, then return the label centre.
    pub(super) fn paint(self, painter: &Painter, button: Rect, color: Color32) -> Pos2 {
        let center = pos2(button.center().x, button.top() + 13.0);
        match self {
            Self::Cue => geometry::CUE.paint(painter, center, color),
            Self::Drag => geometry::DRAG.paint(painter, center, color),
            Self::Export => geometry::EXPORT.paint(painter, center, color),
            Self::Apply => geometry::APPLY.paint(painter, center, color),
            Self::Reroll => geometry::REROLL.paint(painter, center, color),
            Self::Slice => paint_outlines(painter, center, color, geometry::SLICE),
            Self::Eraser => paint_outlines(painter, center, color, geometry::ERASER),
            Self::ZeroX => {
                paint_outlines(painter, center, color, geometry::ZERO_X);
                for offset in [-6.0, -4.5, -3.0, 3.0, 4.5, 6.0] {
                    painter.circle_filled(center + vec2(offset, 0.0), 0.5, color);
                    painter.circle_filled(center + vec2(0.0, offset), 0.5, color);
                }
            }
        }
        pos2(center.x, button.bottom() - 9.0)
    }
}

fn paint_outlines(painter: &Painter, center: Pos2, color: Color32, outlines: &[&[(f32, f32)]]) {
    for outline in outlines {
        let points = outline.iter().map(|&(x, y)| center + vec2(x, y)).collect();
        painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    }
}

struct OutlineMesh {
    points: &'static [(f32, f32)],
    triangles: &'static [[u32; 3]],
    // The vertices are ordered by contour: outer edges clockwise, holes counterclockwise.
    contour_lengths: &'static [usize],
}

impl OutlineMesh {
    /// Concave paths and holes need explicit fill triangles. Feather only their
    /// outer and hole edges, so the diagonals inside the mesh stay seamless.
    fn paint(&self, painter: &Painter, center: Pos2, color: Color32) {
        let mut mesh = Mesh::default();
        let half_pixel = painter.ctx().tessellation_options(|options| {
            if options.feathering { 0.5 * options.feathering_size_in_pixels / painter.pixels_per_point() } else { 0.0 }
        });
        let mut start = 0;
        for &length in self.contour_lengths {
            let outline = &self.points[start..start + length];
            for (i, &(x, y)) in outline.iter().enumerate() {
                let (px, py) = outline[(i + length - 1) % length];
                let (nx, ny) = outline[(i + 1) % length];
                let incoming = vec2(x - px, y - py).normalized().rot90();
                let outgoing = vec2(nx - x, ny - y).normalized().rot90();
                let normal = (incoming + outgoing) * 0.5;
                let offset = normal * (half_pixel / normal.length_sq().max(0.25));
                let at = center + vec2(x, y);
                mesh.colored_vertex(at - offset, color);
                mesh.colored_vertex(at + offset, Color32::TRANSPARENT);
                let a = 2 * (start + i) as u32;
                let b = 2 * (start + (i + 1) % length) as u32;
                mesh.add_triangle(a, b, b + 1);
                mesh.add_triangle(a, b + 1, a + 1);
            }
            start += length;
        }
        for &[a, b, c] in self.triangles {
            mesh.add_triangle(2 * a, 2 * b, 2 * c);
        }
        painter.add(Shape::mesh(mesh));
    }
}
