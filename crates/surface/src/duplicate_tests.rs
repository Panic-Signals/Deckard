use crate::{Action, Surface, View, tests_support::view};
use deckard_mk3::Event;
use std::time::Instant;

fn event(surface: &mut Surface, view: &View, event: Event) -> Vec<Action> {
    surface.event(&event, view, Instant::now())
}

#[test]
fn holding_duplicate_keeps_the_page_and_reserves_display_button_five() {
    let (mut surface, view) = (Surface::new(), view());
    event(&mut surface, &view, Event::Button("BUTTON_MIX", true));
    let before = surface.page();
    let before_text = surface.screen_text(&view);
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    assert_eq!(surface.page(), before);
    let button = |surface: &Surface| {
        surface.draw_picture(&view).ops.into_iter().rev().find_map(|op| match op {
            crate::DrawOp::DisplayButton { index: 4, title, selected, .. } => Some((title, selected)),
            _ => None,
        })
    };
    assert_eq!(button(&surface), Some(("+EVENTS".to_string(), Some(false))));
    assert!(event(&mut surface, &view, Event::Button("BUTTON_SCREEN_5", true)).is_empty());
    assert_eq!(button(&surface), Some(("+EVENTS".to_string(), Some(true))));
    event(&mut surface, &view, Event::Button("BUTTON_SCREEN_5", false));
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    assert_eq!(surface.page(), before);
    assert_eq!(surface.screen_text(&view), before_text);
}

#[test]
fn source_and_latest_destination_blink_without_changing_the_source() {
    use std::time::Duration;
    let (mut surface, view) = (Surface::new(), view());
    let t0 = Instant::now();
    let press = |surface: &mut Surface, pad| {
        let actions = surface.event(&Event::PadOn(pad, 0.8), &view, t0);
        surface.event(&Event::PadOff(pad), &view, t0);
        actions
    };
    let blinks = |surface: &mut Surface, pad: usize| {
        let values = [0, 500, 1000].map(|ms| {
            surface.tick(&view, t0 + Duration::from_millis(ms));
            surface.leds(&view).get(&format!("LED_PAD_{pad}")).unwrap()
        });
        assert_ne!(values[0], values[1]);
        assert_eq!(values[0], values[2]);
    };
    surface.event(&Event::Button("BUTTON_DUPLICATE", true), &view, t0);
    assert!(press(&mut surface, 4).is_empty(), "an empty pad cannot be the source");
    assert!(press(&mut surface, 1).is_empty(), "choose the source first");
    blinks(&mut surface, 1);
    assert_eq!(press(&mut surface, 2).len(), 1, "an occupied pad receives the copy");
    blinks(&mut surface, 2);
    assert_eq!(press(&mut surface, 3).len(), 1, "another destination receives the copy");
}

#[test]
fn pattern_duplicate_keeps_its_source_across_banks_and_the_entry_chord() {
    let (mut surface, mut view) = (Surface::new(), view());
    view.groups[0].patterns.push(crate::PatternView { name: "Source".into(), ..Default::default() });
    let page = surface.page();
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    event(&mut surface, &view, Event::Button("BUTTON_PATTERN", true));
    assert_eq!(surface.page(), page);
    assert!(event(&mut surface, &view, Event::PadOn(1, 0.8)).is_empty());
    assert_eq!(event(&mut surface, &view, Event::PadOn(2, 0.8)), [Action::CopyPattern { group: 0, from: 0, to: 1 }]);
    event(&mut surface, &view, Event::Button("BUTTON_SCREEN_8", true));
    assert_eq!(event(&mut surface, &view, Event::PadOn(2, 0.8)), [Action::CopyPattern { group: 0, from: 0, to: 17 }]);
    event(&mut surface, &view, Event::Button("BUTTON_PATTERN", false));
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    assert_eq!(surface.page(), page);
}

#[test]
fn pattern_duplicate_blinks_both_pads_on_the_pattern_page() {
    use std::time::Duration;
    let (mut surface, mut view) = (Surface::new(), view());
    view.groups[0].patterns.push(crate::PatternView { name: "Source".into(), ..Default::default() });
    let t0 = Instant::now();
    surface.event(&Event::Button("BUTTON_PATTERN", true), &view, t0);
    surface.event(&Event::Button("BUTTON_DUPLICATE", true), &view, t0);
    surface.event(&Event::PadOn(1, 0.8), &view, t0);
    let actions = surface.event(&Event::PadOn(2, 0.8), &view, t0);
    assert_eq!(surface.page(), "pattern");
    assert_eq!(actions, [Action::CopyPattern { group: 0, from: 0, to: 1 }]);
    let phases = [0, 500, 1000].map(|ms| {
        surface.tick(&view, t0 + Duration::from_millis(ms));
        let leds = surface.leds(&view);
        [leds.get("LED_PAD_1").unwrap(), leds.get("LED_PAD_2").unwrap()]
    });
    assert_ne!(phases[0][0], phases[1][0]);
    assert_ne!(phases[0][1], phases[1][1]);
    assert_eq!(phases[0], phases[2]);
}

#[test]
fn duplicate_pins_through_release_and_a_second_press_disarms_it() {
    let (mut surface, view) = (Surface::new(), view());
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    event(&mut surface, &view, Event::PadOn(1, 0.8));
    event(&mut surface, &view, Event::Button("BUTTON_SCREEN_1", true));
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    assert!(matches!(event(&mut surface, &view, Event::PadOn(2, 0.8)).as_slice(), [Action::DuplicateSound { .. }]));
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true));
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    assert!(!matches!(event(&mut surface, &view, Event::PadOn(3, 0.8)).as_slice(), [Action::DuplicateSound { .. }]));
}

#[test]
fn shift_duplicate_requests_one_pattern_double() {
    let (mut surface, view) = (Surface::new(), view());
    event(&mut surface, &view, Event::Button("BUTTON_SHIFT", true));
    assert_eq!(event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", true)), [Action::PatternEdit("double")]);
    event(&mut surface, &view, Event::Button("BUTTON_SHIFT", false));
    assert!(event(&mut surface, &view, Event::PadOn(1, 0.8)).is_empty());
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));
    assert!(surface.pads(&view).play);
}

#[test]
fn group_first_copies_a_group_but_pad_first_selects_a_sound_destination_group() {
    let (mut surface, mut view) = (Surface::new(), view());
    view.groups.extend(std::iter::repeat_n(view.groups[1].clone(), 6));
    let input = |surface: &mut Surface, button| event(surface, &view, Event::Button(button, true));

    input(&mut surface, "BUTTON_DUPLICATE");
    assert!(input(&mut surface, "BUTTON_GROUP_A").is_empty());
    assert!(input(&mut surface, "BUTTON_GROUP_A").is_empty());
    assert_eq!(input(&mut surface, "BUTTON_GROUP_B"), [Action::DuplicateGroup { from: 0, to: 1, with_events: false }]);
    input(&mut surface, "BUTTON_SCREEN_5");
    input(&mut surface, "BUTTON_SCREEN_4");
    assert_eq!(input(&mut surface, "BUTTON_GROUP_A"), [Action::DuplicateGroup { from: 0, to: 8, with_events: true }]);
    event(&mut surface, &view, Event::Button("BUTTON_DUPLICATE", false));

    input(&mut surface, "BUTTON_DUPLICATE");
    assert!(event(&mut surface, &view, Event::PadOn(1, 0.8)).is_empty());
    assert_eq!(input(&mut surface, "BUTTON_GROUP_B"), [Action::FocusGroup(1)]);
    assert_eq!(
        event(&mut surface, &view, Event::PadOn(2, 0.8)),
        [Action::DuplicateSound { source: (0, 0), destination: (1, 1), with_events: false }]
    );
}

#[test]
fn shift_pattern_in_song_routes_display_four_to_the_clip_after_shift_release() {
    let (mut surface, mut view) = (Surface::new(), view());
    view.song_view = true;
    event(&mut surface, &view, Event::Button("BUTTON_SHIFT", true));
    event(&mut surface, &view, Event::Button("BUTTON_PATTERN", true));
    event(&mut surface, &view, Event::Button("BUTTON_SHIFT", false));
    assert_eq!(event(&mut surface, &view, Event::Button("BUTTON_SCREEN_4", true)), [Action::DuplicateClip]);
    event(&mut surface, &view, Event::Button("BUTTON_PATTERN", false));
    event(&mut surface, &view, Event::Button("BUTTON_PATTERN", true));
    assert_eq!(event(&mut surface, &view, Event::Button("BUTTON_SCREEN_4", true)), [Action::PatternEdit("duplicate")]);
}

#[test]
fn pinned_duplicate_gives_pattern_and_scene_pads_back_to_their_pages() {
    let mut v = view();
    v.groups[0].patterns.extend((0..2).map(|slot| crate::PatternView { slot, ..Default::default() }));
    v.scenes = vec![crate::SceneView::default(); 2];
    for (button, page, expected) in
        [("BUTTON_PATTERN", "pattern", Action::PickPattern(1)), ("BUTTON_SCENE", "scene", Action::FocusScene(1))]
    {
        let mut surface = Surface::new();
        for e in [
            Event::Button("BUTTON_DUPLICATE", true),
            Event::PadOn(1, 0.8),
            Event::PadOff(1),
            Event::Button("BUTTON_SCREEN_1", true),
            Event::Button("BUTTON_SCREEN_1", false),
            Event::Button("BUTTON_DUPLICATE", false),
            Event::Button(button, true),
        ] {
            event(&mut surface, &v, e);
        }
        assert_eq!(surface.page(), page);
        assert_eq!(event(&mut surface, &v, Event::PadOn(2, 0.8)), [expected]);
        event(&mut surface, &v, Event::PadOff(2));
        event(&mut surface, &v, Event::Button(button, false));
        // A fresh press now arms a fresh copy; it does not toggle the old pin off.
        event(&mut surface, &v, Event::Button("BUTTON_DUPLICATE", true));
        assert!(event(&mut surface, &v, Event::PadOn(1, 0.8)).is_empty());
        assert!(matches!(event(&mut surface, &v, Event::PadOn(2, 0.8)).as_slice(), [Action::DuplicateSound { .. }]));
    }
}

#[test]
fn explicit_duplicate_page_chords_require_a_new_source_after_a_sound_pick() {
    let mut v = view();
    v.groups[0].patterns.push(crate::PatternView::default());
    v.scenes = vec![crate::SceneView::default()];
    for (button, expected) in [
        ("BUTTON_PATTERN", Action::CopyPattern { group: 0, from: 0, to: 1 }),
        ("BUTTON_SCENE", Action::DuplicateSceneTo { from: 0, to: 1 }),
    ] {
        let mut surface = Surface::new();
        let initial_page = surface.page();
        for e in [Event::Button("BUTTON_DUPLICATE", true), Event::PadOn(1, 0.8), Event::PadOff(1), Event::Button(button, true)] {
            event(&mut surface, &v, e);
        }
        assert_eq!(surface.page(), initial_page);
        assert!(event(&mut surface, &v, Event::PadOn(2, 0.8)).is_empty());
        event(&mut surface, &v, Event::PadOff(2));
        assert!(event(&mut surface, &v, Event::PadOn(1, 0.8)).is_empty());
        event(&mut surface, &v, Event::PadOff(1));
        assert_eq!(event(&mut surface, &v, Event::PadOn(2, 0.8)), [expected]);
        event(&mut surface, &v, Event::Button("BUTTON_DUPLICATE", false));
        event(&mut surface, &v, Event::Button(button, false));
        assert_eq!(surface.page(), initial_page);
    }
}
