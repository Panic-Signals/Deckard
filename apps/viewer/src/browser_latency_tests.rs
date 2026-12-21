//! Run with `mise exec -- cargo test -p deckard browser_filter_latency -- --ignored --nocapture`.
//! Add `--release` for the optimized comparison. DECKARD_BROWSER_LATENCY_INDEX may point to a
//! checkpointed copy of library.db3, which is copied again before opening. The default fixture
//! needs no installation. DECKARD_BROWSER_LATENCY_SAMPLES overrides the 30 pairs for local smoke runs.

use crate::mk3_io::{Mk3Io, ScreenFrame};
use crate::mk3_sink::Mk3Sink;
use crate::{App, Mk3Out};
use deckard_library::{BrowserContext, Kind, Library, Query, user::Root};
use deckard_mk3::Event;
use eframe::egui;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

const CAP: [&str; 7] = ["BUTTON_CAP_1", "BUTTON_CAP_2", "BUTTON_CAP_3", "BUTTON_CAP_4", "BUTTON_CAP_5", "BUTTON_CAP_6", "BUTTON_CAP_7"];
const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
pub(crate) enum Stage {
    Dequeued,
    Ready,
}

#[derive(Default)]
struct Trace {
    in_flight: BTreeMap<u64, WorkerTiming>,
    latest: Option<Published>,
}

struct WorkerTiming {
    dequeued: Instant,
    ready: Instant,
    acquire: Duration,
}

struct Published {
    worker: WorkerTiming,
    at: Instant,
}

thread_local! {
    static TRACE: RefCell<Option<Arc<Mutex<Trace>>>> = const { RefCell::new(None) };
    static WORKER: Cell<Option<(Instant, Duration)>> = const { Cell::new(None) };
}

pub(crate) struct WorkerTrace(Option<Arc<Mutex<Trace>>>);

pub(crate) fn worker_trace() -> WorkerTrace {
    WorkerTrace(TRACE.with(|trace| trace.borrow().clone()))
}

impl WorkerTrace {
    pub(crate) fn mark(&self, n: u64, stage: Stage) {
        let Some(trace) = &self.0 else { return };
        let now = Instant::now();
        match stage {
            Stage::Dequeued => WORKER.set(Some((now, Duration::ZERO))),
            Stage::Ready => {
                let (dequeued, acquire) = WORKER.take().expect("a dequeued request");
                trace.lock().unwrap().in_flight.insert(n, WorkerTiming { dequeued, ready: now, acquire });
            }
        }
    }
}

/// Clock only the snapshot acquisition inside a traced worker request. On a
/// cold query this includes waiting for the catalog owner to prepare the snapshot.
pub(crate) fn prepare<T>(f: impl FnOnce() -> T) -> T {
    let Some((dequeued, previous)) = WORKER.get() else { return f() };
    let start = Instant::now();
    let result = f();
    WORKER.set(Some((dequeued, previous + start.elapsed())));
    result
}

pub(crate) fn publish(n: u64) {
    TRACE.with(|trace| {
        let trace = trace.borrow();
        let Some(trace) = trace.as_ref() else { return };
        let mut trace = trace.lock().unwrap();
        if let Some(worker) = trace.in_flight.remove(&n) {
            trace.latest = Some(Published { worker, at: Instant::now() });
        }
        trace.in_flight.retain(|request, _| *request > n);
    });
}

fn take_publication() -> Option<Published> {
    TRACE.with(|trace| trace.borrow().as_ref().unwrap().lock().unwrap().latest.take())
}

#[derive(Default)]
struct Cable {
    input: VecDeque<Event>,
    latest: Option<Submitted>,
}

struct Submitted {
    at: Instant,
    screen: ScreenFrame,
}

struct Capture(Rc<RefCell<Cable>>);

impl Mk3Sink for Capture {
    fn show(&mut self, out: &Mk3Out) {
        if let Some((_, screen)) = &out.screens {
            self.0.borrow_mut().latest = Some(Submitted { at: Instant::now(), screen: screen.clone() });
        }
    }

    fn events(&mut self) -> Vec<Event> {
        self.0.borrow_mut().input.drain(..).collect()
    }
}

struct Rig {
    app: App,
    cable: Rc<RefCell<Cable>>,
    context: egui::Context,
    repaint: mpsc::Receiver<()>,
    covered: bool,
}

impl Rig {
    fn new() -> Self {
        let mut app = App::default();
        app.new_project();
        assert!(app.doc.is_some(), "open a synthetic empty project");
        // Background passes normally probe MIDI once. The test owns its detached MK3.
        app.midi_ports_at = Some(Instant::now());
        let mk3 = Mk3Io::detached();
        app.mk3_sinks.enable_device(mk3.clone());
        app.mk3 = Some(Arc::new(mk3));
        let cable = Rc::new(RefCell::new(Cable::default()));
        app.mk3_sinks.add(Capture(Rc::clone(&cable)));
        let context = egui::Context::default();
        let (wake, repaint) = mpsc::sync_channel(1);
        context.set_request_repaint_callback(move |request| {
            if request.delay.is_zero() {
                let _ = wake.try_send(());
            }
        });
        app.browser.set_repaint_context(&context);
        Self { app, cable, context, repaint, covered: false }
    }

    fn frame(&mut self, events: impl IntoIterator<Item = Event>) {
        self.cable.borrow_mut().input.extend(events);
        let mut output = self.context.run_ui(Default::default(), |ui| {
            let ctx = ui.ctx();
            if self.covered {
                self.app.background(ctx);
            } else {
                let mut requests = Vec::new();
                self.app.frame_surface_view = None;
                self.app.mk3_sync(ctx, &mut requests, false);
                self.app.frame_surface_view = None;
                self.app.handle(requests);
            }
        });
        output.textures_delta.clear();
        assert!(self.app.surface.error().is_none(), "{:?}", self.app.surface.error());
    }

    fn begin(&mut self) -> Instant {
        take_publication();
        self.cable.borrow_mut().latest = None;
        while self.repaint.try_recv().is_ok() {}
        Instant::now()
    }

    fn settle(&mut self, label: &str, started: Instant) -> Sample {
        let mut publish = None;
        loop {
            if let Some(next) = take_publication().filter(|next| next.at >= started) {
                publish = Some(next);
            }
            if let Some(published) = publish.as_ref()
                && !self.app.browser.waiting()
                && let Some(submitted) = self.cable.borrow().latest.as_ref().filter(|frame| frame.at >= published.at)
            {
                self.check_frame(label, &submitted.screen);
                return Sample::new(started, published, submitted);
            }
            assert!(
                started.elapsed() < TIMEOUT,
                "{label}: timed out awaiting results and a new screen (worker published: {}, waiting: {}, rows: {})",
                publish.is_some(),
                self.app.browser.waiting(),
                self.app.browser.results.items.len()
            );
            // Browser replies can wake the headless egui loop before the next
            // scheduled MK3 tick or pending-query repaint.
            let delay = self.app.mk3_wake().unwrap_or(crate::BACKGROUND_PACE).min(Duration::from_millis(30));
            let _ = self.repaint.recv_timeout(delay);
            self.frame([]);
        }
    }

    fn check_frame(&self, label: &str, screen: &ScreenFrame) {
        let ScreenFrame::Picture(picture) = screen else { panic!("{label}: expected a native MK3 picture") };
        let items = &self.app.browser.results.items;
        let expected = match items.len() {
            0 => "No Results".into(),
            1 => "1 Result".into(),
            count => format!("{count} Results"),
        };
        let has_text = |wanted: &str| picture.text_labels().any(|text| text == wanted);
        assert!(has_text(&expected), "{label}: MK3 should draw the published result count {expected:?}");
        if let Some(first) = items.get(self.app.browser.selected.unwrap_or_default()) {
            assert!(has_text(&first.name), "{label}: the published result row {:?} should be visible", first.name);
        }
    }

    fn move_kind(&mut self, kind: Kind) {
        let from = Kind::ALL.iter().position(|k| *k == self.app.browser.query.kind).unwrap();
        let to = Kind::ALL.iter().position(|k| *k == kind).unwrap();
        assert_eq!(from.abs_diff(to), 1, "the native buttons advance one content type");
        let button = if from > to { "BUTTON_SCREEN_1" } else { "BUTTON_SCREEN_2" };
        self.frame([Event::Button(button, true), Event::Button(button, false)]);
        assert_eq!(self.app.browser.query.kind, kind);
    }

    fn kind(&mut self, kind: Kind, label: &str) -> Sample {
        let started = self.begin();
        self.move_kind(kind);
        let sample = self.settle(label, started);
        sample
    }

    fn through_effects(&mut self) {
        // The intermediate fixture context is empty. The loading and loaded
        // pictures are identical, so there may be no new submitted screen.
        self.move_kind(Kind::Effect);
        self.app.browser.wait();
        assert!(!self.app.browser.waiting());
        self.frame([]);
    }

    fn knob(&mut self, knob: usize, target: Option<usize>, label: &str) -> Sample {
        let (choices, before) = self.choices(knob);
        let wanted = target.map(|i| choices[i].clone());
        let steps = target.map_or(0, |i| i as isize + 1) - before.map_or(0, |i| i as isize + 1);
        assert_ne!(steps, 0, "{label}: a filter edit must change the highlighted choice");
        self.frame([Event::Button(CAP[knob], true)]);
        let turn = Event::Knob(knob, 0.1 * steps.signum() as f64);
        for _ in 1..steps.unsigned_abs() {
            self.frame([turn]);
            self.app.browser.wait();
            assert!(!self.app.browser.waiting());
        }
        let started = self.begin();
        // Dismiss the overlay with knob 8 so the timing measures the filter step
        // through result rendering. The popup timer has its own surface tests.
        self.frame([turn, Event::Button(CAP[knob], false), Event::Button("BUTTON_CAP_8", true), Event::Button("BUTTON_CAP_8", false)]);
        let sample = self.settle(label, started);
        let (choices, selected) = self.choices(knob);
        assert_eq!(selected.map(|i| &choices[i]), wanted.as_ref(), "{label}: turning the knob should publish the choice");
        sample
    }

    fn choices(&self, knob: usize) -> (Vec<String>, Option<usize>) {
        let view = self.app.browser.view();
        match knob {
            0 => (view.vendors, view.vendor),
            1 => (view.products, view.product),
            2 | 3 => view.banks.into_iter().nth(knob - 2).unwrap(),
            4..=6 => view.attributes.into_iter().nth(knob - 4).unwrap(),
            _ => panic!("not a Browser filter knob"),
        }
    }

    fn largest_product(&self) -> usize {
        self.app
            .browser
            .projection
            .as_ref()
            .unwrap()
            .products
            .iter()
            .enumerate()
            .max_by_key(|(_, product)| product.count)
            .expect("products in the benchmark catalog")
            .0
    }

    fn narrowing_choices(&self, knob: usize) -> Vec<usize> {
        let projection = self.app.browser.projection.as_ref().unwrap();
        let choices = match knob {
            2 | 3 => &projection.banks[knob - 2],
            4 => match projection.types.iter().find(|row| row.parent.is_empty()) {
                Some(row) => &row.choices,
                None => return Vec::new(),
            },
            6 => &projection.characters,
            _ => panic!("expected a Bank, Type or Character facet"),
        };
        let results = self.app.browser.results.items.len();
        choices.iter().enumerate().filter(|(_, choice)| choice.count < results).map(|(index, _)| index).collect()
    }

    fn scan(&mut self, root: &Root) {
        if !self.app.browser.scanning {
            self.app.browser.rescan(vec![root.clone()]);
            self.frame([]);
        }
        let waiting = Instant::now();
        while self.app.browser.scan_status == "Indexing libraries…" {
            assert!(waiting.elapsed() < TIMEOUT, "the scan should process files");
            std::thread::sleep(Duration::from_millis(1));
            self.frame([]);
        }
        assert!(self.app.browser.scanning, "the benchmark should commit while the scan is active");
    }
}

struct Sample([Duration; 7]);

impl Sample {
    fn new(started: Instant, published: &Published, submitted: &Submitted) -> Self {
        let WorkerTiming { dequeued, ready, acquire } = published.worker;
        let worker = ready - dequeued;
        Self([
            dequeued - started,
            acquire,
            worker.saturating_sub(acquire),
            worker,
            published.at - ready,
            submitted.at - published.at,
            submitted.at - started,
        ])
    }
}

fn report(label: &str, samples: &[Sample]) {
    let headings = ["dispatch/queue", "catalog acquire", "project/edit", "worker total", "publish", "render/submit", "end-to-end"];
    eprintln!("{label} (n={})", samples.len());
    for (column, heading) in headings.into_iter().enumerate() {
        let mut values: Vec<_> = samples.iter().map(|sample| sample.0[column].as_secs_f64() * 1_000.0).collect();
        values.sort_by(f64::total_cmp);
        let percentile = |p: usize| values[(values.len() * p).div_ceil(100) - 1];
        eprintln!("  {heading:16} p50 {:8.2} ms  p95 {:8.2} ms", percentile(50), percentile(95));
    }
}

fn alternating(rig: &mut Rig, knob: usize, target: usize, label: &str, repeats: usize, scan: Option<&Root>) {
    let mut set = Vec::with_capacity(repeats);
    let mut clear = Vec::with_capacity(repeats);
    for _ in 0..repeats {
        if let Some(scan) = scan {
            rig.scan(scan);
        }
        set.push(rig.knob(knob, Some(target), label));
        if let Some(scan) = scan {
            rig.scan(scan);
        }
        clear.push(rig.knob(knob, None, label));
    }
    report(&format!("{label} set"), &set);
    report(&format!("{label} clear"), &clear);
}

fn facet(rig: &mut Rig, knob: usize, label: &str, repeats: usize, synthetic: bool) {
    let Some(target) = rig.narrowing_choices(knob).first().copied() else {
        assert!(!synthetic, "{label}: expected a fixture facet");
        eprintln!("{label}: skipped because this facet cannot narrow the largest Product's results");
        return;
    };
    alternating(rig, knob, target, label, repeats, None);
}

fn scan_root(dir: &Path) -> Root {
    let path = dir.join("scan");
    std::fs::create_dir(&path).unwrap();
    let sample = dir.join("silence.wav");
    let spec = hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut wave = hound::WavWriter::create(&sample, spec).unwrap();
    wave.write_sample(0i16).unwrap();
    wave.finalize().unwrap();
    for i in 0..40_000 {
        std::fs::hard_link(&sample, path.join(format!("{i:05}.wav"))).unwrap();
    }
    Root { path, factory: false, product: None }
}

fn category_visit(
    rig: &mut Rig,
    user: bool,
    kind: Kind,
    pass: &str,
    counts: &HashMap<BrowserContext, usize>,
    samples: &mut BTreeMap<String, Vec<Sample>>,
) {
    let label = format!("{pass} {} {kind:?}", if user { "User" } else { "Factory" });
    let started = rig.begin();
    if rig.app.browser.query.user != user {
        assert_eq!(rig.app.browser.query.kind, kind);
        rig.frame([Event::Button("BUTTON_SCREEN_4", true), Event::Button("BUTTON_SCREEN_4", false)]);
    } else {
        rig.move_kind(kind);
    }
    let count = counts[&BrowserContext { kind, user }];
    if count > 0 {
        samples.entry(label.clone()).or_default().push(rig.settle(&label, started));
    } else {
        // An empty category can already show its final screen before publication.
        rig.app.browser.wait();
        rig.frame([]);
    }
    assert_eq!((rig.app.browser.query.user, rig.app.browser.query.kind), (user, kind), "{label}");
    assert_eq!(rig.app.browser.results.items.len(), count, "{label}");
}

#[test]
fn mk3_keeps_the_complete_browser_frame_until_the_new_category_is_ready() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("library.db3");
    let mut library = Library::new(None, &index).unwrap();
    for (kind, name) in [(Kind::OneShot, "Original hit"), (Kind::Loop, "Destination loop")] {
        library.add_entry(deckard_library::Item { kind, name: name.into(), path: dir.path().join(name), ..Default::default() });
    }
    library.prepare_browser_catalogs().unwrap();
    drop(library);

    let mut rig = Rig::new();
    rig.app.browser.start(None, index, Vec::new());
    rig.frame([Event::Button("BUTTON_BROWSE", true), Event::Button("BUTTON_BROWSE", false)]);
    let started = Instant::now();
    loop {
        if let Some(frame) = rig.cable.borrow_mut().latest.take()
            && let ScreenFrame::Picture(picture) = frame.screen
            && picture.text_labels().any(|text| text == "Original hit")
        {
            assert!(picture.text_labels().any(|text| text == "ONE-SHOTS"));
            break;
        }
        assert!(started.elapsed() < TIMEOUT, "the initial One-shots frame never arrived (page: {})", rig.app.surface.page());
        let _ = rig.repaint.recv_timeout(Duration::from_millis(5));
        rig.frame([]);
    }

    for (kind, category, result) in [(Kind::Loop, "LOOPS", "Destination loop"), (Kind::Effect, "EFFECTS", "No Results")] {
        let started = Instant::now();
        rig.move_kind(kind);
        assert!(rig.cable.borrow().latest.is_none(), "a category press must leave the preceding MK3 frame visible");
        let next = loop {
            if let Some(frame) = rig.cable.borrow_mut().latest.take() {
                break frame;
            }
            assert!(started.elapsed() < TIMEOUT, "{category}: new MK3 frame never arrived");
            let _ = rig.repaint.recv_timeout(Duration::from_millis(5));
            rig.frame([]);
        };
        let ScreenFrame::Picture(picture) = next.screen else { panic!("expected a native MK3 picture") };
        assert!(picture.text_labels().any(|text| text == category));
        assert!(picture.text_labels().any(|text| text == result));
        assert!(!picture.text_labels().any(|text| text == "Loading…"));
    }
}

#[test]
#[ignore = "opt-in category latency measurement on a prepared catalog"]
fn browser_first_category_latency() {
    let dir = tempfile::tempdir().unwrap();
    let index = if let Some(input) = std::env::var_os("DECKARD_BROWSER_LATENCY_INDEX") {
        let path = dir.path().join("library.db3");
        std::fs::copy(PathBuf::from(input), &path).unwrap();
        path
    } else {
        let path = deckard_library::testing::browser_latency_fixture(dir.path());
        let mut library = Library::new(None, &path).unwrap();
        // Exercise every category and side on machines without an installed index.
        for kind in Kind::ALL {
            for user in [false, true] {
                let name = format!("Fixture {kind:?} {}", if user { "User" } else { "Factory" });
                library.add_entry(deckard_library::Item {
                    path: dir.path().join(&name),
                    name,
                    kind,
                    user,
                    vendor: "Example".into(),
                    ..Default::default()
                });
            }
        }
        path
    };
    let mut lib = Library::new(None, &index).unwrap();
    let started = Instant::now();
    let prepared = lib.prepare_browser_catalogs().unwrap();
    eprintln!("Complete browse generation preparation: {:.2?}", started.elapsed());
    let counts: HashMap<_, _> = prepared
        .into_iter()
        .map(|(ctx, catalog)| {
            let query = Query { kind: ctx.kind, user: ctx.user, ..Default::default() };
            (ctx, catalog.project(&Default::default(), &query).results.items.len())
        })
        .collect();
    drop(lib);
    assert!(counts[&BrowserContext { kind: Kind::OneShot, user: false }] > 0, "expected Factory One-shots");
    let repeats = std::env::var("DECKARD_BROWSER_LATENCY_SAMPLES").map_or(30, |v| v.parse::<usize>().unwrap());
    assert!(repeats > 0);
    let mut samples = BTreeMap::<String, Vec<Sample>>::new();
    for _ in 0..repeats {
        TRACE.with(|trace| *trace.borrow_mut() = Some(Arc::new(Mutex::new(Trace::default()))));
        let mut rig = Rig::new();
        let started = rig.begin();
        rig.app.browser.start(None, index.clone(), Vec::new());
        rig.frame([Event::Button("BUTTON_BROWSE", true), Event::Button("BUTTON_BROWSE", false)]);
        let label = "Browser session open Factory OneShot";
        samples.entry(label.into()).or_default().push(rig.settle(label, started));
        assert_eq!(rig.app.browser.results.items.len(), counts[&BrowserContext { kind: Kind::OneShot, user: false }]);
        for kind in Kind::ALL.into_iter().rev().skip(1) {
            category_visit(&mut rig, false, kind, "First visit", &counts, &mut samples);
        }
        for kind in Kind::ALL {
            category_visit(&mut rig, true, kind, "First visit", &counts, &mut samples);
        }
        for kind in Kind::ALL.into_iter().rev() {
            category_visit(&mut rig, false, kind, "Revisit", &counts, &mut samples);
        }
    }
    eprintln!("Prepared index, {repeats} independent Browser sessions in one test process; empty contexts checked without timing");
    for (label, samples) in samples {
        report(&label, &samples);
    }
}

#[test]
#[ignore = "opt-in performance measurement"]
fn browser_filter_latency() {
    // menu::settings_dir gives this test process a fresh settings directory by default.
    assert!(std::env::var_os("DECKARD_SETTINGS").is_none(), "unset DECKARD_SETTINGS before running the benchmark");
    TRACE.with(|trace| *trace.borrow_mut() = Some(Arc::new(Mutex::new(Trace::default()))));
    let dir = tempfile::tempdir().unwrap();
    let input = std::env::var_os("DECKARD_BROWSER_LATENCY_INDEX");
    let synthetic = input.is_none();
    let index = if let Some(input) = input {
        let path = dir.path().join("library.db3");
        std::fs::copy(PathBuf::from(input), &path).expect("copy the disposable real index");
        path
    } else {
        deckard_library::testing::browser_latency_fixture(dir.path())
    };
    let repeats = std::env::var("DECKARD_BROWSER_LATENCY_SAMPLES").map_or(30, |v| v.parse::<usize>().unwrap());
    assert!(repeats > 0);
    eprintln!(
        "Browser latency, {} build, {} catalog",
        if cfg!(debug_assertions) { "debug" } else { "release" },
        if synthetic { "70,000 row fixture" } else { "real index copy" }
    );
    let mut rig = Rig::new();
    let started = rig.begin();
    rig.app.browser.start(None, index, Vec::new());
    rig.frame([Event::Button("BUTTON_BROWSE", true), Event::Button("BUTTON_BROWSE", false)]);
    let cold = rig.settle("cold One-shots", started);
    assert_eq!(rig.app.surface.page(), "browse");
    if synthetic {
        assert_eq!(rig.app.browser.results.items.len(), 50_000);
    }
    report("cold Browse open (One-shots)", &[cold]);
    report("first Loops", &[rig.kind(Kind::Loop, "first Loops")]);
    if synthetic {
        assert_eq!(rig.app.browser.results.items.len(), 12_000);
    }
    let product = rig.largest_product();
    alternating(&mut rig, 1, product, "Loops Product / All Products", repeats, None);
    rig.through_effects();
    report("first Instruments", &[rig.kind(Kind::Instrument, "first Instruments")]);
    if synthetic {
        assert_eq!(rig.app.browser.results.items.len(), 8_000);
    }
    let projection = rig.app.browser.projection.as_ref().unwrap();
    if let Some(target) = projection.vendors.iter().position(|choice| choice.count < projection.results.items.len()) {
        alternating(&mut rig, 0, target, "Instruments Vendor / All Vendors", repeats, None);
    } else {
        assert!(!synthetic, "the synthetic Instruments fixture has two vendors");
        eprintln!("Instruments Vendor: no narrowing vendor in the installed index");
    }
    let product = rig.largest_product();
    alternating(&mut rig, 1, product, "Instruments Product / All Products", repeats, None);
    rig.knob(1, Some(product), "instrument product setup");
    facet(&mut rig, 4, "Instruments Type", repeats, synthetic);
    facet(&mut rig, 6, "Instruments Character", repeats, synthetic);
    rig.knob(1, None, "clear instrument product");
    rig.through_effects();
    rig.kind(Kind::Loop, "return to Loops");
    report("return to One-shots", &[rig.kind(Kind::OneShot, "return to One-shots")]);
    let product = rig.largest_product();
    alternating(&mut rig, 1, product, "One-shots Product / All Products", repeats, None);
    rig.knob(1, Some(product), "one-shot product setup");
    facet(&mut rig, 2, "One-shots Bank", repeats, synthetic);
    let banks = rig.narrowing_choices(2);
    if !banks.is_empty() {
        // Find an owner Bank with Sub-banks, if the real index has one.
        for bank in banks {
            rig.knob(2, Some(bank), "bank setup");
            if !rig.narrowing_choices(3).is_empty() {
                break;
            }
        }
        facet(&mut rig, 3, "One-shots Sub-bank", repeats, synthetic);
        rig.knob(2, None, "clear bank");
    } else {
        eprintln!("One-shots Sub-bank: skipped because the largest Product has no narrowing Bank");
    }
    facet(&mut rig, 4, "One-shots Type", repeats, synthetic);
    facet(&mut rig, 6, "One-shots Character", repeats, synthetic);
    rig.knob(1, None, "clear one-shot product");

    let project = rig.app.doc.as_ref().unwrap().borrow().project().clone();
    let mode = deckard_engine::Mode::Scene(0);
    let stop = std::sync::atomic::AtomicBool::new(false);
    let scan = scan_root(dir.path());
    std::thread::scope(|scope| {
        // The real engine renders at a 48 kHz callback cadence. No audio device or
        // live audio preferences are needed for this performance workload.
        let audio = scope.spawn(|| {
            let (mut engine, _) = deckard_engine::Engine::new(&project, None, 48_000, mode, &mut Default::default());
            engine.looping = true;
            engine.metronome = true;
            let mut buffer = [0.0; 512];
            let mut blocks = 0;
            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                engine.process(&mut buffer);
                blocks += 1;
                std::thread::sleep(Duration::from_secs_f64(256.0 / 48_000.0));
            }
            blocks
        });
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            rig.app.playing = Some(mode);
            rig.covered = true;
            alternating(&mut rig, 1, product, "Covered + playback, One-shots Product / All Products", repeats, None);
            alternating(&mut rig, 1, product, "Covered + playback + active scan, One-shots Product / All Products", repeats, Some(&scan));
        }));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        eprintln!("Audio engine rendered {} blocks during covered-window scenarios", audio.join().unwrap());
        if let Err(panic) = result {
            std::panic::resume_unwind(panic);
        }
    });
    if let Ok(status) = std::fs::read_to_string("/proc/self/status")
        && let Some(peak) = status.lines().find(|line| line.starts_with("VmHWM:"))
    {
        eprintln!("Peak process RSS {peak}");
    }
}
