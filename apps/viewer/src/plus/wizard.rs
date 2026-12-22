//! The sync window (docs/superpowers/specs/2026-12-19-sync-wizard-design.md): a step at a
//! time, as an installer's. Its frame, the way through it, and what the sync says back; the
//! steps themselves are in src/plus/steps.rs.

use super::covers::Covers;
use super::desk::{self, Shelf};
use super::draw::{self, Glyph, ink};
use super::job::{self, Progress, Totals};
use super::{Answer, Look, Target, find, store};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, pos2, vec2};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

/// The window's size, before the screen's limits.
const SIZE: Vec2 = Vec2::new(1000.0, 720.0);
const INSET: f32 = 32.0;
const FOOT: f32 = 68.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Step {
    #[default]
    Connect,
    Projects,
    Samples,
    Libraries,
    Plugins,
    Review,
    Syncing,
    Done,
}

impl Step {
    /// Those along the top.
    pub(crate) const PATH: [Step; 6] = [Step::Connect, Step::Projects, Step::Samples, Step::Libraries, Step::Plugins, Step::Review];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Step::Connect => "Connect",
            Step::Projects => "Projects",
            Step::Samples => "Samples",
            Step::Libraries => "Libraries",
            Step::Plugins => "Plug-ins",
            Step::Review => "Review",
            Step::Syncing => "Syncing",
            Step::Done => "Done",
        }
    }

    fn place(self) -> usize {
        Step::PATH.iter().position(|s| *s == self).unwrap_or(Step::PATH.len())
    }

    fn by(self, n: isize) -> Step {
        let last = Step::PATH.len() - 1;
        Step::PATH[(self.place() as isize + n).clamp(0, last as isize) as usize]
    }

    fn says(self) -> (Glyph, &'static str, &'static str) {
        match self {
            Step::Connect => (
                Glyph::Unit,
                "Connect your Maschine+",
                "Switch it on with DECKARD's USB stick in it, on the same network as this computer.",
            ),
            Step::Projects => (
                Glyph::Project,
                "Your projects and sounds",
                "Pick what to take with you. A project brings the samples it uses, wherever they are on this computer.",
            ),
            Step::Samples => (
                Glyph::Wave,
                "Your samples",
                "Samples and recordings you made in Maschine, and any other folder of samples you'd like to browse on the Maschine+.",
            ),
            Step::Libraries => (
                Glyph::Library,
                "Native Instruments libraries",
                "What you installed with Native Access that the Maschine+ can play. They're large: pick the ones you use.",
            ),
            Step::Plugins => (
                Glyph::Plug,
                "Linux plug-ins",
                "The Maschine+ runs Linux, so it needs the Linux version of a plug-in. Many makers offer one beside the Mac and Windows ones.",
            ),
            Step::Review => {
                (Glyph::Review, "Ready to sync", "Check what goes. Only what's new or changed is copied, and nothing is ever deleted.")
            }
            Step::Syncing => (Glyph::Sync, "Syncing", "You can close this window and go on working: the sync carries on."),
            Step::Done => (Glyph::Check, "All done", ""),
        }
    }
}

/// How a sync went.
#[derive(Clone, Debug, Default)]
pub(crate) struct Finished {
    pub copied: usize,
    pub bytes: u64,
    pub cancelled: bool,
    pub errors: Vec<String>,
}

/// What the next sync would copy, being worked out (no totals) or known.
pub(crate) struct Check {
    pub(super) progress: Arc<Progress>,
    pub(super) totals: Option<Result<Totals, String>>,
}

#[derive(Default)]
pub(crate) struct Wizard {
    pub step: Step,
    /// Open in the last frame.
    pub(super) shown: bool,
    pub(super) covers: Covers,
    pub(super) check: Option<Check>,
    /// When the copying began.
    pub(super) began: Option<Instant>,
    pub(super) finished: Option<Finished>,
    /// Back or forward, asked for by a step.
    pub(super) go: Option<Step>,
}

/// About how many bytes what's ticked comes to on the USB stick and on the SD card, less
/// the libraries the Maschine+ has.
pub(crate) fn ticked(look: &Look, survey: &job::Survey, s: &store::Store) -> (u64, u64) {
    let there = survey.places.there();
    let (mut stick, mut card) = (0, 0);
    let mut add = |path: &str, size: u64| {
        *(if survey.places.to_stick(path, !s.libraries_to_stick) { &mut stick } else { &mut card }) += size;
    };
    for l in look.libraries.iter().filter(|l| l.shelf != Shelf::None && s.libraries.contains(&l.name) && !l.is_there(&there)) {
        add(&l.card(), l.size);
    }
    if s.pictures {
        add(desk::PICTURES_ON_CARD, survey.pictures);
    }
    let kinds = survey.kinds.iter().filter(|(k, ..)| s.kinds.iter().any(|x| x == k.key())).map(|k| k.2);
    let projects = look.projects.iter().filter(|(p, _)| s.projects.contains(p)).map(|(_, at)| at.size);
    let samples: u64 = survey.sample_folders.iter().filter(|f| s.sample_folders.contains(&f.0)).map(|f| f.2).sum();
    if survey.places.stick.is_some() && s.libraries_to_stick {
        stick += samples;
    } else {
        card += samples;
    }
    card += kinds.chain(projects).sum::<u64>();
    (stick, card)
}

/// The libraries chosen projects use that are neither on the Maschine+ nor chosen, with
/// their sizes.
pub(crate) fn wanted(look: &Look, survey: &job::Survey, s: &store::Store) -> Vec<(String, u64)> {
    let mut out: Vec<(String, u64)> = Vec::new();
    for lib in survey.needs.iter().filter(|(p, _)| s.projects.contains(p)).flat_map(|(_, l)| l) {
        if !s.libraries.contains(lib)
            && !out.iter().any(|(n, _)| n == lib)
            && let Some(l) = look.libraries.iter().find(|l| l.name == *lib && l.shelf != Shelf::None)
        {
            out.push((lib.clone(), l.size));
        }
    }
    out
}

/// A sync's progress ("3 of 120 files, 1.2 GB of 4.0 GB"), once it knows what it copies;
/// none while it's still reading projects and comparing.
pub(crate) fn progress_text(done: usize, total: usize, bytes: u64, all: u64) -> Option<String> {
    (total > 0).then(|| format!("{done} of {total} files, {} of {}", job::bytes(bytes), job::bytes(all)))
}

/// How long `bytes` take at `speed` bytes a second: "about 2 hours 10 minutes".
pub(crate) fn how_long(bytes: u64, speed: u64) -> String {
    let minutes = (bytes / speed.max(1)).div_ceil(60);
    let some = |n: u64, what: &str| format!("{n} {what}{}", if n == 1 { "" } else { "s" });
    match minutes {
        0 | 1 => "about a minute".into(),
        2..60 => format!("about {}", some(minutes, "minute")),
        _ => {
            // (To ten minutes: it isn't known better.)
            let tens = minutes.div_ceil(10) * 10;
            let (h, m) = (tens / 60, tens % 60);
            if m == 0 { format!("about {}", some(h, "hour")) } else { format!("about {} {}", some(h, "hour"), some(m, "minute")) }
        }
    }
}

impl crate::App {
    /// The header's button: it opens the window, and fills with a running sync's progress.
    pub(crate) fn plus_header_button(&mut self, ui: &mut Ui) {
        if ui.ctx().content_rect().width() < 1340.0 {
            // (No room beside the transport: it's in the File menu.)
            return;
        }
        let (r, resp) = ui.allocate_exact_size(vec2(32.0, 24.0), Sense::click());
        let resp = resp.on_hover_text("Sync with Maschine+: take your projects, samples and libraries with you");
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Sync with Maschine+"));
        let running = self.plus.running.clone();
        // (The header's other icons' colours.)
        let c = if running.is_some() { draw::ACCENT } else { crate::layout::white(if resp.hovered() { 200 } else { 143 }) };
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r.shrink(1.0), 3.0, crate::layout::white(20));
        }
        draw::glyph(p, r.center(), 0.85, Glyph::Sync, c);
        if let Some(run) = running {
            let part = part(&run);
            let bar = Rect::from_min_size(pos2(r.left() + 5.0, r.bottom() - 1.0), vec2((r.width() - 10.0) * part, 2.0));
            p.rect_filled(bar, 1.0, c);
        }
        if resp.clicked() {
            self.plus.open = true;
        }
    }

    pub(crate) fn plus_window(&mut self, ctx: &egui::Context) {
        // (Also while it's closed: a sync goes on, and what it leaves is to be remembered.)
        self.plus_poll();
        if let Some(run) = &self.plus.running {
            if self.plus.wizard.began.is_none() && run.files_total.load(Ordering::Relaxed) > 0 {
                self.plus.wizard.began = Some(Instant::now());
            }
        }
        if self.plus.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if !self.plus.open {
            // (Not looking for units while it's closed.)
            self.plus.finder = None;
            self.plus.wizard.shown = false;
            return;
        }
        if !self.plus.wizard.shown {
            self.plus.wizard.shown = true;
            self.plus_opened();
        }
        let mut open = !ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let size = SIZE.min((ctx.content_rect().size() - Vec2::splat(32.0)).max(Vec2::splat(360.0)));
        egui::Modal::new(egui::Id::new("maschine-plus-sync")).frame(egui::Frame::NONE).backdrop_color(Color32::from_black_alpha(190)).show(
            ctx,
            |ui| {
                let (card, _) = ui.allocate_exact_size(size, Sense::hover());
                look_of(ui);
                let p = ui.painter().clone();
                p.rect_filled(card, 16.0, draw::GROUND);
                p.rect_stroke(card, 16.0, Stroke::new(1.0, ink(36)), StrokeKind::Inside);
                open &= !close_button(ui, card);
                self.plus_path(ui, card);
                let body = Rect::from_min_max(card.min + vec2(INSET, 84.0), card.max - vec2(INSET, FOOT + 12.0));
                ui.scope_builder(UiBuilder::new().max_rect(body), |ui| self.plus_step(ui));
                let foot = Rect::from_min_max(pos2(card.left(), card.bottom() - FOOT), card.max);
                p.hline(foot.x_range(), foot.top(), Stroke::new(1.0, ink(22)));
                ui.scope_builder(UiBuilder::new().max_rect(foot.shrink2(vec2(INSET, 0.0))), |ui| open &= self.plus_foot(ui));
            },
        );
        if let Some(step) = self.plus.wizard.go.take() {
            self.plus_go(step);
        }
        self.plus.open = open;
        // (Seen: the next time starts over.)
        if !open && self.plus.wizard.step == Step::Done {
            self.plus.wizard.finished = None;
            self.plus.wizard.step = Step::Connect;
            self.plus.look = None;
        }
    }

    /// Just opened: a running sync's progress, how the last one went if that wasn't seen,
    /// or the way in, connecting by itself to the Maschine+ used before.
    fn plus_opened(&mut self) {
        if self.plus.finder.is_none() && !cfg!(test) {
            self.plus.finder = Some(find::Finder::start());
            self.plus.readers = find::cards(&find::volumes());
        }
        self.plus_mirror();
        if self.plus.running.is_some() || self.plus.wizard.finished.is_some() {
            return;
        }
        if self.plus.look.is_some() {
            // (What was seen before shows meanwhile: things may be new since.)
            if !cfg!(test) && !self.plus.busy() {
                self.plus_look();
            }
            return;
        }
        self.plus.wizard.step = Step::Connect;
        if self.plus.target.is_none() {
            self.plus.target = self.plus.store().units.last().cloned().map(Target::Wifi);
        }
        self.plus_look();
    }

    /// Both sides were looked at: on from Connect. The first time, with the person's own
    /// things ticked; after that, to the Review. Looked at `again`, the step stays.
    pub(super) fn plus_looked(&mut self, again: bool) {
        let Some(look) = self.plus.look.take() else { return };
        let well = look.survey.is_ok();
        let first = !self.plus.store().chosen();
        if well && first {
            self.plus.store().tick_first(&look);
            self.plus.save();
        }
        self.plus.look = Some(look);
        if well && !again && !cfg!(test) {
            self.plus_unit_look();
        }
        match self.plus.wizard.step {
            Step::Connect if well && !again => self.plus_go(if first { Step::Projects } else { Step::Review }),
            // (Something was chosen that had to be looked at.)
            Step::Review if well => self.plus_check(),
            // (It can't be reached any more: Connect says why.)
            Step::Syncing | Step::Done => {}
            _ if !well => self.plus.wizard.step = Step::Connect,
            _ => {}
        }
    }

    pub(super) fn plus_go(&mut self, step: Step) {
        let w = &mut self.plus.wizard;
        w.finished = None;
        w.step = step;
        if let Some(c) = w.check.take() {
            c.progress.tally.cancel.store(true, Ordering::Relaxed);
        }
        if step == Step::Review {
            self.plus_check();
        }
    }

    /// Work out what a sync would copy now, for the Review.
    pub(super) fn plus_check(&mut self) {
        let (Some(target), Some(look)) = (self.plus.target.clone(), self.plus.look.take()) else { return };
        let choice = self.plus_choice(&look);
        self.plus.look = Some(look);
        let mut files = desk::Files { samples: self.samples.empty_with_libraries() };
        let cards = self.plus.store().cards.clone();
        let progress = Arc::new(Progress::default());
        let old = self.plus.wizard.check.replace(Check { progress: progress.clone(), totals: None });
        if let Some(old) = old {
            old.progress.tally.cancel.store(true, Ordering::Relaxed);
        }
        self.plus.ask(move || {
            let card = target.card();
            let totals = choice
                .since(card.as_ref(), &cards)
                .and_then(|c| job::prepare(card.as_ref(), &c, &mut files, &progress))
                .map(|p| p.totals());
            Answer::Checked(progress, totals)
        });
    }

    /// The sync ended: what it did, and how fast it was.
    pub(super) fn plus_finished(&mut self, o: &job::Outcome) {
        let run = self.plus.running.take();
        let bytes = run.map_or(0, |r| r.tally.bytes.load(Ordering::Relaxed));
        let began = self.plus.wizard.began.take();
        // (A small one says little of the speed.)
        if let Some(secs) = began.map(|b| b.elapsed().as_secs()).filter(|s| *s >= 5 && bytes > 20_000_000) {
            self.plus.store().speed = bytes / secs;
        }
        self.plus.wizard.finished = Some(Finished { copied: o.copied, bytes, cancelled: o.cancelled, errors: o.errors.clone() });
        self.plus.wizard.step = Step::Done;
    }

    /// Bytes a second, as the last sync had it, or as measured before there was one.
    pub(super) fn plus_speed(&mut self) -> u64 {
        match (self.plus.store().speed, &self.plus.target) {
            (0, Some(Target::Reader(_))) => 20_000_000,
            (0, _) => 3_000_000,
            (speed, _) => speed,
        }
    }

    /// What's left of the running sync, in time, once it's been copying for a while.
    pub(super) fn plus_time_left(&self) -> Option<String> {
        let run = self.plus.running.as_ref()?;
        let secs = self.plus.wizard.began?.elapsed().as_secs();
        let bytes = run.tally.bytes.load(Ordering::Relaxed);
        if secs < 5 || bytes < 1_000_000 {
            return None;
        }
        let left = run.bytes_total.load(Ordering::Relaxed).saturating_sub(bytes);
        Some(format!("{} left", how_long(left, bytes / secs)))
    }

    /// The steps along the top: those done ticked, the one in view lit. Each can be clicked
    /// once the Maschine+ is connected.
    fn plus_path(&mut self, ui: &mut Ui, card: Rect) {
        let now = self.plus.wizard.step;
        let busy = self.plus.running.is_some();
        let ready = !busy && self.plus.look.as_ref().is_some_and(|l| l.survey.is_ok());
        let p = ui.painter().clone();
        let (left, right) = (card.left() + INSET + 14.0, card.right() - INSET - 106.0);
        let gap = (right - left) / (Step::PATH.len() - 1) as f32;
        let y = card.top() + 38.0;
        for (i, step) in Step::PATH.into_iter().enumerate() {
            let at = pos2(left + gap * i as f32, y);
            let (done, here) = (i < now.place(), step == now);
            let words = p.layout_no_wrap(
                step.label().into(),
                if here { draw::bold(ui.ctx(), 13.5) } else { FontId::proportional(13.5) },
                if here { Color32::WHITE } else { ink(if done { 190 } else { 110 }) },
            );
            let end = at.x + 20.0 + words.size().x;
            let area = Rect::from_min_max(at - vec2(14.0, 16.0), pos2(end + 4.0, y + 16.0));
            let can = (ready || (step == Step::Connect && !busy)) && !here;
            let resp = ui.interact(area, ui.id().with(("step", i)), if can { Sense::click() } else { Sense::hover() });
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, can, format!("Step {}: {}", i + 1, step.label())));
            if here {
                p.circle_filled(at, 12.0, draw::ACCENT);
                p.text(at, Align2::CENTER_CENTER, i + 1, draw::bold(ui.ctx(), 13.0), Color32::BLACK);
            } else if done {
                p.circle_filled(at, 12.0, draw::GREEN.gamma_multiply(0.2));
                draw::glyph(&p, at, 0.75, Glyph::Check, draw::GREEN);
            } else {
                p.circle_stroke(at, 11.5, Stroke::new(1.0, ink(70)));
                p.text(at, Align2::CENTER_CENTER, i + 1, FontId::proportional(13.0), ink(120));
            }
            p.galley(pos2(at.x + 20.0, y - words.size().y / 2.0), words, Color32::WHITE);
            if i + 1 < Step::PATH.len() {
                let to = left + gap * (i + 1) as f32 - 20.0;
                let c = if done { draw::GREEN.gamma_multiply(0.5) } else { ink(34) };
                if to > end + 10.0 {
                    p.hline((end + 10.0)..=to, y, Stroke::new(1.0, c));
                }
            }
            if resp.clicked() {
                self.plus.wizard.go = Some(step);
            }
        }
    }

    fn plus_step(&mut self, ui: &mut Ui) {
        let step = self.plus.wizard.step;
        let (glyph, title, text) = step.says();
        if step != Step::Done {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
            draw::disc(ui.painter(), r.left_center() + vec2(26.0, 0.0), 26.0, glyph, draw::ACCENT);
            let words = Rect::from_min_max(r.min + vec2(68.0, 4.0), r.max);
            ui.scope_builder(UiBuilder::new().max_rect(words), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                draw::heading(ui, title, 21.0);
                draw::note(ui, text);
            });
            ui.add_space(14.0);
        }
        match step {
            Step::Connect => self.plus_connect(ui),
            Step::Projects => self.plus_choices(ui, super::steps::projects),
            Step::Samples => self.plus_choices(ui, super::steps::samples),
            Step::Libraries => self.plus_libraries(ui),
            Step::Plugins => {
                self.plus_watch_plugins(ui.ctx());
                self.plus_choices(ui, super::steps::plugins);
            }
            Step::Review => self.plus_review(ui),
            Step::Syncing => self.plus_syncing(ui),
            Step::Done => self.plus_done(ui),
        }
    }

    /// Under the step: the room there is, and the buttons. False once it's to be closed.
    fn plus_foot(&mut self, ui: &mut Ui) -> bool {
        let step = self.plus.wizard.step;
        let ready = self.plus.look.as_ref().is_some_and(|l| l.survey.is_ok());
        let mut open = true;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            match step {
                Step::Syncing => {
                    open = !draw::plain(ui, "Hide", true).clicked();
                    if draw::plain(ui, "Cancel sync", true).clicked()
                        && let Some(run) = &self.plus.running
                    {
                        run.tally.cancel.store(true, Ordering::Relaxed);
                    }
                }
                Step::Done => {
                    let well = self.plus.wizard.finished.as_ref().is_none_or(|f| f.errors.is_empty() && !f.cancelled);
                    if draw::primary(ui, "Done", true).clicked() {
                        open = false;
                    }
                    if draw::plain(ui, if well { "Back to Review" } else { "Review and try again" }, ready).clicked() {
                        self.plus.wizard.go = Some(Step::Review);
                    }
                }
                _ => {
                    if step == Step::Review {
                        let refused = matches!(
                            self.plus.wizard.check.as_ref().and_then(|c| c.totals.as_ref()),
                            Some(Ok(Totals { refused: Some(_), .. }))
                        );
                        if draw::primary(ui, "Start sync", ready && !refused).clicked() {
                            self.plus_sync();
                        }
                    } else if draw::primary(ui, "Next", ready).clicked() {
                        self.plus.wizard.go = Some(step.by(1));
                    }
                    if step != Step::Connect && draw::plain(ui, "Back", true).clicked() {
                        self.plus.wizard.go = Some(step.by(-1));
                    }
                    if !matches!(step, Step::Connect | Step::Review) {
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| self.plus_room(ui));
                    }
                }
            }
        });
        open
    }

    /// The stick's and the card's room, with what's ticked in it.
    fn plus_room(&mut self, ui: &mut Ui) {
        let Some(look) = self.plus.look.take() else { return };
        if let Ok(survey) = &look.survey {
            let (stick, card) = ticked(&look, survey, self.plus.store());
            for (glyph, name, space, adds) in survey.places.stick.map(|s| (Glyph::Stick, "USB stick", s, stick)).into_iter().chain([(
                Glyph::Card,
                "SD card",
                survey.space,
                card,
            )]) {
                room(ui, 244.0, glyph, name, space, adds);
                ui.add_space(12.0);
            }
        }
        self.plus.look = Some(look);
    }
}

/// How much of a sync is done, 0 to 1.
pub(super) fn part(run: &Progress) -> f32 {
    let all = run.bytes_total.load(Ordering::Relaxed);
    if all == 0 { 0.0 } else { (run.tally.bytes.load(Ordering::Relaxed) as f32 / all as f32).clamp(0.0, 1.0) }
}

/// A place's room: its icon, its name, what's ticked of what's free, and the bar.
pub(super) fn room(ui: &mut Ui, width: f32, g: Glyph, name: &str, space: (u64, u64), adds: u64) {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 38.0), Sense::hover());
    let over = adds > space.0;
    let c = if over { draw::RED } else { ink(170) };
    let says = if over {
        format!("{name}: {} over", job::bytes(adds - space.0))
    } else {
        format!("{name}: {} of the {} free", job::bytes(adds), job::bytes(space.0))
    };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &says));
    let p = ui.painter();
    draw::glyph(p, pos2(r.left() + 8.0, r.center().y), 0.9, g, c);
    draw::cut(p, pos2(r.left() + 26.0, r.top() + 11.0), &says, FontId::proportional(12.5), c, r.width() - 26.0);
    draw::space_bar(p, Rect::from_min_max(pos2(r.left() + 26.0, r.top() + 24.0), pos2(r.right(), r.top() + 30.0)), space, adds);
    resp.on_hover_text(format!("{name}: up to {} ticked, {} free of {}", job::bytes(adds), job::bytes(space.0), job::bytes(space.1)));
}

/// The window's own style: larger and roomier than DECKARD's panels.
fn look_of(ui: &mut Ui) {
    let s = ui.style_mut();
    s.visuals.override_text_color = Some(Color32::WHITE);
    s.visuals.extreme_bg_color = Color32::from_rgb(0x0b, 0x0c, 0x11);
    s.spacing.item_spacing = vec2(8.0, 6.0);
    s.spacing.button_padding = vec2(12.0, 4.0);
    s.text_styles.insert(egui::TextStyle::Body, FontId::proportional(13.5));
    s.text_styles.insert(egui::TextStyle::Button, FontId::proportional(13.5));
}

fn close_button(ui: &mut Ui, card: Rect) -> bool {
    let at: Pos2 = pos2(card.right() - 28.0, card.top() + 28.0);
    let r = Rect::from_center_size(at, Vec2::splat(26.0));
    let resp = ui.interact(r, ui.id().with("close"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close"));
    let s = Stroke::new(1.5, if resp.hovered() { Color32::WHITE } else { ink(150) });
    ui.painter().line_segment([at - Vec2::splat(5.0), at + Vec2::splat(5.0)], s);
    ui.painter().line_segment([at + vec2(-5.0, 5.0), at + vec2(5.0, -5.0)], s);
    resp.clicked()
}
