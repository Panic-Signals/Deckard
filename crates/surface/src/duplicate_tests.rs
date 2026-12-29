use crate::{Action, Surface, View, tests_support::view};
use deckard_mk3::Event;
use std::time::Instant;

fn event(surface: &mut Surface, view: &View, event: Event) -> Vec<Action> {
    surface.event(&event, view, Instant::now())
}

#[test]
fn holding_duplicate_shows_a_silent_sound_picker_until_release() {
    let (mut surface, view) = (Surface::new(), view());
    let before = surface.page();
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    assert!(surface.screen_text(&view).iter().any(|text| text == "DUPLICATE"));
    assert!(!surface.pads(&view).play);

    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    assert_eq!(surface.page(), before);
    assert!(surface.pads(&view).play);
}

#[test]
fn duplicate_accepts_a_used_source_and_an_empty_destination() {
    let (mut surface, mut view) = (Surface::new(), view());
    view.groups[0].sounds[1].used = false;
    let press = |surface: &mut Surface, pad| {
        let actions = event(surface, &view, Event::PadOn(pad, 0.8));
        event(surface, &view, Event::PadOff(pad));
        actions
    };

    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    assert!(press(&mut surface, 2).is_empty(), "an empty pad cannot be the source");
    assert!(press(&mut surface, 1).is_empty(), "choose the source first");
    assert!(press(&mut surface, 3).is_empty(), "an occupied pad is protected");
    assert_eq!(press(&mut surface, 2), [Action::DuplicateSound { group: 0, from: 0, to: 1 }]);

    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    assert!(press(&mut surface, 2).is_empty(), "a new hold requires a new source");
}
