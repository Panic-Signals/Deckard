use super::*;

#[test]
fn browser_icon_separates_magnifying_glass_from_shelf_lines() {
    let ctx = super::egui::Context::default();
    let rect = Rect::from_min_size(Pos2::new(100.0, 8.0), Vec2::new(32.0, 24.0));
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        crate::layout::browser::draw_browser_icon(ui.painter(), rect, ink());
    });
    out.textures_delta.clear();
    let shapes = out.shapes;
    let mut vlines = Vec::new();
    let mut rightmost_line_edge = f32::NEG_INFINITY;
    let mut circle_left_edge = None;
    for clipped in shapes {
        match clipped.shape {
            egui::Shape::LineSegment { points, stroke } if (points[0].x - points[1].x).abs() < 1e-4 => {
                let snapped_x = (points[0].x - 0.5).round() + 0.5;
                vlines.push(snapped_x);
                rightmost_line_edge = rightmost_line_edge.max(snapped_x + stroke.width * 0.5);
            }
            egui::Shape::Circle(c) => {
                circle_left_edge = Some(c.center.x - c.radius - c.stroke.width * 0.5);
            }
            _ => {}
        }
    }
    assert_eq!(vlines.len(), 3, "three vertical shelf lines");
    let d01 = vlines[1] - vlines[0];
    let d12 = vlines[2] - vlines[1];
    assert!((d01 - d12).abs() < 1e-4, "shelf lines should be equidistant: {d01} vs {d12}");
    let circle_left = circle_left_edge.expect("magnifying glass circle painted");
    assert!(
        circle_left - rightmost_line_edge >= 2.0,
        "magnifying glass left edge ({circle_left}) should clear shelf lines ({rightmost_line_edge}) by at least 2px"
    );
}

#[test]
fn mixer_icon_centres_fader_knobs_on_vertical_lines() {
    let ctx = super::egui::Context::default();
    let rect = Rect::from_min_size(Pos2::new(140.0, 8.0), Vec2::new(32.0, 24.0));
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        draw_mixer_icon(ui.painter(), rect, ink());
    });
    out.textures_delta.clear();
    let shapes = out.shapes;
    let mut lines = Vec::new();
    let mut knobs = Vec::new();
    for clipped in shapes {
        match clipped.shape {
            egui::Shape::LineSegment { points, stroke } if (points[0].x - points[1].x).abs() < 1e-4 => {
                // epaint snaps 1px vertical lines to pixel centers (x - 0.5).round() + 0.5
                let snapped_x = (points[0].x - 0.5).round() + 0.5;
                lines.push((snapped_x - stroke.width * 0.5, snapped_x + stroke.width * 0.5));
            }
            egui::Shape::Rect(r) => {
                // epaint snaps rect edges to integer pixel boundaries
                knobs.push((r.rect.min.x.round(), r.rect.max.x.round()));
            }
            _ => {}
        }
    }
    assert_eq!(lines.len(), 3);
    assert_eq!(knobs.len(), 3);
    for ((line_l, line_r), (knob_l, knob_r)) in lines.into_iter().zip(knobs) {
        let left_overhang = line_l - knob_l;
        let right_overhang = knob_r - line_r;
        assert!((left_overhang - right_overhang).abs() < 1e-4, "left overhang {left_overhang} != right overhang {right_overhang}");
        assert!(left_overhang >= 1.5);
    }
}
