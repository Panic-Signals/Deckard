//! A group's Delete, Cut, Copy and Paste: the group menu's (BUGS.md #32) and SHIFT +
//! ERASE + a group button on the MK3 (#27).

use crate::layout::{Act, apply_acts};

fn app(groups: usize) -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    for _ in 1..groups {
        apply_acts(&mut app, vec![Act::AddGroup]);
    }
    app
}

fn names(app: &crate::App) -> Vec<String> {
    app.doc.as_ref().unwrap().borrow().project().groups.iter().map(|g| g.name.clone()).collect()
}

#[test]
fn delete_takes_the_group_away_in_one_step() {
    let mut app = app(3);
    assert_eq!(app.group, 2);
    apply_acts(&mut app, vec![Act::DeleteGroup(2)]);
    assert_eq!(names(&app), ["", "Group B1"]);
    assert_eq!(app.group, 1, "the focus moves to a group still there");
    assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Delete Group"));
}

#[test]
fn cut_copy_and_paste_a_group() {
    let mut app = app(3);
    app.doc.as_ref().unwrap().borrow_mut().rename(deckard_doc::Target::Group(1), "Drums").unwrap();
    apply_acts(&mut app, vec![Act::CopyGroup(1)]);
    apply_acts(&mut app, vec![Act::PasteGroup(2)]);
    assert_eq!(names(&app), ["", "Drums", "Drums"]);
    apply_acts(&mut app, vec![Act::CutGroup(1)]);
    assert_eq!(names(&app), ["", "Drums"]);
    assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Cut Group"));
    apply_acts(&mut app, vec![Act::PasteGroup(0)]);
    assert_eq!(names(&app), ["Drums", "Drums"]);
    assert_eq!(app.doc.as_ref().unwrap().borrow().undo_label(), Some("Paste Group"));
}

/// The MK3: SHIFT + ERASE + a group button.
#[test]
fn shift_erase_and_a_group_button_delete_it() {
    let mut app = app(3);
    app.surface_act(deckard_surface::Action::DeleteGroup(1));
    assert_eq!(names(&app), ["", "Group C1"]);
}

/// A group's ID badge (A1, B1 …), on its tile in the Ideas view and its row in the
/// group list: a click mutes it and again unmutes it, a right-click solos it, as in
/// Maschine. Anywhere else, a click focuses the group and a double-click doesn't mute
/// it (it did before, BUGS.md #23).
#[test]
fn the_group_badge_mutes_and_solos() {
    use eframe::egui::{Event, PointerButton, Pos2, Rect, vec2};
    use egui_kittest::Harness;
    fn press(h: &mut Harness<'static, crate::App>, pos: Pos2, button: PointerButton, times: usize) {
        // (Apart from the clicks before: not a double- or triple-click.)
        h.run_steps(40);
        h.hover_at(pos);
        h.step();
        for _ in 0..times {
            for pressed in [true, false] {
                h.event(Event::PointerButton { pos, button, pressed, modifiers: Default::default() });
                h.step();
            }
        }
        h.run_steps(2);
    }
    for (song_view, what) in [(false, "group tile 1"), (true, "group row 1")] {
        let Some(mut h) = crate::tests::harness(false, song_view) else { return };
        let muted = |h: &Harness<'static, crate::App>, g: usize| h.state().doc.as_ref().unwrap().borrow().project().groups[g].muted;
        let rect = |h: &Harness<'static, crate::App>, name: &str| {
            h.ctx.data(|d| d.get_temp::<Rect>(crate::layout::header_rect(name))).unwrap_or_else(|| panic!("{name} drawn"))
        };
        let badge = rect(&h, "group badge 1").center();
        let body = rect(&h, what).right_center() - vec2(40.0, 0.0);
        assert!(!muted(&h, 1));
        press(&mut h, badge, PointerButton::Primary, 1);
        assert!(muted(&h, 1), "{what}: the badge mutes");
        press(&mut h, badge, PointerButton::Primary, 1);
        assert!(!muted(&h, 1), "{what}: and unmutes");
        press(&mut h, body, PointerButton::Primary, 2);
        assert!(!muted(&h, 1), "{what}: a double-click elsewhere doesn't mute");
        assert_eq!(h.state().renaming, None, "{what}: nor rename");
        assert_eq!(h.state().group, 1, "{what}: a click elsewhere focuses it");
        press(&mut h, badge, PointerButton::Secondary, 1);
        assert!(!muted(&h, 1) && muted(&h, 0), "{what}: a right-click solos it");
    }
}

#[test]
fn group_tile_highlights_only_the_mute_badge_on_hover() {
    use eframe::egui::{Color32, Rect, Shape, vec2};
    use egui_kittest::Harness;
    let mut h = Harness::builder().with_size(vec2(1500.0, 930.0)).build_ui_state(|ui, app: &mut crate::App| app.frame(ui), app(1));
    h.state_mut().song_view = false;
    h.run_steps(4);
    let rect = |name| h.ctx.data(|d| d.get_temp::<Rect>(crate::layout::header_rect(name))).unwrap();
    let badge = rect("group badge 0");
    let tile = rect("group tile 0");
    for (pos, expected) in [(badge.center(), true), (tile.right_center() - vec2(6.0, 0.0), false)] {
        h.hover_at(pos);
        h.run_steps(2);
        let highlighted =
            h.output().shapes.iter().any(|s| matches!(&s.shape, Shape::Rect(r) if r.rect == badge && r.fill == Color32::BLACK));
        assert_eq!(highlighted, expected);
    }
}
