use super::*;

/// The ends of every straight line on screen, as drawn.
fn lines(h: &Harness<'static, App>) -> Vec<[Pos2; 2]> {
    h.output()
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::LineSegment { points, .. } => Some(*points),
            _ => None,
        })
        .collect()
}

fn place(h: &Harness<'static, App>, g: usize, slot: usize) -> egui::Rect {
    h.ctx.data(|d| d.get_temp(layout::header_rect(&format!("pattern place {g} {slot}")))).expect("drawn")
}

/// A line on each side of `r` (a place ends a point short of the next column).
fn outlined(lines: &[[Pos2; 2]], r: egui::Rect) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 1.5;
    let across = |y: f32| lines.iter().any(|[a, b]| near(a.y, y) && near(b.y, y) && a.x <= r.left() + 1.0 && b.x >= r.right() - 1.0);
    let down = |x: f32| lines.iter().any(|[a, b]| near(a.x, x) && near(b.x, x) && a.y <= r.top() + 1.0 && b.y >= r.bottom() - 1.0);
    across(r.top()) && across(r.bottom()) && down(r.left()) && down(r.right())
}

/// Every place of the groups there are is outlined in the Ideas view, with a pattern in
/// it or not, and nothing is where the next group would go.
#[test]
fn the_ideas_view_outlines_every_place_of_the_groups_there_are() {
    let mut app = App { show_controller: false, follow: true, grid: PPQ / 4, prop_set: 1, ..Default::default() };
    app.new_project();
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        while d.project().groups.len() < 3 {
            d.add_group().unwrap();
        }
        d.add_pattern(0, 0, "One").unwrap();
        d.add_pattern_in_slot(1, 0, 3, "Four").unwrap();
    }
    (app.group, app.pattern, app.scene, app.sound, app.song_view) = (0, 0, 0, 0, false);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 930.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(4);
    let groups = project_of(&h).groups.len();
    let drawn = lines(&h);
    for g in 0..groups {
        for slot in 0..5 {
            assert!(outlined(&drawn, place(&h, g, slot)), "group {g}, place {slot}");
        }
    }
    let last = place(&h, groups - 1, 1);
    let next = last.translate(egui::vec2(last.width() + 1.0, 0.0));
    assert!(!outlined(&drawn, next), "no column past the last group");
}
