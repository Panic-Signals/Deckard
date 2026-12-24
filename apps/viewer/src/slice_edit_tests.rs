//! The slices made by hand on the Sampling page: selecting one, undo and redo.

use crate::layout::sampling::SamplingAct as S;
use crate::surface_sampling_tests::app;

fn manual() -> (crate::App, tempfile::TempDir) {
    let (mut app, tmp) = app();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    (app, tmp)
}

#[test]
fn undo_takes_back_the_last_manual_slice_and_redo_makes_it_again() {
    let (mut app, _tmp) = manual();
    assert_eq!(app.sampling.slices, [0]);
    app.sampling_act(S::SliceAt(10_000));
    app.sampling_act(S::SliceAt(20_000));
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0, 10_000], "the last slice only");
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0]);
    app.redo_asked();
    app.redo_asked();
    assert_eq!(app.sampling.slices, [0, 10_000, 20_000]);
    // A new edit after an undo: nothing left to redo.
    app.undo_asked();
    app.sampling_act(S::SliceAt(30_000));
    app.redo_asked();
    assert_eq!(app.sampling.slices, [0, 10_000, 30_000]);
}

#[test]
fn undo_brings_back_a_removed_slice_and_all_of_them_cleared() {
    let (mut app, _tmp) = manual();
    app.sampling_act(S::SliceAt(10_000));
    app.sampling_act(S::SliceAt(20_000));
    app.sampling_act(S::RemoveSliceAt(15_000));
    assert_eq!(app.sampling.slices, [0, 20_000]);
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0, 10_000, 20_000]);
    app.sampling_act(S::ClearSlices);
    assert!(app.sampling.slices.is_empty());
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0, 10_000, 20_000]);
}

#[test]
fn a_drag_of_a_slice_is_one_undo_step() {
    let (mut app, _tmp) = manual();
    app.sampling_act(S::SliceAt(10_000));
    for f in [10_100, 10_200, 10_300] {
        app.sampling_act(S::MoveSlice(1, f));
    }
    assert_eq!(app.sampling.slices, [0, 10_300]);
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0, 10_000], "back where the drag began");
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0]);
}

/// An edit of the project made after a slice is undone before it, and the slice then.
#[test]
fn a_later_project_edit_is_undone_first() {
    let (mut app, _tmp) = manual();
    app.sampling_act(S::SliceAt(10_000));
    let doc = app.doc.clone().unwrap();
    let steps = doc.borrow().undo_labels().len();
    doc.borrow_mut().set_tempo(97.0).unwrap();
    assert_eq!(doc.borrow().undo_labels().len(), steps + 1);
    app.undo_asked();
    assert_eq!(doc.borrow().undo_labels().len(), steps, "the project's edit");
    assert_eq!(app.sampling.slices, [0, 10_000]);
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0]);
    assert_eq!(doc.borrow().undo_labels().len(), steps, "the slice, not the project");
}

/// Slices set anew (another mode) forget the steps: undo is the project's again.
#[test]
fn slices_found_anew_are_not_undone_as_manual_ones() {
    let (mut app, _tmp) = manual();
    app.sampling_act(S::SliceAt(10_000));
    app.sampling_act(S::SliceMode(1));
    let found = app.sampling.slices.clone();
    app.undo_asked();
    assert_eq!(app.sampling.slices, found);
}

/// A click on a slice's line selects it (no slice is added beside it); REMOVE takes
/// that slice; a click elsewhere cuts with SLICE; ALT, or no tool elsewhere, plays.
#[test]
fn a_click_on_a_slice_line_selects_it() {
    let (mut app, _tmp) = manual();
    app.sampling_act(S::SliceAt(10_000));
    app.sampling_act(S::SliceAt(20_000));
    let st = &app.sampling;
    assert!(matches!(st.click_act(10_020, Some(1), false), S::PickSlice(Some(10_000))));
    assert!(matches!(st.click_act(9_980, Some(1), false), S::PickSlice(Some(10_000))), "from its left too");
    assert!(matches!(st.click_act(15_000, None, false), S::SliceAt(15_000)));
    assert!(matches!(st.click_act(10_020, Some(1), true), S::PlaySliceAt(10_020)), "ALT plays");
    assert!(matches!(st.click_act(20, Some(0), false), S::SliceAt(20)), "the first line is where they start");
    // REMOVE on a line takes that slice, also clicked from its left.
    app.sampling_act(S::RemoveTool(true));
    assert!(matches!(app.sampling.click_act(9_980, Some(1), false), S::RemoveSliceAt(10_000)));
    // Neither tool: a line still selects, elsewhere plays.
    app.sampling_act(S::RemoveTool(true));
    assert!(matches!(app.sampling.click_act(9_980, Some(1), false), S::PickSlice(Some(10_000))));
    assert!(matches!(app.sampling.click_act(15_000, None, false), S::PlaySliceAt(15_000)));
    // Out of Manual a click plays.
    app.sampling_act(S::SliceMode(1));
    assert!(matches!(app.sampling.click_act(10_020, Some(1), false), S::PlaySliceAt(10_020)));
}

/// The selected slice stays selected as it is dragged, and is removed (and brought back
/// by undo) as any slice is.
#[test]
fn the_selected_slice_moves_and_is_removed() {
    let (mut app, _tmp) = manual();
    app.sampling_act(S::SliceAt(10_000));
    app.sampling_act(S::SliceAt(20_000));
    assert_eq!(app.sampling.picked(), None);
    app.sampling_act(S::PickSlice(Some(10_000)));
    assert_eq!(app.sampling.picked(), Some(1));
    app.sampling_act(S::MoveSlice(1, 12_000));
    assert_eq!((app.sampling.picked(), app.sampling.slices.clone()), (Some(1), vec![0, 12_000, 20_000]));
    // A slice dragged is the one selected.
    app.sampling_act(S::MoveSlice(2, 21_000));
    assert_eq!(app.sampling.picked(), Some(2));
    app.sampling_act(S::RemoveSliceAt(21_000));
    assert_eq!((app.sampling.picked(), app.sampling.slices.clone()), (None, vec![0, 12_000]));
    app.undo_asked();
    assert_eq!(app.sampling.slices, [0, 12_000, 21_000]);
    app.sampling_act(S::PickSlice(None));
    assert_eq!(app.sampling.picked(), None);
}

/// The Edit menu's Undo and Redo: off with nothing to undo, and on (and named) for a
/// slice made by hand when the project itself has no step, with frames going by.
#[test]
fn the_edit_menu_offers_undo_for_a_manual_slice() {
    use crate::menu::{Command, Item};
    let (mut app, _tmp) = manual();
    // (Nothing of the project's to undo, as in one just opened.)
    let doc = app.doc.clone().unwrap();
    while doc.borrow_mut().undo() {}
    app.update_sampling();
    app.sampling_act(S::Tab(2));
    app.sampling_act(S::SliceMode(3));
    let item = |app: &crate::App, of: fn(&Command) -> bool| {
        let menus = crate::menu::menus(app);
        let edit = &menus.iter().find(|(name, _)| *name == "Edit").expect("the Edit menu").1;
        edit.iter()
            .find_map(|i| match i {
                Item::Command { label, cmd, enabled, .. } if of(cmd) => Some((label.clone(), *enabled)),
                _ => None,
            })
            .expect("the item")
    };
    let undo = |c: &Command| matches!(c, Command::Undo(1));
    let redo = |c: &Command| matches!(c, Command::Redo(1));
    assert_eq!(item(&app, undo), ("Undo".to_string(), false));
    app.sampling_act(S::SliceAt(10_000));
    app.update_sampling();
    assert_eq!(item(&app, undo), ("Undo Add Slice".to_string(), true));
    let ctx = eframe::egui::Context::default();
    app.run_command(&ctx, Command::Undo(1));
    app.update_sampling();
    assert_eq!(app.sampling.slices, [0]);
    assert_eq!(item(&app, redo), ("Redo Add Slice".to_string(), true));
    app.run_command(&ctx, Command::Redo(1));
    assert_eq!(app.sampling.slices, [0, 10_000]);
}

/// A controller's SPLIT and REMOVE are undo steps too, and its undo (SHIFT + a pad)
/// takes them back as the Edit menu's does.
#[test]
fn a_controllers_split_and_remove_are_undone_by_its_undo() {
    use deckard_lua_host::state::SamplingCall as C;
    let (mut app, _tmp) = manual();
    app.sampling_call(C::SplitSlice(0));
    assert_eq!(app.sampling.slices, [0, 22_050]);
    app.sampling_call(C::SplitSlice(1));
    assert_eq!(app.sampling.slices, [0, 22_050, 33_075]);
    app.sampling_call(C::RemoveSlice(1));
    assert_eq!(app.sampling.slices, [0, 33_075]);
    app.surface_edit("undo");
    assert_eq!(app.sampling.slices, [0, 22_050, 33_075]);
    app.surface_edit("undo");
    app.surface_edit("undo");
    assert_eq!(app.sampling.slices, [0]);
    app.surface_edit("redo");
    assert_eq!(app.sampling.slices, [0, 22_050]);
}
