use super::*;

pub(super) fn turn_browse_knob(surface: &mut Surface, view: &mut View, knob: usize, amount: f64) -> Browse {
    let now = Instant::now();
    let revision = view.browser.filter_revision.max(1);
    view.browser.filter_revision = revision;
    let actions = surface.event(&Event::Knob(knob, amount), view, now);
    let [Action::BrowseAt(choice, anchor)] = actions.as_slice() else { panic!("expected a filter choice, got {actions:?}") };
    assert_eq!(*anchor, revision);
    view.browser.filter_revision += 1;
    choice.clone()
}

fn browser() -> (Surface, View, Instant) {
    let mut surface = Surface::new();
    let now = Instant::now();
    let mut view = View::default();
    view.browser = BrowserView {
        filter_revision: 10,
        kind: 6,
        products: vec!["Kit A".into(), "Kit B".into(), "Kit C".into()],
        product: Some(0),
        attributes: [(vec!["Drums".into(), "Bass".into()], None), Default::default(), Default::default()],
        results: vec![("Kick".into(), false)],
        ..Default::default()
    };
    surface.event(&Event::Button("BUTTON_BROWSE", true), &view, now);
    surface.event(&Event::Button("BUTTON_BROWSE", false), &view, now);
    (surface, view, now)
}

#[test]
fn browse_filter_applies_on_turn_and_popup_lingers_for_150_ms_after_release() {
    let (mut surface, mut view, now) = browser();
    assert!(surface.event(&Event::Button("BUTTON_CAP_5", true), &view, now).is_empty());
    assert!(surface.screen_text(&view).iter().any(|value| value == "TYPES"));
    assert_eq!(surface.event(&Event::Knob(4, 0.1), &view, now), [Action::BrowseAt(Browse::Attribute(0, Some(0)), 10)]);
    view.browser.busy = true;
    let text = surface.screen_text(&view);
    assert_eq!(text.iter().filter(|value| *value == "Drums").count(), 2, "the popup and caption show the choice");
    assert!(text.iter().any(|value| value == "TYPES"), "the active popup stays visible during the turn");
    assert!(!text.iter().any(|value| value == "Kick"));

    view.browser.busy = false;
    view.browser.filter_revision += 1;
    view.browser.attributes[0].1 = Some(0);
    view.browser.results = vec![("Drum preset".into(), false)];
    let release = now + Duration::from_secs(2);
    assert!(surface.tick(&view, release).is_empty());
    assert!(surface.screen_text(&view).iter().any(|value| value == "TYPES"), "holding the knob still keeps the popup open");
    assert!(surface.event(&Event::Button("BUTTON_CAP_5", false), &view, release).is_empty());
    assert!(surface.animates(), "the release schedules a redraw for the expiry");
    assert!(surface.event(&Event::Knob(4, 0.01), &view, release + Duration::from_millis(80)).is_empty());
    assert!(surface.tick(&view, release + Duration::from_millis(149)).is_empty());
    assert!(surface.screen_text(&view).iter().any(|value| value == "TYPES"));
    assert!(surface.tick(&view, release + Duration::from_millis(151)).is_empty());
    let text = surface.screen_text(&view);
    assert!(text.iter().any(|value| value == "Drum preset"));
    assert!(!text.iter().any(|value| value == "TYPES"));
}

#[test]
fn browse_popup_switches_to_sub_type_while_type_results_are_updating() {
    let (mut surface, mut view, now) = browser();
    view.browser.attributes[1].0 = vec!["Acoustic".into(), "Electric".into()];
    surface.event(&Event::Button("BUTTON_CAP_5", true), &view, now);
    assert_eq!(surface.event(&Event::Knob(4, 0.1), &view, now), [Action::BrowseAt(Browse::Attribute(0, Some(0)), 10)]);
    view.browser.busy = true;
    let next = now + Duration::from_millis(20);
    surface.event(&Event::Button("BUTTON_CAP_6", true), &view, next);
    surface.event(&Event::Button("BUTTON_CAP_5", false), &view, next);
    assert!(surface.screen_text(&view).iter().any(|value| value == "SUB-TYPES"));

    view.browser.busy = false;
    view.browser.filter_revision += 1;
    view.browser.attributes[0].1 = Some(0);
    assert!(surface.screen_text(&view).iter().any(|value| value == "SUB-TYPES"));
    assert_eq!(surface.event(&Event::Knob(5, 0.1), &view, next), [Action::BrowseAt(Browse::Attribute(1, Some(0)), 11)]);
    assert!(surface.tick(&view, next + Duration::from_millis(200)).is_empty());
    assert!(surface.screen_text(&view).iter().any(|value| value == "SUB-TYPES"));
}

#[test]
fn browse_capless_popup_lingers_from_the_last_turn() {
    let (mut surface, mut view, now) = browser();
    assert_eq!(surface.event(&Event::Knob(4, 0.1), &view, now), [Action::BrowseAt(Browse::Attribute(0, Some(0)), 10)]);
    view.browser.filter_revision += 1;
    view.browser.attributes[0].1 = Some(0);
    let last_motion = now + Duration::from_millis(100);
    assert!(surface.event(&Event::Knob(4, 0.01), &view, last_motion).is_empty());
    assert!(surface.tick(&view, last_motion + Duration::from_millis(149)).is_empty());
    assert!(surface.screen_text(&view).iter().any(|value| value == "TYPES"));
    assert!(surface.tick(&view, last_motion + Duration::from_millis(151)).is_empty());
    assert!(!surface.screen_text(&view).iter().any(|value| value == "TYPES"));
}

#[test]
fn browse_filter_preview_ends_on_a_new_revision_or_when_leaving() {
    let (mut surface, mut view, now) = browser();
    assert_eq!(surface.event(&Event::Knob(1, 0.1), &view, now), [Action::BrowseAt(Browse::Product(Some(1)), 10)]);
    view.browser.filter_revision += 1;
    assert!(surface.event(&Event::Button("BUTTON_CAP_2", false), &view, now + Duration::from_millis(20)).is_empty());
    let captions = |surface: &Surface, label: &str| surface.screen_text(&view).iter().filter(|value| *value == label).count();
    assert_eq!(captions(&surface, "Kit B"), 1, "only the tile remains");

    let later = now + Duration::from_millis(100);
    assert_eq!(surface.event(&Event::Knob(1, 0.1), &view, later), [Action::BrowseAt(Browse::Product(Some(1)), 11)]);
    assert_eq!(captions(&surface, "Kit B"), 2);
    for ms in [20, 40] {
        let at = later + Duration::from_millis(ms);
        surface.event(&Event::Button("BUTTON_BROWSE", true), &view, at);
        surface.event(&Event::Button("BUTTON_BROWSE", false), &view, at);
    }
    assert_eq!(surface.page(), "browse");
    assert_eq!(captions(&surface, "Kit B"), 1);
    assert!(surface.tick(&view, later + Duration::from_millis(160)).is_empty());
}

#[test]
fn browse_retouching_the_knob_cancels_the_popup_expiry() {
    let (mut surface, view, now) = browser();
    surface.event(&Event::Button("BUTTON_CAP_5", true), &view, now);
    surface.event(&Event::Button("BUTTON_CAP_5", false), &view, now);
    surface.event(&Event::Button("BUTTON_CAP_5", true), &view, now + Duration::from_millis(100));
    surface.event(&Event::Button("BUTTON_CAP_6", false), &view, now + Duration::from_millis(120));
    surface.tick(&view, now + Duration::from_millis(400));
    assert!(surface.screen_text(&view).iter().any(|value| value == "TYPES"));
}

#[test]
fn browse_draws_a_window_of_results_but_scrolls_by_absolute_position() {
    let (mut surface, mut view, now) = browser();
    view.browser.results = (1..=300).map(|row| (format!("Preset {row}"), row == 150)).collect();
    view.browser.focus = 149;
    let text = surface.screen_text(&view);
    for row in 147..=153 {
        assert!(text.contains(&format!("Preset {row}")));
    }
    assert!(text.contains(&"300 Results".into()));
    let rows: Vec<usize> = surface
        .eval("local s = deckard.state(); local b = s.browser_window; return {b.first_result, b.result_count, #b.results, #s.browser.results}")
        .unwrap();
    assert_eq!(rows, [147, 300, 7, 300]);
    assert_eq!(surface.event(&Event::Knob(7, 0.1), &view, now), [Action::Browse(Browse::Focus(1)), Action::Browse(Browse::Prehear)]);
    view.browser.focus = 299;
    let text = surface.screen_text(&view);
    for row in 294..=300 {
        assert!(text.contains(&format!("Preset {row}")));
    }
    assert!(surface.event(&Event::Knob(7, 0.1), &view, now).is_empty());
}

#[test]
fn vendor_caption_is_available_on_both_content_sides_of_the_four_supported_kinds() {
    let (surface, mut view, _) = browser();
    for kind in 0..7 {
        for user in [false, true] {
            view.browser.kind = kind;
            view.browser.user = user;
            let text = surface.screen_text(&view);
            assert_eq!(text.iter().any(|label| label == "All Vendors"), kind >= 3, "{kind} {user}");
        }
    }
}

#[test]
fn vendor_turn_applies_immediately_and_can_return_to_all_vendors() {
    let (mut surface, mut view, now) = browser();
    view.browser.user = true;
    view.browser.vendors = vec!["Acme".into(), "Baker".into()];
    view.browser.results = vec![("A preset".into(), false), ("B preset".into(), false)];
    assert!(surface.event(&Event::Button("BUTTON_CAP_1", true), &view, now).is_empty());
    assert!(surface.screen_text(&view).contains(&"VENDORS".into()));
    assert_eq!(surface.event(&Event::Knob(0, 0.1), &view, now), [Action::BrowseAt(Browse::Vendor(Some(0)), 10)]);

    view.browser.filter_revision += 1;
    view.browser.vendor = Some(0);
    view.browser.products = vec!["Acme instruments".into()];
    view.browser.results.truncate(1);
    let release = now + Duration::from_secs(2);
    assert!(surface.tick(&view, release).is_empty());
    let text = surface.screen_text(&view);
    assert!(text.contains(&"VENDORS".into()));
    assert!(text.contains(&"1 Result".into()));
    assert!(text.contains(&"Acme instruments".into()));

    assert!(surface.event(&Event::Button("BUTTON_CAP_1", false), &view, release).is_empty());
    assert!(surface.tick(&view, release + Duration::from_millis(149)).is_empty());
    assert!(surface.screen_text(&view).contains(&"VENDORS".into()));
    assert!(surface.tick(&view, release + Duration::from_millis(150)).is_empty());
    assert!(!surface.screen_text(&view).contains(&"VENDORS".into()));
    let left = release + Duration::from_millis(200);
    assert_eq!(surface.event(&Event::Knob(0, -0.1), &view, left), [Action::BrowseAt(Browse::Vendor(None), 11)]);
    assert!(surface.screen_text(&view).contains(&"All Vendors".into()));
}

#[test]
fn vendor_knob_is_inactive_on_projects_groups_and_sounds() {
    let (mut surface, mut view, now) = browser();
    view.browser.vendors = vec!["Acme".into()];
    for kind in 0..3 {
        view.browser.kind = kind;
        let time = now + Duration::from_millis(10 * kind as u64);
        assert!(surface.event(&Event::Button("BUTTON_CAP_1", true), &view, time).is_empty());
        assert!(surface.event(&Event::Knob(0, 0.1), &view, time).is_empty());
        assert!(surface.event(&Event::Button("BUTTON_CAP_1", false), &view, time).is_empty());
        assert!(!surface.screen_text(&view).contains(&"VENDORS".into()));
    }
}
