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
