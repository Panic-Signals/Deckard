//! The What's New window: when it opens, what it shows, and the box that keeps it shut
//! until the next release.

use eframe::egui::{Event, PointerButton, Pos2, Rect};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

use crate::whats_new::State;
use crate::whats_new_feed::Tab;

/// Where the overlay drew `name` (the card, its arrows, its dots, its close).
fn at(h: &Harness<'static, crate::App>, name: &str) -> Rect {
    h.ctx.data(|d| d.get_temp(crate::layout::header_rect(name))).unwrap_or_else(|| panic!("{name} drawn"))
}

fn click(h: &mut Harness<'static, crate::App>, pos: Pos2) {
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
}

/// The release it was dismissed for round-trips through the settings.
#[test]
fn the_dismissal_round_trips() {
    assert_eq!(crate::settings::Settings::parse("").whats_new_dismissed, "");
    let s = crate::settings::Settings { whats_new_dismissed: "0.9.0".into(), ..Default::default() };
    assert_eq!(crate::settings::Settings::parse(&s.to_text()).whats_new_dismissed, "0.9.0");
}

/// At launch the window opens until it has been dismissed for the release: on a first
/// run, on what DECKARD adds to Maschine; after an update, on what's new since the
/// release that ran before. A newer release opens it again.
#[test]
fn it_opens_until_dismissed_for_the_release() {
    let mut app = crate::App::default();
    app.after_update("0.8.0");
    let state = app.whats_new.as_ref().expect("a first run");
    assert_eq!(state.tab, Tab::Beyond, "a first run");
    assert_eq!(app.settings.last_version, "0.8.0");
    app.whats_new = None;
    app.settings.whats_new_dismissed = "0.8.0".into();
    app.after_update("0.8.0");
    assert!(app.whats_new.is_none(), "dismissed for this release");
    app.after_update("0.9.0");
    let state = app.whats_new.as_ref().expect("a newer release");
    assert_eq!(state.tab, Tab::New);
    // (A test build isn't a release: it has every release's pages, the newer ones too.)
    let after = |p: &crate::whats_new_feed::Shown| p.version.as_deref().and_then(crate::github::parse_version) > Some((0, 8, 0));
    assert!(!state.pages.is_empty() && state.pages.iter().all(after), "only what came after 0.8.0");
    assert_eq!(app.settings.last_version, "0.9.0");
}

/// A bug-fix release doesn't open again what was closed for the release it fixes; the
/// next release does.
#[test]
fn a_bug_fix_release_keeps_it_closed() {
    let mut app = crate::App::default();
    app.settings.last_version = "0.10.0".into();
    app.settings.whats_new_dismissed = "0.10.0".into();
    app.after_update("0.10.1");
    assert!(app.whats_new.is_none(), "closed for 0.10.0, closed in 0.10.1");
    app.settings.whats_new_dismissed = "0.10.1".into();
    app.after_update("0.10.2");
    assert!(app.whats_new.is_none(), "closed in 0.10.1, closed in 0.10.2");
    app.after_update("0.11.0");
    assert!(app.whats_new.is_some(), "a new release opens it");
    assert!(crate::whats_new::dismissed_for("main", "main"), "a version that isn't a release: as it is");
    assert!(!crate::whats_new::dismissed_for("", "0.10.1"), "never dismissed");
}

/// The window: it flips with the arrows and the dots, changes tab, and closing it with
/// the box checked dismisses it for the release, while closing it unchecked keeps it
/// for the next launch.
#[test]
fn the_window_flips_and_dismisses() {
    let mut h = crate::tests::blank_harness(false);
    // (Just the newest release: several have more pages than dots.)
    h.state_mut().whats_new = Some(State::open(Tab::New, "", false));
    h.run_steps(3);
    let page = |h: &mut Harness<'static, crate::App>| h.state().whats_new.as_ref().unwrap().page;
    let title = |h: &mut Harness<'static, crate::App>| {
        let s = h.state().whats_new.as_ref().unwrap();
        s.pages[s.page].title.clone()
    };
    // The card is up, centred, with the first page.
    let card = at(&h, "whats-new-card");
    assert!(card.width() > 500.0 && card.height() > 400.0, "{card:?}");
    let screen = h.ctx.content_rect();
    assert!(card.center().distance(screen.center()) < 4.0, "centred: {card:?} in {screen:?}");
    assert_eq!(page(&mut h), 0);
    let first = title(&mut h);
    assert!(h.query_by_label(&first).is_some(), "the first page");
    // The arrows and the dots flip.
    let next = at(&h, "whats-new-next").center();
    click(&mut h, next);
    assert_eq!(page(&mut h), 1, "the next arrow");
    let second = title(&mut h);
    assert!(h.query_by_label(&second).is_some(), "the second page");
    let dot = at(&h, "whats-new-dot-3").center();
    click(&mut h, dot);
    assert_eq!(page(&mut h), 3, "dot 3");
    // The tabs: Beyond Maschine starts at its first page.
    let tab = at(&h, "whats-new-tab-1").center();
    click(&mut h, tab);
    assert_eq!(h.state().whats_new.as_ref().unwrap().tab, Tab::Beyond);
    assert_eq!(page(&mut h), 0);
    assert!(h.query_by_label("Differences from Maschine, in the manual").is_some(), "Beyond Maschine links to the manual");
    // All Releases has more pages than dots: it counts them.
    let tab = at(&h, "whats-new-tab-2").center();
    click(&mut h, tab);
    let count = h.state().whats_new.as_ref().unwrap().pages.len();
    assert!(count > 16, "every release's pages");
    assert!(h.query_by_label(&format!("1 / {count}")).is_some(), "counted, not dotted");
    // Closing it unchecked keeps it for the next launch.
    let close = at(&h, "whats-new-close").center();
    click(&mut h, close);
    assert!(h.state().whats_new.is_none(), "closed");
    assert_eq!(h.state().settings.whats_new_dismissed, "", "unchecked: shown again");
    // Closing it with the box checked dismisses it for this release.
    h.state_mut().whats_new = Some(State::open(Tab::New, "", false));
    h.run_steps(3);
    h.get_by_label("Don't show this again").click();
    h.run_steps(2);
    let close = at(&h, "whats-new-close").center();
    click(&mut h, close);
    assert!(h.state().whats_new.is_none(), "closed");
    assert_eq!(h.state().settings.whats_new_dismissed, crate::VERSION, "checked: dismissed for this release");
}

/// Help ▸ What's New and Help ▸ Beyond Maschine open it on their tabs.
#[test]
fn the_help_menu_opens_it() {
    let mut app = crate::App::default();
    app.open_whats_new(Tab::Beyond, "");
    assert_eq!(app.whats_new.as_ref().unwrap().tab, Tab::Beyond);
    assert_eq!(app.whats_new.as_ref().unwrap().pages[0].title, "DECKARD and Maschine");
}

/// Pictures of the window, for the eye (run by hand:
/// `DECKARD_PICTURE=/tmp/whats-new cargo test -p deckard -- --ignored whats_new_picture`
/// writes one per page of each tab).
#[test]
#[ignore]
fn whats_new_picture() {
    let out = std::env::var("DECKARD_PICTURE").unwrap_or_else(|_| "whats-new".into());
    let mut h = crate::tests::blank_harness(false);
    for (t, tab) in [Tab::New, Tab::Beyond].into_iter().enumerate() {
        h.state_mut().whats_new = Some(State::open(tab, "0.8.0", false));
        let count = h.state().whats_new.as_ref().unwrap().pages.len();
        for i in 0..count {
            h.state_mut().whats_new.as_mut().unwrap().page = i;
            for _ in 0..4 {
                h.step();
            }
            h.render().unwrap().save(format!("{out}-{t}-{i:02}.png")).unwrap();
        }
    }
}
