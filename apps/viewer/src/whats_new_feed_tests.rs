//! What's New's feed: the bundled copy, and which pages each tab shows.

use crate::whats_new_feed::{self as feed, Feed, Tab};

const FEED: &str = r#"{
 "format": 1,
 "images": "https://x/",
 "releases": [
  {"version": "0.8.0", "date": "2026-11-26", "pages": [{"title": "Eight", "body": "b"}]},
  {"version": "0.10.0", "date": "2026-12-20", "pages": [{"title": "Ten", "body": "b", "image": "ten.png", "beyond": true}]},
  {"version": "0.9.0", "date": "2026-12-02", "pages": [{"title": "Nine", "body": "b"}, {"title": "Nine too", "body": "b"}]},
  {"version": "next", "date": "", "pages": [{"title": "Not a release", "body": "b"}]}
 ],
 "beyond_maschine": [
  {"title": "Intro", "body": "b"},
  {"title": "Old", "body": "b", "since": "0.1.0"},
  {"title": "Newer", "body": "b", "since": "0.10.0"}
 ]
}"#;

fn titles(pages: &[feed::Shown]) -> Vec<&str> {
    pages.iter().map(|p| p.title.as_str()).collect()
}

/// The copy DECKARD ships with reads, starts at 0.1.0, and every picture it names is
/// bundled and decodes.
#[test]
fn the_bundled_feed_is_whole() {
    let f = Feed::bundled();
    assert!(f.releases.len() >= 10, "every release from 0.1.0");
    assert_eq!(f.releases.last().unwrap().version, "0.1.0");
    assert!(f.beyond.len() >= 5, "the Beyond Maschine pages");
    for name in f.images() {
        let bytes = feed::bundled_image(name).unwrap_or_else(|| panic!("{name} is named by the feed but not bundled"));
        let img = image::load_from_memory(bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(img.width() > 100 && img.height() > 50, "{name}: a tiny picture");
    }
    for (name, _) in feed::BUNDLED_IMAGES {
        assert!(f.images().contains(name), "{name} is bundled but no page shows it");
    }
    for p in f.releases.iter().flat_map(|r| &r.pages).chain(&f.beyond) {
        assert!(!p.title.is_empty() && !p.body.is_empty(), "{p:?}");
    }
}

/// Releases are newest first by number, and ones without a version are left out; a
/// layout this DECKARD doesn't know isn't read.
#[test]
fn the_feed_parses() {
    let f = Feed::parse(FEED).unwrap();
    let versions: Vec<_> = f.releases.iter().map(|r| r.version.as_str()).collect();
    assert_eq!(versions, ["0.10.0", "0.9.0", "0.8.0"]);
    assert_eq!(f.images, "https://x/");
    assert!(f.releases[0].pages[0].beyond);
    assert_eq!(f.releases[0].pages[0].image.as_deref(), Some("ten.png"));
    assert_eq!(f.beyond[1].since.as_deref(), Some("0.1.0"));
    assert!(Feed::parse(&FEED.replace("\"format\": 1", "\"format\": 2")).is_none(), "a newer layout");
    assert!(Feed::parse("not json").is_none());
}

/// The New tab: the releases after the one that ran before, up to the one running;
/// only the newest when there's none before (a first run, or Help ▸ What's New).
#[test]
fn the_new_tab_shows_what_came_since() {
    let f = Feed::parse(FEED).unwrap();
    let all = None;
    assert_eq!(titles(&feed::pages(&f, Tab::New, "0.8.0", all)), ["Ten", "Nine", "Nine too"]);
    assert_eq!(titles(&feed::pages(&f, Tab::New, "0.9.0", all)), ["Ten"]);
    assert_eq!(titles(&feed::pages(&f, Tab::New, "", all)), ["Ten"], "no release before");
    assert_eq!(titles(&feed::pages(&f, Tab::New, "0.10.0", all)), ["Ten"], "nothing newer: the newest");
    // A 0.9.0 DECKARD doesn't show 0.10.0, which it doesn't have.
    let nine = Some((0, 9, 0));
    assert_eq!(titles(&feed::pages(&f, Tab::New, "0.8.0", nine)), ["Nine", "Nine too"]);
    assert_eq!(feed::new_label(&f, "0.8.0", nine), "New in 0.9.0");
    assert_eq!(feed::new_label(&f, "0.8.0", all), "New since 0.8.0");
    let p = &feed::pages(&f, Tab::New, "0.9.0", all)[0];
    assert_eq!(p.kicker, "NEW IN 0.10.0 · BEYOND MASCHINE");
    assert_eq!(p.version.as_deref(), Some("0.10.0"));
}

/// Beyond Maschine shows what the running DECKARD has; All Releases, every release it
/// has, with their dates.
#[test]
fn beyond_maschine_and_all_releases() {
    let f = Feed::parse(FEED).unwrap();
    let nine = Some((0, 9, 0));
    assert_eq!(titles(&feed::pages(&f, Tab::Beyond, "", None)), ["Intro", "Old", "Newer"]);
    let beyond = feed::pages(&f, Tab::Beyond, "", nine);
    assert_eq!(titles(&beyond), ["Intro", "Old"]);
    assert_eq!(beyond[0].kicker, "BEYOND MASCHINE");
    assert_eq!(beyond[1].kicker, "BEYOND MASCHINE · SINCE 0.1.0");
    assert!(beyond.iter().all(|p| p.version.is_none()), "the footer links to the manual");
    let all = feed::pages(&f, Tab::All, "", nine);
    assert_eq!(titles(&all), ["Nine", "Nine too", "Eight"]);
    assert_eq!(all[0].kicker, "0.9.0 · DECEMBER 2, 2026");
}
