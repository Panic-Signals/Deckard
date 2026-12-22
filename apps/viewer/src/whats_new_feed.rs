//! What's New's pages: the feed the Panic Signals site publishes from its
//! `src/content/deckard-whats-new/` (one file per release, and the Beyond Maschine
//! pages), and the copy of it DECKARD ships with.
//!
//! Each release, copy the site's built `whats-new.json` and its new pictures into
//! `assets/whats-new/`, and add the pictures to [`BUNDLED_IMAGES`]. At launch, with
//! update checks on, the window also fetches the feed, so a page fixed on the site
//! shows without a new release (see [`fetch`]).

use crate::github::{self, Version};
use eframe::egui::ColorImage;

/// Where the site publishes the feed.
pub const FEED_URL: &str = "https://panicsignals.tv/software/deckard/whats-new.json";
/// The manual's chapter on what's different, for the Beyond Maschine pages.
pub const DIFFERENCES_URL: &str = "https://panicsignals.tv/software/deckard/manual/differences-from-maschine";

/// The feed's layout this DECKARD reads.
const FORMAT: u64 = 1;
const BUNDLED_FEED: &str = include_str!("../assets/whats-new/whats-new.json");

/// The pictures DECKARD ships with, by the file name the feed gives them.
pub const BUNDLED_IMAGES: &[(&str, &[u8])] = &[
    ("expression.png", include_bytes!("../assets/whats-new/expression.png")),
    ("ideas-grid.png", include_bytes!("../assets/whats-new/ideas-grid.png")),
    ("ideas.png", include_bytes!("../assets/whats-new/ideas.png")),
    ("lfo-glow.png", include_bytes!("../assets/whats-new/lfo-glow.png")),
    ("maschine-plus-sync.png", include_bytes!("../assets/whats-new/maschine-plus-sync.png")),
    ("mixer-large-meters.png", include_bytes!("../assets/whats-new/mixer-large-meters.png")),
    ("mk3-euclidean.png", include_bytes!("../assets/whats-new/mk3-euclidean.png")),
    ("mk3-levels.png", include_bytes!("../assets/whats-new/mk3-levels.png")),
    ("mk3-lfo.png", include_bytes!("../assets/whats-new/mk3-lfo.png")),
    ("mk3-mod-matrix.png", include_bytes!("../assets/whats-new/mk3-mod-matrix.png")),
    ("mk3-sampler-layers.png", include_bytes!("../assets/whats-new/mk3-sampler-layers.png")),
    ("mk3-tribe.png", include_bytes!("../assets/whats-new/mk3-tribe.png")),
    ("mk3-zhora-outs.png", include_bytes!("../assets/whats-new/mk3-zhora-outs.png")),
    ("mod-matrix-page.png", include_bytes!("../assets/whats-new/mod-matrix-page.png")),
    ("outs-mixer.png", include_bytes!("../assets/whats-new/outs-mixer.png")),
    ("ratchet-velocity.png", include_bytes!("../assets/whats-new/ratchet-velocity.png")),
    ("scrolling-sampler.png", include_bytes!("../assets/whats-new/scrolling-sampler.png")),
    ("session-recorder.png", include_bytes!("../assets/whats-new/session-recorder.png")),
    ("song-clips.png", include_bytes!("../assets/whats-new/song-clips.png")),
    ("song-loop-region.png", include_bytes!("../assets/whats-new/song-loop-region.png")),
    ("synths.png", include_bytes!("../assets/whats-new/synths.png")),
    ("theme-deep-control.png", include_bytes!("../assets/whats-new/theme-deep-control.png")),
    ("theme-maschine-lfo.png", include_bytes!("../assets/whats-new/theme-maschine-lfo.png")),
    ("theme-palenight-lfo.png", include_bytes!("../assets/whats-new/theme-palenight-lfo.png")),
    ("tribe-side-chain.png", include_bytes!("../assets/whats-new/tribe-side-chain.png")),
    ("tribe.png", include_bytes!("../assets/whats-new/tribe.png")),
];

/// The longest side a picture is decoded at: they show at about a thousand wide, and
/// this keeps a 2× screen sharp without holding full-size images.
const MAX_IMAGE: usize = 1440;

/// One page as the feed gives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub title: String,
    pub body: String,
    /// A picture's file name (None: the page is words only).
    pub image: Option<String>,
    /// A release's page on something Maschine doesn't have.
    pub beyond: bool,
    /// A Beyond Maschine page's first release (None: always shown).
    pub since: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    pub date: String,
    pub pages: Vec<Page>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Feed {
    /// Where pictures not shipped with DECKARD are fetched from.
    pub images: String,
    /// Newest first.
    pub releases: Vec<Release>,
    pub beyond: Vec<Page>,
}

impl Feed {
    /// The feed from its JSON; None if it isn't one, or is a layout this DECKARD
    /// doesn't read. Releases without a version number are left out.
    pub fn parse(json: &str) -> Option<Feed> {
        let v: serde_json::Value = serde_json::from_str(json).ok()?;
        if v["format"].as_u64()? != FORMAT {
            return None;
        }
        let pages = |a: &serde_json::Value| -> Vec<Page> {
            a.as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    Some(Page {
                        title: p["title"].as_str()?.to_string(),
                        body: p["body"].as_str()?.to_string(),
                        image: p["image"].as_str().map(str::to_string),
                        beyond: p["beyond"].as_bool().unwrap_or(false),
                        since: p["since"].as_str().map(str::to_string),
                    })
                })
                .collect()
        };
        let mut releases: Vec<Release> = v["releases"]
            .as_array()?
            .iter()
            .filter_map(|r| {
                let version = r["version"].as_str()?;
                github::parse_version(version)?;
                Some(Release {
                    version: version.to_string(),
                    date: r["date"].as_str().unwrap_or_default().to_string(),
                    pages: pages(&r["pages"]),
                })
            })
            .filter(|r| !r.pages.is_empty())
            .collect();
        releases.sort_by_key(|r| std::cmp::Reverse(github::parse_version(&r.version)));
        Some(Feed { images: v["images"].as_str().unwrap_or_default().to_string(), releases, beyond: pages(&v["beyond_maschine"]) })
    }

    /// The copy DECKARD ships with.
    pub fn bundled() -> Feed {
        Feed::parse(BUNDLED_FEED).expect("the bundled What's New feed parses")
    }

    /// Every picture the feed names, once each.
    pub fn images(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for p in self.releases.iter().flat_map(|r| &r.pages).chain(&self.beyond) {
            if let Some(i) = p.image.as_deref()
                && !out.contains(&i)
            {
                out.push(i);
            }
        }
        out
    }
}

/// What the window shows: the releases since the last one run, what DECKARD adds to
/// Maschine, or every release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    New,
    Beyond,
    All,
}

pub const TABS: [Tab; 3] = [Tab::New, Tab::Beyond, Tab::All];

/// A page as the window shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    /// The small line above the title.
    pub kicker: String,
    pub title: String,
    pub body: String,
    pub image: Option<String>,
    /// The release it's from (the release notes the footer links to).
    pub version: Option<String>,
}

/// The release this DECKARD is, for leaving out what it doesn't have yet; None (a
/// build that isn't a release) has everything.
pub fn running() -> Option<Version> {
    if crate::RELEASE_BUILD { github::parse_version(crate::VERSION) } else { None }
}

/// `version` is in the DECKARD running.
fn shipped(version: &str, running: Option<Version>) -> bool {
    match (running, github::parse_version(version)) {
        (None, _) => true,
        (Some(now), Some(v)) => v <= now,
        (Some(_), None) => false,
    }
}

/// The releases the New tab shows: those after `since` (the release that ran before
/// this one), up to this one; just the newest when `since` is none of them.
pub fn new_releases<'a>(feed: &'a Feed, since: &str, running: Option<Version>) -> Vec<&'a Release> {
    let shipped: Vec<&Release> = feed.releases.iter().filter(|r| shipped(&r.version, running)).collect();
    let after: Vec<&Release> = match github::parse_version(since) {
        Some(s) => shipped.iter().copied().filter(|r| github::parse_version(&r.version).is_some_and(|v| v > s)).collect(),
        None => Vec::new(),
    };
    if after.is_empty() { shipped.into_iter().take(1).collect() } else { after }
}

/// The pages `tab` shows.
pub fn pages(feed: &Feed, tab: Tab, since: &str, running: Option<Version>) -> Vec<Shown> {
    let release_pages = |releases: Vec<&Release>, all: bool| -> Vec<Shown> {
        releases
            .into_iter()
            .flat_map(|r| {
                r.pages.iter().map(move |p| {
                    let mut kicker = if all && !r.date.is_empty() {
                        format!("{} · {}", r.version, long_date(&r.date))
                    } else {
                        format!("NEW IN {}", r.version)
                    };
                    if p.beyond {
                        kicker += " · BEYOND MASCHINE";
                    }
                    Shown { kicker, title: p.title.clone(), body: p.body.clone(), image: p.image.clone(), version: Some(r.version.clone()) }
                })
            })
            .collect()
    };
    match tab {
        Tab::New => release_pages(new_releases(feed, since, running), false),
        Tab::All => release_pages(feed.releases.iter().filter(|r| shipped(&r.version, running)).collect(), true),
        Tab::Beyond => feed
            .beyond
            .iter()
            .filter(|p| p.since.as_deref().is_none_or(|s| shipped(s, running)))
            .map(|p| Shown {
                kicker: match &p.since {
                    Some(s) => format!("BEYOND MASCHINE · SINCE {s}"),
                    None => "BEYOND MASCHINE".into(),
                },
                title: p.title.clone(),
                body: p.body.clone(),
                image: p.image.clone(),
                version: None,
            })
            .collect(),
    }
}

/// The New tab's name: the release it shows, or the first of several.
pub fn new_label(feed: &Feed, since: &str, running: Option<Version>) -> String {
    match new_releases(feed, since, running).as_slice() {
        [] => "New".into(),
        [one] => format!("New in {}", one.version),
        [.., oldest] => format!("New since {}", since_label(since, &oldest.version)),
    }
}

/// The release the New tab counts from: the one run before, if it parses.
fn since_label(since: &str, oldest: &str) -> String {
    if github::parse_version(since).is_some() { since.trim_start_matches(['v', 'V']).to_string() } else { oldest.to_string() }
}

/// 2026-12-02 as "DECEMBER 2, 2026" (as given when it isn't a date).
fn long_date(date: &str) -> String {
    const MONTHS: [&str; 12] =
        ["JANUARY", "FEBRUARY", "MARCH", "APRIL", "MAY", "JUNE", "JULY", "AUGUST", "SEPTEMBER", "OCTOBER", "NOVEMBER", "DECEMBER"];
    let mut parts = date.split('-').map(|p| p.parse::<usize>().ok());
    match (parts.next().flatten(), parts.next().flatten(), parts.next().flatten()) {
        (Some(y), Some(m @ 1..=12), Some(d)) => format!("{} {d}, {y}", MONTHS[m - 1]),
        _ => date.to_string(),
    }
}

/// A bundled picture's bytes.
pub fn bundled_image(name: &str) -> Option<&'static [u8]> {
    BUNDLED_IMAGES.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
}

/// A picture, scaled to [`MAX_IMAGE`]; None if it won't decode (the page still shows
/// its words).
pub fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let mut img = image::load_from_memory(bytes).ok()?;
    if img.width() > MAX_IMAGE as u32 {
        let h = ((img.height() as f32 * MAX_IMAGE as f32) / img.width() as f32).round().max(1.0) as u32;
        img = img.resize(MAX_IMAGE as u32, h, image::imageops::FilterType::Lanczos3);
    }
    let rgba = img.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

/// What a fetch brought: the site's feed, and its pictures DECKARD doesn't ship with,
/// decoded.
pub struct Fetched {
    pub feed: Feed,
    pub images: Vec<(String, ColorImage)>,
}

/// Fetch the site's feed, and the pictures it names that aren't bundled, on a thread
/// of its own. Nothing arrives if the site can't be reached or its feed can't be read:
/// the bundled copy stays.
pub fn fetch() -> std::sync::mpsc::Receiver<Fetched> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("whats-new".into())
        .spawn(move || {
            let Some(feed) = github::fetch(FEED_URL, 1 << 20).ok().and_then(|b| Feed::parse(&String::from_utf8_lossy(&b))) else {
                return;
            };
            let images = feed
                .images()
                .into_iter()
                .filter(|name| bundled_image(name).is_none() && is_file_name(name))
                .filter_map(|name| {
                    let bytes = github::fetch(&format!("{}{name}", feed.images), 4 << 20).ok()?;
                    Some((name.to_string(), decode(&bytes)?))
                })
                .collect();
            let _ = tx.send(Fetched { feed, images });
        })
        .ok();
    rx
}

/// A plain file name (no path, nothing to escape the site's picture folder).
fn is_file_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && !name.starts_with('.')
}
