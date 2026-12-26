//! Moving a sound within its group from the controller: the focus and what the app
//! keeps by a sound's number go with it, and come back with undo.
use crate::App;
use deckard_doc::Target;

fn app() -> (App, std::rc::Rc<std::cell::RefCell<deckard_doc::Document>>) {
    let mut app = App::default();
    app.new_project();
    let doc = app.doc.clone().unwrap();
    doc.borrow_mut().rename(Target::Sound(0, 2), "Clap").unwrap();
    app.follow_sound_moves();
    (app, doc)
}

fn name(doc: &std::cell::RefCell<deckard_doc::Document>, s: usize) -> String {
    doc.borrow().project().groups[0].sounds[s].name.clone()
}

#[test]
fn sound_move_takes_the_focus_and_cached_state_and_undoes() {
    let (mut app, doc) = app();
    (app.group, app.sound) = (0, 2);
    app.zone_of = Some((0, 2));
    app.lit.insert((0, 3));
    app.headroom.insert(crate::layout::Channel::Sound(0, 2), 0.4);
    app.surface_act(deckard_surface::Action::MoveSound { group: 0, from: 2, to: 3 });
    assert_eq!(name(&doc, 3), "Clap");
    assert_eq!(app.sound, 3, "the focus goes with it");
    assert_eq!(app.zone_of, Some((0, 3)));
    assert!(app.lit.contains(&(0, 2)), "its neighbour's the other way");
    assert_eq!(app.headroom[&crate::layout::Channel::Sound(0, 3)], 0.4);
    assert_eq!(doc.borrow().undo_label(), Some("Move Sound"));
    assert!(doc.borrow_mut().undo());
    app.follow_sound_moves();
    assert_eq!((name(&doc, 2), app.sound, app.zone_of), ("Clap".into(), 2, Some((0, 2))));
}

#[test]
fn sound_move_stops_at_the_ends_and_only_goes_one_slot() {
    let (mut app, doc) = app();
    let revision = doc.borrow().revision();
    let last = doc.borrow().project().groups[0].sounds.len() - 1;
    app.move_sound(0, 0, usize::MAX).unwrap();
    app.move_sound(0, last, last + 1).unwrap();
    app.move_sound(0, 0, 2).unwrap();
    app.move_sound(7, 0, 1).unwrap();
    assert_eq!(doc.borrow().revision(), revision);
}
