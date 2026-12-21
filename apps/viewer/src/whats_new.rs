//! What's New: the window DECKARD shows when it opens after an update. It has three
//! tabs: **New** (the releases since the one that ran before), **Beyond Maschine**
//! (what DECKARD does that Maschine doesn't, shown on a first run) and **All Releases**.
//! Each page has a picture, and the window has dots to flip through them, arrows, a
//! drag or the arrow keys, and a box that keeps it shut until the next release.
//! Help ▸ What's New and Help ▸ Beyond Maschine open it again any time.
//!
//! The pages are data, from the Panic Signals site (see `whats_new_feed.rs`). The
//! window opens at launch while [`Settings::whats_new_dismissed`] is not
//! [`crate::VERSION`], so a newer release shows it again; closing it with the box
//! checked saves the release it was dismissed for.

use crate::App;
use crate::whats_new_feed::{self as feed, Feed, Shown, TABS, Tab};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2,
};
use std::collections::HashMap;

/// The window's size, before the screen's limits.
const SIZE: Vec2 = Vec2::new(1040.0, 700.0);
/// The room the card leaves around itself.
const MARGIN: f32 = 48.0;
const INSET: f32 = 28.0;
const RADIUS: f32 = 18.0;
/// The most pages shown as dots; more show as "3 / 40".
const MAX_DOTS: usize = 16;

/// The card's ground, and the picture's ground behind it.
const GROUND: Color32 = Color32::from_rgb(0x14, 0x16, 0x1d);
const PICTURE_GROUND: Color32 = Color32::from_rgb(0x0b, 0x0c, 0x11);
/// The accent: the kickers, the tab in view, and the dot of the page in view.
const ACCENT: Color32 = Color32::from_rgb(0xff, 0xdd, 0x1a);
/// The links' colour, as the About card's.
const LINK: Color32 = Color32::from_rgb(0xbf, 0xdc, 0xff);

/// The window's state while it is open.
pub struct State {
    pub(crate) tab: Tab,
    /// The page in view.
    pub(crate) page: usize,
    /// The release that ran before this one: the New tab shows the releases after it.
    since: String,
    feed: Feed,
    /// The tab's pages.
    pub(crate) pages: Vec<Shown>,
    /// "Don't show this again" is checked: closing saves this release as seen.
    dont_show: bool,
    /// The pictures' textures by file name, made when first shown (None: it won't
    /// decode, or isn't there).
    textures: HashMap<String, Option<TextureHandle>>,
    /// Pictures the site sent that DECKARD doesn't ship with.
    fetched: HashMap<String, ColorImage>,
    /// The site's feed, on its way.
    remote: Option<std::sync::mpsc::Receiver<feed::Fetched>>,
    /// The drag across the picture, for flipping pages.
    swipe: f32,
    /// The wheel's horizontal travel, for flipping pages.
    scroll: f32,
    /// When the wheel last flipped a page (its inertia must not flip two).
    scrolled: Option<std::time::Instant>,
}

impl State {
    /// Open on `tab`, counting the New tab's releases from `since` (empty: just this
    /// one), with the bundled pages. `fetch`: also ask the site for its newer copy.
    pub fn open(tab: Tab, since: &str, fetch: bool) -> State {
        let mut state = State {
            tab,
            page: 0,
            since: since.to_string(),
            feed: Feed::bundled(),
            pages: Vec::new(),
            dont_show: false,
            textures: HashMap::new(),
            fetched: HashMap::new(),
            remote: fetch.then(feed::fetch),
            swipe: 0.0,
            scroll: 0.0,
            scrolled: None,
        };
        state.show_tab(tab);
        state
    }

    /// Show `tab`, from its first page.
    pub(crate) fn show_tab(&mut self, tab: Tab) {
        self.tab = tab;
        self.page = 0;
        self.pages = feed::pages(&self.feed, tab, &self.since, feed::running());
    }

    /// The site's feed arrived: show its pages, staying on the page in view.
    fn take_fetched(&mut self, fetched: feed::Fetched) {
        self.feed = fetched.feed;
        self.fetched.extend(fetched.images);
        let title = self.pages.get(self.page).map(|p| p.title.clone());
        let page = self.page;
        self.show_tab(self.tab);
        self.page =
            title.and_then(|t| self.pages.iter().position(|p| p.title == t)).unwrap_or(page.min(self.pages.len().saturating_sub(1)));
        // A picture may have changed with the feed.
        self.textures.retain(|_, t| t.is_some());
    }

    /// The texture of the picture `name`, made the first time it is asked for.
    fn texture(&mut self, ctx: &egui::Context, name: &str) -> Option<TextureHandle> {
        if !self.textures.contains_key(name) {
            let image = self.fetched.remove(name).or_else(|| feed::bundled_image(name).and_then(feed::decode));
            let tex = image.map(|img| ctx.load_texture(format!("whats-new-{name}"), img, TextureOptions::LINEAR));
            self.textures.insert(name.to_string(), tex);
        }
        self.textures.get(name).cloned().flatten()
    }
}

/// Whether What's New was dismissed (`dismissed`, the release it was closed for with
/// "Don't show this again") for `version`. A bug-fix release counts as the release it
/// fixes: closed for 0.10.0, it stays closed in 0.10.1, and opens again in 0.11.0.
pub(crate) fn dismissed_for(dismissed: &str, version: &str) -> bool {
    match (crate::github::parse_version(dismissed), crate::github::parse_version(version)) {
        (Some((dm, dn, _)), Some((vm, vn, _))) => (dm, dn) == (vm, vn),
        _ => dismissed == version,
    }
}

impl App {
    /// Open What's New on `tab` (Help ▸ What's New, Help ▸ Beyond Maschine), the New
    /// tab counting from `since`.
    pub(crate) fn open_whats_new(&mut self, tab: Tab, since: &str) {
        let fetch = crate::RELEASE_BUILD && self.settings.check_updates;
        self.whats_new = Some(State::open(tab, since, fetch));
    }

    /// At launch, not dismissed for this release: after an update, what's new since
    /// `before` (the release that ran before); on a first run (no `before`), what
    /// DECKARD adds to Maschine.
    pub(crate) fn whats_new_at_launch(&mut self, before: &str) {
        let tab = if before.is_empty() { Tab::Beyond } else { Tab::New };
        self.open_whats_new(tab, before);
    }
}

/// The tab's name in the header.
fn tab_label(state: &State, tab: Tab) -> String {
    match tab {
        Tab::New => feed::new_label(&state.feed, &state.since, feed::running()),
        Tab::Beyond => "Beyond Maschine".into(),
        Tab::All => "All Releases".into(),
    }
}

/// Draw the window; false once it is closed. Closed with the box checked, this release
/// is saved as seen, so the next launch shows it only after a newer release.
pub fn show(app: &mut App, ctx: &egui::Context) -> bool {
    // Taken out while drawn, so the card can reach the app's settings.
    let Some(mut state) = app.whats_new.take() else { return false };
    if let Some(fetched) = state.remote.as_ref().and_then(|rx| rx.try_recv().ok()) {
        state.remote = None;
        state.take_fetched(fetched);
    }
    let count = state.pages.len();
    state.page = state.page.min(count.saturating_sub(1));

    let mut open = true;
    // Escape closes; the arrow keys flip (and are taken, so the window behind doesn't
    // also act on them).
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        open = false;
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)) {
        flip(&mut state, -1);
    }
    if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)) {
        flip(&mut state, 1);
    }

    let size = SIZE.min((ctx.content_rect().size() - Vec2::splat(MARGIN)).max(Vec2::splat(360.0)));
    let resp = egui::Modal::new(egui::Id::new("whats-new")).frame(egui::Frame::NONE).backdrop_color(Color32::from_black_alpha(215)).show(
        ctx,
        |ui| {
            let (card, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.visuals_mut().override_text_color = Some(Color32::WHITE);
            ui.visuals_mut().hyperlink_color = LINK;
            ctx.data_mut(|d| d.insert_temp(crate::layout::header_rect("whats-new-card"), card));
            let painter = ui.painter().clone();
            // The card: its ground, its edge, and the lit top that makes it a slab.
            painter.rect_filled(card, RADIUS, GROUND);
            painter.rect_stroke(card, RADIUS, Stroke::new(1.0, Color32::from_white_alpha(36)), StrokeKind::Inside);
            painter.line_segment(
                [card.left_top() + Vec2::new(RADIUS, 0.5), card.right_top() - Vec2::new(RADIUS, 0.5)],
                Stroke::new(1.0, Color32::from_white_alpha(80)),
            );

            let head_cy = card.top() + 36.0;
            header(ui, &painter, &mut state, card, head_cy, &mut open);

            // The picture: its ground, the picture kept whole inside it, and the arrows
            // at its sides. A drag across it flips the pages. A page without a picture
            // sets its words larger in the picture's place.
            let foot_cy = card.bottom() - 37.0;
            let text_top = foot_cy - 17.0 - 132.0 - 12.0;
            let slot =
                Rect::from_min_max(Pos2::new(card.left() + INSET, card.top() + 78.0), Pos2::new(card.right() - INSET, text_top - 14.0));
            let swipe = ui.interact(slot, ui.id().with("swipe"), Sense::click_and_drag());
            let shown = state.pages.get(state.page).cloned();
            let tex = shown.as_ref().and_then(|p| p.image.clone()).and_then(|name| state.texture(ctx, &name));
            if let Some(tex) = &tex {
                painter.rect_filled(slot, 12.0, PICTURE_GROUND);
                painter.rect_stroke(slot, 12.0, Stroke::new(1.0, Color32::from_white_alpha(24)), StrokeKind::Inside);
                let [tw, th] = tex.size();
                let inner = slot.shrink(12.0);
                let scale = (inner.width() / tw.max(1) as f32).min(inner.height() / th.max(1) as f32);
                let r = Rect::from_center_size(inner.center(), Vec2::new(tw as f32 * scale, th as f32 * scale));
                let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
                painter
                    .add(egui::epaint::RectShape::new(r, 6.0, Color32::WHITE, Stroke::NONE, StrokeKind::Inside).with_texture(tex.id(), uv));
            }
            if swipe.dragged() {
                state.swipe += swipe.drag_delta().x;
            }
            if swipe.drag_stopped() {
                let dir = if state.swipe > 0.0 { -1 } else { 1 };
                if state.swipe.abs() > 60.0 {
                    flip(&mut state, dir);
                }
                state.swipe = 0.0;
            }
            // The wheel's sideways travel flips too (its inertia must not flip two).
            let dx = ui.input(|i| i.smooth_scroll_delta.x);
            let cooling = state.scrolled.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(300));
            if !cooling && dx != 0.0 {
                state.scroll += dx;
                if state.scroll.abs() > 80.0 {
                    let dir = if state.scroll > 0.0 { -1 } else { 1 };
                    flip(&mut state, dir);
                    state.scroll = 0.0;
                    state.scrolled = Some(std::time::Instant::now());
                }
            }
            let prev = state.page > 0 && arrow(ui, &painter, slot.left_center() + Vec2::new(26.0, 0.0), -1.0, "whats-new-prev");
            let next = state.page + 1 < count && arrow(ui, &painter, slot.right_center() - Vec2::new(26.0, 0.0), 1.0, "whats-new-next");
            if prev {
                flip(&mut state, -1);
            }
            if next {
                flip(&mut state, 1);
            }

            // The words: the kicker, the title, and the body, wrapping; below the
            // picture, or centred in its place.
            if let Some(p) = shown.clone() {
                let below = Rect::from_min_max(Pos2::new(card.left() + INSET, text_top), Pos2::new(card.right() - INSET, text_top + 132.0));
                let area = if tex.is_some() { below } else { Rect::from_min_max(slot.min, below.max).shrink2(Vec2::new(90.0, 0.0)) };
                words(ui, area, p, tex.is_none());
            }

            footer(ui, &mut state, card, foot_cy, shown.as_ref());
        },
    );
    if resp.backdrop_response.clicked() {
        open = false;
    }

    if !open {
        if state.dont_show {
            app.settings.whats_new_dismissed = crate::VERSION.to_string();
            app.settings.save();
        }
        return false;
    }
    app.whats_new = Some(state);
    true
}

/// A page's words in `area`: the kicker, the title and the body; `large`, set larger and
/// centred in it (a page without a picture).
fn words(ui: &mut egui::Ui, area: Rect, p: Shown, large: bool) {
    let (title, body, gap) = if large { (34.0, 18.0, 12.0) } else { (26.0, 14.5, 6.0) };
    let kicker = RichText::new(p.kicker).size(12.0).color(ACCENT).strong();
    let title = RichText::new(p.title).size(title).color(Color32::WHITE).strong();
    let body = RichText::new(p.body).size(body).color(Color32::from_white_alpha(205));
    let mut top = area.top();
    if large {
        // Measured as they will be laid out, to centre the block.
        let height = [&kicker, &title, &body]
            .into_iter()
            .map(|t| {
                let text = egui::WidgetText::from(t.clone());
                text.into_galley(ui, Some(egui::TextWrapMode::Wrap), area.width(), egui::FontSelection::Default).size().y
            })
            .sum::<f32>()
            + gap * 2.0
            + 2.0;
        top = (area.center().y - height / 2.0).max(area.top());
    }
    let rect = Rect::from_min_max(Pos2::new(area.left(), top), area.max);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, gap);
        ui.label(kicker);
        ui.label(title);
        ui.add_space(2.0);
        ui.label(body);
    });
}

/// The header: the wordmark, the tabs, the version, and the close cross.
fn header(ui: &mut egui::Ui, painter: &egui::Painter, state: &mut State, card: Rect, cy: f32, open: &mut bool) {
    let logo = crate::layout::deckard_logo_scaled(painter, Pos2::new(card.left() + INSET, cy), 1.0);
    let mut x = logo.right() + 24.0;
    for (i, tab) in TABS.into_iter().enumerate() {
        let label = tab_label(state, tab);
        let current = state.tab == tab;
        let galley = painter.layout_no_wrap(label, FontId::proportional(14.0), Color32::WHITE);
        let r = Rect::from_min_size(Pos2::new(x, cy - 15.0), Vec2::new(galley.size().x + 24.0, 30.0));
        let resp = ui.interact(r, ui.id().with("tab").with(i), Sense::click());
        let fill = if current {
            Color32::from_white_alpha(30)
        } else if resp.hovered() {
            Color32::from_white_alpha(14)
        } else {
            Color32::TRANSPARENT
        };
        painter.rect_filled(r, 15.0, fill);
        let colour = if current { ACCENT } else { Color32::from_white_alpha(if resp.hovered() { 230 } else { 160 }) };
        painter.galley(r.center() - galley.size() / 2.0, galley, colour);
        ui.ctx().data_mut(|d| d.insert_temp(crate::layout::header_rect(&format!("whats-new-tab-{i}")), r));
        if resp.clicked() && !current {
            state.show_tab(tab);
        }
        x = r.right() + 6.0;
    }
    let close_r = Rect::from_center_size(Pos2::new(card.right() - 20.0, card.top() + 22.0), Vec2::splat(22.0));
    let close = ui.interact(close_r, ui.id().with("close"), Sense::click());
    let c = if close.hovered() { Color32::WHITE } else { Color32::from_white_alpha(170) };
    painter.line_segment([close_r.center() + Vec2::new(-5.0, -5.0), close_r.center() + Vec2::new(5.0, 5.0)], Stroke::new(1.5, c));
    painter.line_segment([close_r.center() + Vec2::new(-5.0, 5.0), close_r.center() + Vec2::new(5.0, -5.0)], Stroke::new(1.5, c));
    ui.ctx().data_mut(|d| d.insert_temp(crate::layout::header_rect("whats-new-close"), close_r));
    if close.clicked() {
        *open = false;
    }
    painter.text(
        Pos2::new(close_r.left() - 14.0, cy),
        Align2::RIGHT_CENTER,
        crate::VERSION,
        FontId::proportional(13.0),
        Color32::from_white_alpha(140),
    );
}

/// The footer: the box that keeps it shut, the dots (or the page's number), and the
/// link to the release's notes or the manual.
fn footer(ui: &mut egui::Ui, state: &mut State, card: Rect, cy: f32, shown: Option<&Shown>) {
    let check = Rect::from_min_size(Pos2::new(card.left() + INSET, cy - 11.0), Vec2::new(280.0, 22.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(check), |ui| {
        ui.add(egui::Checkbox::new(&mut state.dont_show, "Don't show this again"));
    });
    let count = state.pages.len();
    let painter = ui.painter().clone();
    if count > MAX_DOTS {
        let r = Rect::from_center_size(Pos2::new(card.center().x, cy), Vec2::new(120.0, 22.0));
        ui.scope_builder(
            egui::UiBuilder::new().max_rect(r).layout(egui::Layout::centered_and_justified(egui::Direction::LeftToRight)),
            |ui| {
                ui.label(RichText::new(format!("{} / {count}", state.page + 1)).size(13.0).color(Color32::from_white_alpha(170)));
            },
        );
    } else {
        let spacing = 20.0;
        let x0 = card.center().x - spacing * count.saturating_sub(1) as f32 / 2.0;
        for i in 0..count {
            let at = Pos2::new(x0 + spacing * i as f32, cy);
            let current = i == state.page;
            painter.circle_filled(at, if current { 4.5 } else { 3.5 }, if current { ACCENT } else { Color32::from_white_alpha(90) });
            let r = Rect::from_center_size(at, Vec2::splat(18.0));
            let dot = ui.interact(r, ui.id().with("dot").with(i), Sense::click());
            if dot.clicked() {
                state.page = i;
            }
            if dot.hovered() && !current {
                painter.circle_stroke(at, 6.0, Stroke::new(1.0, Color32::from_white_alpha(120)));
            }
            ui.ctx().data_mut(|d| d.insert_temp(crate::layout::header_rect(&format!("whats-new-dot-{i}")), r));
        }
    }
    let (text, url) = match shown.and_then(|p| p.version.as_deref()) {
        Some(v) => (format!("Release notes for {v}"), crate::splash::release_notes_link(v)),
        None => ("Differences from Maschine, in the manual".to_string(), feed::DIFFERENCES_URL.to_string()),
    };
    let link_rect = Rect::from_min_max(Pos2::new(card.right() - INSET - 300.0, cy - 11.0), Pos2::new(card.right() - INSET, cy + 11.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(link_rect), |ui| {
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            ui.hyperlink_to(RichText::new(text).size(13.0), url);
        });
    });
}

/// Flip `dir` pages (clamped at the ends).
fn flip(state: &mut State, dir: i32) {
    let last = state.pages.len().saturating_sub(1) as i32;
    state.page = (state.page as i32 + dir).clamp(0, last) as usize;
}

/// One of the arrows at the picture's sides: a disc with a chevron pointing `dir`.
/// True when it was clicked (the caller flips the page); its rect is recorded for the
/// tests to click.
fn arrow(ui: &egui::Ui, painter: &egui::Painter, center: Pos2, dir: f32, name: &str) -> bool {
    let r = Rect::from_center_size(center, Vec2::splat(38.0));
    let resp = ui.interact(r, egui::Id::new(name), Sense::click());
    let hovered = resp.hovered();
    painter.circle_filled(r.center(), 17.0, Color32::from_white_alpha(if hovered { 56 } else { 30 }));
    // The chevron: two strokes meeting at the tip.
    let c = if hovered { Color32::WHITE } else { Color32::from_white_alpha(205) };
    let t = 4.0 * dir.signum();
    let tip = r.center() + Vec2::new(t, 0.0);
    let back = 6.0;
    painter.line_segment([r.center() + Vec2::new(-t, -back), tip], Stroke::new(2.0, c));
    painter.line_segment([r.center() + Vec2::new(-t, back), tip], Stroke::new(2.0, c));
    ui.ctx().data_mut(|d| d.insert_temp(crate::layout::header_rect(name), r));
    resp.clicked()
}
