//! Scanning, interactive lookups, and bulk preparation use separate SQLite connections.
//! A complete immutable generation stays available during additive scans.
use super::{
    Job,
    browser_filters::{CatalogError, CatalogSnapshot},
};
use deckard_library::{BrowserCatalog, BrowserContext, Kind, Library, ScanProgress, ScanRequest};
use std::collections::HashMap;
use std::sync::{
    Arc, Mutex, Weak,
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::time::{Duration, Instant};

const SCAN_PROGRESS_INTERVAL: Duration = Duration::from_millis(100);

enum Request {
    Load(BrowserContext, mpsc::Sender<Result<CatalogSnapshot, CatalogError>>),
    Write(Job, mpsc::Sender<()>),
    Scan(ScanRequest, bool),
}

#[derive(Default)]
struct WarmCatalogs {
    snapshots: HashMap<BrowserContext, CatalogSnapshot>,
    // Scanner generation, independent of the generation counters of the two readers.
    generation: u64,
    retry_generation: u64,
}

type SharedCatalogs = Arc<Mutex<WarmCatalogs>>;
type Refresh = mpsc::Sender<Option<ScanProgress>>;

pub(super) struct Catalogs {
    send: mpsc::Sender<Request>,
    active: SharedCatalogs,
    reader: Option<Mutex<Library>>,
    visibility: Arc<AtomicU64>,
}

impl Catalogs {
    pub fn start(
        lib: Library,
        jobs: Weak<mpsc::Sender<Job>>,
        progress: impl Fn(ScanProgress) + Clone + Send + 'static,
        visibility: Arc<AtomicU64>,
    ) -> Self {
        Self::start_with_scan_clock(lib, jobs, progress, visibility, Instant::now)
    }

    fn start_with_scan_clock(
        mut lib: Library,
        jobs: Weak<mpsc::Sender<Job>>,
        progress: impl Fn(ScanProgress) + Clone + Send + 'static,
        visibility: Arc<AtomicU64>,
        scan_now: impl Fn() -> Instant + Send + 'static,
    ) -> Self {
        let (send, receive) = mpsc::channel();
        // A safe persisted generation from before this process gets generation zero.
        // Its fresh replacement must also invalidate cached filter projections.
        let base = u64::from(lib.browser_generation() == 0);
        let session_generation = move |lib: &Library| base + lib.browser_generation();
        let active = Arc::new(Mutex::new(WarmCatalogs { generation: session_generation(&lib), ..Default::default() }));
        let reader = lib.browser_catalog_reader().ok().map(Mutex::new);
        let prepare = start_preparation(lib.browser_catalog_reader().ok(), active.clone(), jobs.clone(), progress.clone());
        let _ = prepare.send(None);
        let slot = Arc::clone(&active);
        let floor = Arc::clone(&visibility);
        std::thread::Builder::new()
            .name("library-catalog".into())
            .spawn(move || {
                let mut scanning: Option<ScanProgress> = None;
                let mut last_progress = None;
                loop {
                    let request = if scanning.is_some() {
                        match receive.try_recv() {
                            Ok(request) => Some(request),
                            Err(mpsc::TryRecvError::Empty) => None,
                            Err(mpsc::TryRecvError::Disconnected) => return,
                        }
                    } else {
                        let Ok(request) = receive.recv() else { return };
                        Some(request)
                    };
                    let previous_visibility = lib.browser_visibility_generation();
                    let before = session_generation(&lib);
                    let mut status = None;
                    match request {
                        Some(Request::Load(context, reply)) => {
                            // Pathless databases have only the scanner connection.
                            let _ = reply.send(load(&mut lib, context, before, false));
                            continue;
                        }
                        Some(Request::Write(job, reply)) => {
                            let cancels_scan = matches!(job, Job::Forget(_));
                            match job {
                                Job::Favorite(key, on) => {
                                    lib.set_favorite_key(&key, on);
                                    if session_generation(&lib) != before {
                                        let mut active = slot.lock().unwrap();
                                        active.generation = session_generation(&lib);
                                        // Older additive snapshots can omit newly scanned rows.
                                        // Reload those on demand under the new generation.
                                        active.snapshots.retain(|_, snapshot| snapshot.generation == before);
                                        for snapshot in active.snapshots.values_mut() {
                                            snapshot.catalog.set_favorite(&key, on);
                                            snapshot.generation = session_generation(&lib);
                                        }
                                    }
                                }
                                other => {
                                    super::run(&mut lib, other);
                                    if session_generation(&lib) != before {
                                        let revoked = previous_visibility != lib.browser_visibility_generation();
                                        invalidate(&slot, session_generation(&lib), revoked, &floor);
                                    }
                                }
                            }
                            if cancels_scan && let Some(mut report) = scanning.take() {
                                // Forget drops the scanner, so close its UI generation here.
                                report.finished = true;
                                let _ = prepare.send(Some(report));
                            } else if session_generation(&lib) != before {
                                let _ = prepare.send(None);
                            }
                            let _ = reply.send(());
                            continue;
                        }
                        Some(Request::Scan(request, force)) => {
                            last_progress = None;
                            let initial = ScanProgress { generation: request.generation, ..Default::default() };
                            let result = if force { lib.begin_scan(request).map(|_| None) } else { lib.begin_scan_if_changed(request) };
                            match result {
                                Ok(None) => scanning = Some(initial),
                                Ok(Some(report)) => {
                                    scanning = None;
                                    status = Some(report);
                                }
                                Err(e) => {
                                    scanning = None;
                                    status = Some(failed(initial, e));
                                }
                            }
                        }
                        None => {
                            let committed = scanning.take().unwrap();
                            status = Some(lib.scan_step(64).unwrap_or_else(|e| failed(committed, e)));
                        }
                    }
                    let revoked = previous_visibility != lib.browser_visibility_generation();
                    if session_generation(&lib) != before {
                        invalidate(&slot, session_generation(&lib), revoked, &floor);
                    }
                    if status.as_ref().is_some_and(|s| s.finished) {
                        // Mark the scan finished only after its replacement is available.
                        let _ = prepare.send(status);
                    } else {
                        if revoked && let Some(jobs) = jobs.upgrade() {
                            // Requery only the visible context. Building all categories here
                            // would contend with both the next scan commit and filter edits.
                            let _ = jobs.send(Job::CatalogChanged);
                        }
                        if let Some(status) = status {
                            // Keep the latest committed step for terminal reports even if its
                            // cumulative status is within the intermediate publication interval.
                            let now = scan_now();
                            if last_progress.is_none_or(|last| now.duration_since(last) >= SCAN_PROGRESS_INTERVAL) {
                                progress(status.clone());
                                last_progress = Some(now);
                            }
                            scanning = Some(status);
                        }
                    }
                }
            })
            .expect("a thread for the catalog");
        Self { send, active, reader, visibility }
    }

    pub fn snapshot(&self, context: BrowserContext, retry: bool) -> Result<CatalogSnapshot, CatalogError> {
        self.snapshot_with(context, retry, |generation, allow_previous| {
            if let Some(reader) = &self.reader {
                load(&mut reader.lock().unwrap(), context, generation, allow_previous)
            } else {
                let (reply, result) = mpsc::channel();
                let closed = || CatalogError { generation, message: "Library catalog closed".into() };
                self.send.send(Request::Load(context, reply)).map_err(|_| closed())?;
                result.recv().map_err(|_| closed())?
            }
        })
    }

    fn snapshot_with(
        &self,
        context: BrowserContext,
        retry: bool,
        mut read: impl FnMut(u64, bool) -> Result<CatalogSnapshot, CatalogError>,
    ) -> Result<CatalogSnapshot, CatalogError> {
        let mut retried = false;
        loop {
            let (generation, visibility, allow_previous) = {
                let active = self.active.lock().unwrap();
                let visibility = self.visibility.load(Ordering::Acquire);
                if let Some(snapshot) = active.snapshots.get(&context)
                    && snapshot.generation >= visibility
                    && (!retry || snapshot.generation >= active.retry_generation)
                {
                    return Ok(snapshot.clone());
                }
                (active.generation, visibility, visibility == 0 && (!retry || active.retry_generation == 0))
            };
            let result = read(generation, allow_previous);
            let mut active = self.active.lock().unwrap();
            if visibility != self.visibility.load(Ordering::Acquire) {
                if retried {
                    // This answer predates the new visibility floor and will be
                    // discarded. The revocation already queued a fresh query.
                    return Err(CatalogError { generation, message: "Library sources changed while browsing".into() });
                }
                retried = true;
                continue;
            }
            match result {
                Ok(snapshot) => {
                    // Hydration can publish a fresh generation while the interaction
                    // thread is decoding the retained payload for this context.
                    if let Some(newer) = active.snapshots.get(&context)
                        && newer.generation > snapshot.generation
                    {
                        return Ok(newer.clone());
                    }
                    let previous = active.snapshots.insert(context, snapshot.clone());
                    drop(active);
                    drop(previous);
                    return Ok(snapshot);
                }
                Err(error) => {
                    if let Some(newer) = active.snapshots.get(&context)
                        && newer.generation > generation
                    {
                        return Ok(newer.clone());
                    }
                    active.retry_generation = generation;
                    if let Some(previous) = active.snapshots.get_mut(&context) {
                        previous.error = Some(error.message);
                        return Ok(previous.clone());
                    }
                    return Err(error);
                }
            }
        }
    }

    pub fn scan(&self, request: ScanRequest, force: bool) {
        let _ = self.send.send(Request::Scan(request, force));
    }

    pub fn write(&self, job: Job) {
        let (reply, result) = mpsc::channel();
        if self.send.send(Request::Write(job, reply)).is_ok() {
            let _ = result.recv();
        }
    }
}

fn invalidate(slot: &SharedCatalogs, generation: u64, revoked: bool, floor: &AtomicU64) {
    let mut warm = slot.lock().unwrap();
    warm.generation = generation;
    if revoked {
        floor.store(generation, Ordering::Release);
        let old = std::mem::take(&mut warm.snapshots);
        drop(warm);
        drop(old);
    }
}

fn load(lib: &mut Library, context: BrowserContext, generation: u64, allow_previous: bool) -> Result<CatalogSnapshot, CatalogError> {
    let ready = if allow_previous {
        lib.usable_browser_catalog(context)
    } else {
        lib.ready_browser_catalog(context).map(|catalog| (catalog, true))
    };
    let (catalog, generation) = match ready {
        Some((ready, current)) => (ready, if current { generation } else { 0 }),
        None => {
            // New installs, migrations, and a failed optional source can still show
            // the requested committed category while the bulk builder is working.
            let catalog = lib
                .refresh_external_sources()
                .and_then(|()| lib.try_browser_snapshot(context))
                .map_err(|message| CatalogError { generation, message })?;
            (catalog, generation)
        }
    };
    Ok(CatalogSnapshot { generation, context, catalog, error: lib.ni_error.clone() })
}

fn start_preparation(
    mut reader: Option<Library>,
    slot: SharedCatalogs,
    jobs: Weak<mpsc::Sender<Job>>,
    progress: impl Fn(ScanProgress) + Send + 'static,
) -> Refresh {
    let (send, requests) = mpsc::channel::<Option<ScanProgress>>();
    std::thread::Builder::new()
        .name("library-prepare".into())
        .spawn(move || {
            let mut startup = true;
            let mut ready = None;
            while let Ok(first) = requests.recv() {
                let mut finished: Vec<_> = first.into_iter().chain(requests.try_iter().flatten()).collect();
                let generation = slot.lock().unwrap().generation;
                let Some(jobs) = jobs.upgrade() else { return };
                let first_attempt = std::mem::take(&mut startup);
                let result = match &mut reader {
                    Some(lib) if first_attempt && hydrate_startup(lib, &slot, generation) => Ok(true),
                    Some(lib) if ready == Some(generation) && lib.browser_catalogs_current() => Ok(false),
                    Some(lib) => {
                        let catalogs = lib.ready_browser_catalogs().map(Ok).unwrap_or_else(|| lib.prepare_browser_catalogs());
                        catalogs.map(|catalogs| publish_generation(&slot, generation, catalogs))
                    }
                    None => Ok(true),
                };
                match result {
                    Ok(true) => {
                        ready = Some(generation);
                        let _ = jobs.send(Job::CatalogChanged);
                    }
                    Ok(false) => {}
                    Err(message) => {
                        let mut active = slot.lock().unwrap();
                        if active.generation == generation {
                            active.retry_generation = generation;
                            for snapshot in active.snapshots.values_mut() {
                                snapshot.error = Some(message.clone());
                            }
                            drop(active);
                            let _ = jobs.send(Job::CatalogChanged);
                        }
                        for report in &mut finished {
                            report.issues.push(message.clone());
                        }
                    }
                }
                for report in finished {
                    progress(report);
                }
            }
        })
        .expect("a thread to prepare browser catalogs");
    send
}

fn hydrate_startup(lib: &Library, slot: &SharedCatalogs, generation: u64) -> bool {
    // The interactive reader is already serving the initial Factory OneShot query.
    // Warm the next expensive categories first, and leave the default until last.
    let kinds = [Kind::Instrument, Kind::Loop, Kind::Effect, Kind::Sound, Kind::Group, Kind::Project];
    let contexts = kinds
        .into_iter()
        .map(|kind| BrowserContext { kind, user: false })
        .chain(Kind::ALL.into_iter().map(|kind| BrowserContext { kind, user: true }))
        .chain([BrowserContext { kind: Kind::OneShot, user: false }]);
    lib.visit_ready_browser_catalogs(contexts, |context, catalog| {
        let mut active = slot.lock().unwrap();
        if active.generation != generation {
            return false;
        }
        // Keep the foreground copy when a first visit beat hydration.
        if active.snapshots.get(&context).is_none_or(|snapshot| snapshot.generation != generation || snapshot.error.is_some()) {
            active.snapshots.insert(context, CatalogSnapshot { generation, context, catalog, error: None });
        }
        drop(active);
        true
    })
}

fn publish_generation(slot: &SharedCatalogs, generation: u64, catalogs: Vec<(BrowserContext, BrowserCatalog)>) -> bool {
    let snapshots =
        catalogs.into_iter().map(|(context, catalog)| (context, CatalogSnapshot { generation, context, catalog, error: None })).collect();
    let mut active = slot.lock().unwrap();
    if active.generation != generation {
        return false;
    }
    let old = std::mem::replace(&mut active.snapshots, snapshots);
    drop(active);
    drop(old);
    true
}

fn failed(mut report: ScanProgress, message: String) -> ScanProgress {
    report.finished = true;
    report.issues.insert(0, message);
    report
}

#[cfg(test)]
#[path = "catalog_replacement_tests.rs"]
mod catalog_replacement_tests;
