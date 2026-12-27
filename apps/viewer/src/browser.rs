//! The browser (docs/superpowers/specs/2026-10-22-browser-design.md): its state, and
//! the library it shows, kept on a thread of its own so the window never waits on a
//! query (NI's index holds tens of thousands of items). The newest query wins; results
//! of older ones are dropped.

mod catalog_worker;
#[cfg(test)]
#[path = "browser/catalog_worker_tests.rs"]
mod catalog_worker_tests;

pub use crate::browser_filters::FilterEdit;
use crate::browser_filters::{self, BrowserFilters, FilterChange};
use deckard_library::user::Root;
use deckard_library::{BrowserProjection, BrowserResults, EffectiveFilters, FacetChoice, Item, Library, Query, TypeFacet};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicU64, Ordering},
    mpsc,
};

/// The browser's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Library,
    Files,
}

enum Job {
    Query(u64, Query),
    Edit(u64, Query, FilterChange),
    Favorite(String, bool),
    Saved(PathBuf),
    /// List the projects copied into these folders.
    Projects(Vec<PathBuf>),
    Forget(PathBuf),
    /// Find an item, then ask for the list it's in (see [`locate`]).
    Locate(u64, Query, Find),
    NativeScan(deckard_library::ScanRequest, bool),
    CatalogChanged,
}

/// What Quick Browse looks for: an item's name (or file name without its extension), and
/// the search that found it when it was loaded, if that's known.
#[derive(Clone, Debug)]
pub(crate) struct Find {
    pub(crate) name: String,
    pub(crate) recalled: Option<SavedSearch>,
}

/// A query's answer, including the effective query labels and full facet view.
type Answer = (u64, BrowserProjection, Option<String>, Option<Query>, Option<String>, u64);

pub struct Browser {
    pub open: bool,
    pub tab: Tab,
    pub query: Query,
    pub results: Arc<BrowserResults>,
    pub projection: Option<BrowserProjection>,
    pub selected: Option<usize>,
    /// A name to focus once its results are in (the controller's "show me this one").
    pub locate: Option<String>,
    /// The searches that loaded items, for Quick Browse to recall.
    pub searches: Searches,
    /// Prehear a sample when it's selected.
    pub prehear_auto: bool,
    pub prehear_gain: f32,
    /// Load a group with its sound routing (`+ ROUTING`).
    pub routing: bool,
    /// Load a group with its patterns (`+ PATTERNS`).
    pub patterns: bool,
    /// Why NI's index can't be read, if it can't.
    pub error: Option<String>,
    /// The Browser revision of the current Reaktor Rack rejection, if any.
    pub(crate) rack_import_failure: Option<u64>,
    /// The preferred parent for the controller's single row at each Type depth.
    type_focus: Vec<String>,
    requested_type_focus: Vec<String>,
    filter_revision: u64,
    /// The FILES tab's folder, what's in it, and the file chosen.
    pub files_dir: PathBuf,
    pub files: Vec<Entry>,
    pub file_selected: Option<PathBuf>,
    pub scan_status: String,
    pub product_status: std::collections::BTreeMap<String, String>,
    pub scanning: bool,
    scan_progress: Option<mpsc::Receiver<deckard_library::ScanProgress>>,
    scan_generation: u64,
    discovery: deckard_ni_content::DiscoveryReport,
    worker: Option<(Arc<mpsc::Sender<Job>>, mpsc::Receiver<Answer>)>,
    visibility: Arc<AtomicU64>,
    repaint: Option<eframe::egui::Context>,
    shown_generation: u64,
    /// Keep the last complete MK3 picture until the requested category is ready.
    held_category_generation: Option<u64>,
    revoked_focus: Option<(PathBuf, Option<String>)>,
    /// Moves on with every change (what the controller is shown follows it).
    rev: u64,
    asked: u64,
    shown: u64,
    /// Whether the selected item has something to prehear, as last looked up, and when
    /// ([`Browser::can_prehear_selected`]).
    prehear_known: std::cell::RefCell<Option<(PathBuf, std::time::Instant, bool)>>,
}

impl Default for Browser {
    fn default() -> Browser {
        Browser {
            open: false,
            tab: Tab::Library,
            query: Query::default(),
            results: Arc::default(),
            projection: None,
            selected: None,
            locate: None,
            searches: Searches::default(),
            prehear_auto: true,
            prehear_gain: 0.8,
            routing: true,
            patterns: true,
            error: None,
            rack_import_failure: None,
            type_focus: Vec::new(),
            requested_type_focus: Vec::new(),
            filter_revision: 1,
            files_dir: music_dir(),
            files: Vec::new(),
            file_selected: None,
            worker: None,
            visibility: Arc::default(),
            repaint: None,
            shown_generation: 0,
            held_category_generation: None,
            revoked_focus: None,
            scan_status: String::new(),
            product_status: Default::default(),
            scanning: false,
            scan_progress: None,
            scan_generation: 0,
            discovery: Default::default(),
            rev: 1,
            asked: 0,
            shown: 0,
            prehear_known: std::cell::RefCell::new(None),
        }
    }
}

/// The user's Music folder, else their home.
fn music_dir() -> PathBuf {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    let music = home.join("Music");
    if music.is_dir() { music } else { home }
}

impl Browser {
    /// Wake the native frame loop as soon as the worker has queued an answer.
    pub(crate) fn set_repaint_context(&mut self, ctx: &eframe::egui::Context) {
        self.repaint = Some(ctx.clone());
    }

    #[cfg(test)]
    pub fn start(&mut self, ni: Option<PathBuf>, own: PathBuf, roots: Vec<Root>) {
        self.start_with_initial_busy_timeout(ni, own, roots, None);
    }

    #[cfg(test)]
    pub(crate) fn start_with_initial_busy_timeout(
        &mut self,
        ni: Option<PathBuf>,
        own: PathBuf,
        roots: Vec<Root>,
        initial_busy_timeout: Option<std::time::Duration>,
    ) {
        self.connect(ni, own, initial_busy_timeout);
        self.check_libraries(roots, false);
    }

    /// Serve the existing index while installed library discovery runs.
    pub(crate) fn connect(&mut self, ni: Option<PathBuf>, own: PathBuf, mut initial_busy_timeout: Option<std::time::Duration>) {
        self.searches = Searches::load(own.with_file_name("quick_browse.json"));
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, answers) = mpsc::channel::<Answer>();
        let (progress_tx, progress_rx) = mpsc::channel();
        self.scan_progress = Some(progress_rx);
        let repaint = self.repaint.clone();
        let progress = {
            let repaint = repaint.clone();
            move |report| {
                if progress_tx.send(report).is_ok()
                    && let Some(ctx) = &repaint
                {
                    ctx.request_repaint_of(eframe::egui::ViewportId::ROOT);
                }
            }
        };
        let reply = move |answer| {
            tx.send(answer)?;
            if let Some(ctx) = &repaint {
                ctx.request_repaint();
            }
            Ok::<_, mpsc::SendError<Answer>>(())
        };
        let jobs = Arc::new(jobs);
        let notify = Arc::downgrade(&jobs);
        let visibility = Arc::new(AtomicU64::default());
        self.visibility = Arc::clone(&visibility);
        self.shown_generation = 0;
        #[cfg(test)]
        let latency = crate::browser_latency_tests::worker_trace();
        std::thread::Builder::new()
            .name("library".into())
            .spawn(move || {
                let mut deferred = Vec::new();
                let (mut lib, first) = loop {
                    let Ok(job) = rx.recv() else { return };
                    let n = match &job {
                        Job::Query(n, _) | Job::Locate(n, ..) | Job::Edit(n, ..) => *n,
                        // Keep scans and writes in order while the index is unavailable.
                        _ => {
                            deferred.push(job);
                            continue;
                        }
                    };
                    match Library::new_with_busy_timeout(ni.clone(), &own, initial_busy_timeout.take()) {
                        Ok(lib) => break (lib, job),
                        // A later search can reopen the database after a transient fault.
                        Err(error) => {
                            if reply((n, BrowserProjection::default(), Some(error), None, None, 0)).is_err() {
                                return;
                            }
                        }
                    }
                };
                lib.set_reader(nks_item);
                let catalogs = catalog_worker::Catalogs::start(lib, notify, progress, visibility);
                let mut filters = BrowserFilters::default();
                let snapshot = |ctx, retry| {
                    #[cfg(test)]
                    {
                        crate::browser_latency_tests::prepare(|| catalogs.snapshot(ctx, retry))
                    }
                    #[cfg(not(test))]
                    {
                        catalogs.snapshot(ctx, retry)
                    }
                };
                let mut last: Option<(u64, Query, Option<Find>)> = None;
                for job in deferred.into_iter().chain([first]).chain(&rx) {
                    let (job, first, later) = split_query(job, &rx);
                    for write in first {
                        catalogs.write(write);
                    }
                    for job in std::iter::once(job).chain(later) {
                        let retry = matches!(job, Job::Query(..) | Job::Locate(..));
                        #[cfg(test)]
                        let explicit = matches!(job, Job::Edit(..) | Job::Query(..) | Job::Locate(..));
                        let (n, q, find, edit) = match job {
                            Job::Query(n, q) => (n, q, None, None),
                            Job::Edit(n, q, change) => (n, q, None, Some(change)),
                            Job::Locate(n, q, find) => (n, q, Some(find), None),
                            Job::NativeScan(request, force) => {
                                catalogs.scan(request, force);
                                continue;
                            }
                            other => {
                                if !matches!(other, Job::CatalogChanged) {
                                    catalogs.write(other);
                                }
                                let Some((n, q, find)) = &last else { continue };
                                (*n, q.clone(), find.clone(), None)
                            }
                        };
                        #[cfg(test)]
                        if explicit {
                            latency.mark(n, crate::browser_latency_tests::Stage::Dequeued);
                        }
                        let answer = if let Some(find) = &find {
                            filters
                                .locate(|ctx| snapshot(ctx, retry), &q, find)
                                .map(|(q, p, e, g)| (n, p, e, Some(q), Some(find.name.clone()), g))
                        } else {
                            snapshot(browser_filters::context(&q), retry).map(|source| {
                                let p = match edit {
                                    Some(change) => filters.apply(&source, &q, change),
                                    None => filters.project(&source, &q),
                                };
                                let effective = browser_filters::labels(&q, &p);
                                (n, p, source.error, Some(effective), None, source.generation)
                            })
                        };
                        let answer =
                            answer.unwrap_or_else(|e| (n, BrowserProjection::default(), Some(e.message), None, None, e.generation));
                        #[cfg(test)]
                        if explicit {
                            latency.mark(n, crate::browser_latency_tests::Stage::Ready);
                        }
                        if reply(answer).is_err() {
                            return;
                        }
                        last = Some((n, q, find));
                    }
                }
            })
            .expect("a thread for the library");
        self.worker = Some((jobs, answers));
        self.refresh();
    }

    pub fn started(&self) -> bool {
        self.worker.is_some()
    }

    fn send(&mut self, job: Job) {
        if let Some((jobs, _)) = &self.worker {
            let _ = jobs.send(job);
        }
    }

    /// Seed the browser from a legacy query in a fixture.
    #[cfg(test)]
    pub fn set_query(&mut self, q: Query) {
        self.query = q;
        self.edit_filters(FilterChange::Reset);
    }

    fn clear_projection(&mut self) {
        self.held_category_generation = None;
        self.filter_revision += 1;
        self.projection = None;
        self.results = Arc::default();
        self.error = None;
        self.revoked_focus = None;
        self.selected = None;
        self.type_focus.clear();
        self.requested_type_focus.clear();
        self.query.product = None;
        self.query.bank.clear();
        self.query.browser_bank.clear();
        self.query.types.clear();
        self.query.characters.clear();
    }

    fn navigate(&mut self, kind: deckard_library::Kind, user: bool) {
        if (self.query.kind, self.query.user) != (kind, user) {
            let held_generation = self.held_category_generation.or_else(|| self.projection.as_ref().map(|_| self.shown_generation));
            self.clear_projection();
            self.held_category_generation = held_generation;
            self.query.kind = kind;
            self.query.user = user;
            self.locate = None;
            self.refresh();
        }
    }

    pub(crate) fn hold_mk3_category_frame(&mut self, stays_in_browse: bool) -> bool {
        if !stays_in_browse {
            self.held_category_generation = None;
        }
        self.held_category_generation.is_some_and(|generation| generation >= self.visibility.load(Ordering::Acquire))
    }

    fn edit_filters(&mut self, change: FilterChange) {
        self.revoked_focus = None;
        self.selected = None;
        self.locate = None;
        self.asked += 1;
        self.send(Job::Edit(self.asked, self.query.clone(), change));
    }

    /// Apply a Library filter action and report whether it belonged to this model.
    pub fn filter_action(&mut self, action: &BrowseAct) -> bool {
        use BrowseAct as B;
        let change = match action {
            B::Kind(kind) => {
                self.navigate(*kind, self.query.user);
                return true;
            }
            B::User(user) => {
                self.navigate(self.query.kind, *user);
                return true;
            }
            B::Favorites(on) => {
                self.query.favorites = *on;
                self.locate = None;
                self.selected = None;
                self.refresh();
                return true;
            }
            B::Text(text) => {
                self.query.text.clone_from(text);
                self.locate = None;
                self.selected = None;
                self.refresh();
                return true;
            }
            B::VendorKey(key) => FilterChange::Vendor(key.clone()),
            B::ProductKey(key) => FilterChange::Product(key.clone()),
            B::BankKey { level, key, product, parent } => {
                FilterChange::Bank { level: *level, key: key.clone(), owner: Some((product.clone(), parent.clone())) }
            }
            B::TypeKeys { parent, keys, edit } => {
                self.requested_type_focus = parent.iter().cloned().chain(keys.first().cloned()).collect();
                FilterChange::Type(parent.clone(), keys.clone(), *edit)
            }
            B::CharacterKeys { keys, edit } => FilterChange::Character(keys.clone(), *edit),
            #[cfg(test)]
            B::Product(label) => FilterChange::Product(label.clone()),
            #[cfg(test)]
            B::Bank(level, label) => FilterChange::Bank { level: *level, key: label.clone(), owner: None },
            #[cfg(test)]
            B::Types(path) => FilterChange::LegacyPath(path.clone()),
            #[cfg(test)]
            B::Character(label, on) => FilterChange::Character(vec![label.clone()], if *on { FilterEdit::Add } else { FilterEdit::Remove }),
            _ => return false,
        };
        if self.projection.is_some() {
            self.edit_filters(change);
        }
        true
    }

    /// Run the current query again.
    pub fn refresh(&mut self) {
        self.asked += 1;
        let q = self.query.clone();
        let n = self.asked;
        self.send(Job::Query(n, q));
    }

    pub fn set_favorite(&mut self, key: &str, on: bool) {
        self.send(Job::Favorite(key.to_string(), on));
        self.refresh();
    }

    /// A file just saved: listed at once.
    pub fn add_saved(&mut self, path: &Path) {
        self.send(Job::Saved(path.to_path_buf()));
        self.refresh();
    }

    /// Projects copied into `dirs` since they were scanned: listed by the next search.
    pub fn look_for_projects(&mut self, dirs: Vec<PathBuf>) {
        self.send(Job::Projects(dirs));
    }

    /// Scan `roots` again. The worker replays the latest search when the scan finishes,
    /// including a Quick Browse locate that was still pending.
    pub fn rescan(&mut self, roots: Vec<Root>) {
        self.check_libraries(roots, true);
    }

    fn check_libraries(&mut self, roots: Vec<Root>, force: bool) {
        self.scan_generation += 1;
        self.scanning = true;
        self.scan_status = if force { "Indexing libraries…" } else { "Checking libraries…" }.into();
        self.send(Job::NativeScan(
            deckard_library::ScanRequest { generation: self.scan_generation, discovery: self.discovery.clone(), manual: roots },
            force,
        ));
    }

    pub fn set_content_catalog(&mut self, report: deckard_ni_content::DiscoveryReport, roots: Vec<Root>, force: bool) {
        self.discovery = report;
        if self.started() {
            self.check_libraries(roots, force);
        }
    }

    /// Drop what's listed from under `dir` (a library folder taken out).
    pub fn forget(&mut self, dir: &Path) {
        self.send(Job::Forget(dir.to_path_buf()));
        self.refresh();
    }

    /// Take up results that came in; true when they changed.
    pub fn poll(&mut self) -> bool {
        if let Some(rx) = &self.scan_progress {
            while let Ok(progress) = rx.try_recv() {
                if progress.generation != self.scan_generation {
                    continue;
                }
                self.scanning = !progress.finished;
                self.product_status.extend(progress.product_status);
                self.scan_status = if progress.finished {
                    match (progress.unchanged, progress.issues.first()) {
                        (true, None) => "Libraries are up to date".into(),
                        (true, Some(issue)) => format!("Library index reused ({} issues): {issue}", progress.issues.len()),
                        (false, None) => format!("Library refreshed ({} files)", progress.processed),
                        (false, Some(issue)) => format!("Library refresh finished with {} issues: {issue}", progress.issues.len()),
                    }
                } else {
                    format!("Indexing libraries… {} files", progress.processed)
                };
            }
        }
        let Some((_, answers)) = &self.worker else { return false };
        let mut newest: Option<Answer> = None;
        while let Ok(a) = answers.try_recv() {
            if a.0 == self.asked
                && (a.0 != self.shown || a.5 >= self.shown_generation)
                && newest.as_ref().is_none_or(|current| a.5 >= current.5)
            {
                newest = Some(a);
            }
        }
        let visibility = self.visibility.load(Ordering::Acquire);
        let Some((n, projection, error, query, locate, generation)) = newest.filter(|a| a.5 >= visibility) else {
            if self.clear_revoked_projection(visibility) {
                self.rev += 1;
                return true;
            }
            return false;
        };
        self.held_category_generation = None;
        if query.is_none() && error.is_some() {
            self.clear_revoked_projection(visibility);
            self.shown = n;
            self.error = error;
            self.rev += 1;
            return true;
        }
        self.shown_generation = generation;
        self.filter_revision += 1;
        self.type_focus.clone_from(&self.requested_type_focus);
        self.rev += 1;
        if let Some(q) = query {
            self.query = q;
        }
        // An old filter's results can omit the selected preset and send focus
        // back to the first row. Only the current query may replace the list.
        let replayed = self.shown == n;
        self.shown = n;
        let keep = self.selected.and_then(|i| self.results.items.get(i)).map(|i| (i.path.clone(), i.uuid.clone()));
        let keep = keep.or_else(|| self.revoked_focus.take());
        self.results = Arc::clone(&projection.results);
        self.projection = Some(projection);
        self.selected = keep.and_then(|(p, u)| self.results.items.iter().position(|i| i.path == p && i.uuid == u));
        self.error = error;
        // The worker runs Quick Browse's search again when the library changes: that finds
        // an item indexed since, but doesn't take the focus from what was chosen since.
        if locate.is_some() && (!replayed || self.selected.is_none()) {
            self.locate = locate;
        }
        self.resolve_locate();
        #[cfg(test)]
        crate::browser_latency_tests::publish(n);
        true
    }

    fn clear_revoked_projection(&mut self, visibility: u64) -> bool {
        if self.shown_generation >= visibility || self.projection.is_none() {
            return false;
        }
        self.revoked_focus = self.selected_item().map(|i| (i.path.clone(), i.uuid.clone()));
        self.selected = None;
        self.results = Arc::default();
        self.projection = None;
        self.filter_revision += 1;
        true
    }

    /// Show `name` (a `kind` item) as if it had been browsed to: its kind, user or factory
    /// content, product and top-level type chosen, no text or favourites filter, and it
    /// focused. Not in the library: `kind` with the filters cleared.
    ///
    /// The search that listed it when it was loaded comes back first, as it was (Quick
    /// Browse), if [`Browser::searches`] knows it and it still lists the item.
    pub fn locate_item(&mut self, kind: deckard_library::Kind, name: String) {
        self.asked += 1;
        let base = Query { kind, ..self.query.clone() };
        self.clear_projection();
        self.query.kind = kind;
        self.locate = Some(name.clone());
        let recalled = self.searches.recall_search(kind, &name);
        self.send(Job::Locate(self.asked, base, Find { name, recalled }));
    }

    pub fn remember_item(&mut self, item: &Item) {
        let filters = self.projection.as_ref().map(|p| p.effective.clone());
        self.searches.remember_search(item, SavedSearch { query: self.query.clone(), filters });
    }

    /// Focus the result [`Browser::locate`] names, once the list is there.
    pub fn resolve_locate(&mut self) {
        let Some(name) = self.locate.as_deref() else { return };
        if self.waiting() {
            return;
        }
        let stem = |p: &std::path::Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
        let name = name.to_lowercase();
        let at = self.results.items.iter().position(|i| i.name.to_lowercase() == name || stem(&i.path).is_some_and(|s| s == name));
        self.locate = None;
        if at.is_some() {
            self.selected = at;
            self.rev += 1;
        }
    }

    /// Moves on with every change.
    pub fn revision(&self) -> u64 {
        self.rev
    }

    /// Something changed (a choice, the focus).
    pub fn touch(&mut self) {
        self.rack_import_failure = None;
        self.rev += 1;
    }

    pub(crate) fn touch_for(&mut self, action: &BrowseAct) {
        // The first click of a double-click selects the row. Keep the banner in
        // place so the second click still hits that row.
        if matches!(action, BrowseAct::Select(_) | BrowseAct::SelectFile(_)) {
            self.rev += 1;
        } else {
            self.touch();
        }
    }

    pub(crate) fn reject_rack_import(&mut self) {
        self.rev += 1;
        self.rack_import_failure = Some(self.rev);
    }

    /// Whether results are still to come.
    pub fn waiting(&self) -> bool {
        self.worker.is_some() && (self.shown < self.asked || self.shown_generation < self.visibility.load(Ordering::Acquire))
    }

    /// Wait for the newest query's results (tests).
    #[cfg(test)]
    pub fn wait(&mut self) {
        let t = std::time::Instant::now();
        while self.waiting() && t.elapsed() < std::time::Duration::from_secs(10) {
            if !self.poll() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
    }

    /// The library as the controller's BROWSE shows it.
    pub fn view(&self) -> deckard_lua_host::state::BrowserView {
        use deckard_library::Kind;
        let q = &self.query;
        let single = |choices: &[FacetChoice], key: Option<&String>| {
            let chosen = key.and_then(|key| choices.iter().position(|choice| &choice.key == key));
            (choices.iter().map(|choice| choice.label.clone()).collect(), chosen)
        };
        let mut attributes = [(Vec::new(), None), (Vec::new(), None), (Vec::new(), None)];
        let mut attribute_selected: [Vec<usize>; 3] = Default::default();
        let (vendors, vendor) = self.projection.as_ref().map(|p| single(&p.vendors, p.effective.vendor.as_ref())).unwrap_or_default();
        let (products, product, banks) = if let Some(p) = &self.projection {
            for (depth, attribute) in attributes.iter_mut().enumerate() {
                let (choices, parent) = self.attribute_choices(p, depth);
                let selected = |choice: &FacetChoice| {
                    if let Some(parent) = parent {
                        p.effective.types.iter().any(|path| path.starts_with(parent) && path.get(depth) == Some(&choice.key))
                    } else {
                        p.effective.characters.contains(&choice.key)
                    }
                };
                attribute.0 = choices.iter().map(|choice| choice.label.clone()).collect();
                attribute_selected[depth] = choices.iter().enumerate().filter(|(_, c)| selected(c)).map(|(i, _)| i).collect();
                attribute.1 = self
                    .type_focus
                    .get(depth)
                    .and_then(|key| choices.iter().position(|choice| &choice.key == key))
                    .filter(|i| parent.is_some() && attribute_selected[depth].contains(i))
                    .or_else(|| attribute_selected[depth].first().copied());
            }
            let (products, product) = single(&p.products, p.effective.product.as_ref());
            let banks = std::array::from_fn(|level| single(&p.banks[level], p.effective.bank.get(level)));
            (products, product, banks)
        } else {
            (Vec::new(), None, Default::default())
        };
        deckard_lua_host::state::BrowserView {
            filter_revision: self.filter_revision,
            kind: Kind::ALL.iter().position(|k| *k == q.kind).unwrap_or(0),
            user: q.user,
            vendor,
            vendors,
            product,
            products,
            banks,
            attributes,
            attribute_selected,
            results: self.results.items.iter().map(|i| (i.name.clone(), i.favorite)).collect(),
            focus: self.selected.unwrap_or(0),
            busy: self.waiting(),
            favorites: q.favorites,
            routing: self.routing,
            patterns: self.patterns,
        }
    }

    fn type_row<'a>(&self, projection: &'a BrowserProjection, depth: usize) -> Option<&'a TypeFacet> {
        let mut rows = projection.types.iter().filter(|row| row.parent.len() == depth && !row.choices.is_empty());
        let first = rows.next()?;
        std::iter::once(first).chain(rows).find(|row| self.type_focus.starts_with(&row.parent)).or(Some(first))
    }

    fn attribute_choices<'a>(&self, p: &'a BrowserProjection, depth: usize) -> (&'a [FacetChoice], Option<&'a [String]>) {
        use deckard_library::Kind;
        if depth == 2 && !matches!(self.query.kind, Kind::Project | Kind::Group | Kind::Sound) {
            (&p.characters, None)
        } else if let Some(row) = self.type_row(p, depth) {
            (&row.choices, Some(&row.parent))
        } else {
            (&[], None)
        }
    }

    /// What the controller's BROWSE asked for, as the panel would ask it.
    pub fn accepts_filter_revision(&self, revision: u64) -> bool {
        self.filter_revision == revision
    }

    pub fn from_controller(&self, call: deckard_lua_host::state::BrowseCall) -> Option<BrowseAct> {
        use deckard_lua_host::state::BrowseCall as C;
        let q = &self.query;
        let focus = self.selected.unwrap_or(0);
        Some(match call {
            C::Kind(k) => BrowseAct::Kind(*deckard_library::Kind::ALL.get(k)?),
            C::User(u) => BrowseAct::User(u),
            C::Vendor(i) => {
                let p = self.projection.as_ref().filter(|p| !p.vendors.is_empty())?;
                BrowseAct::VendorKey(match i {
                    Some(i) => Some(p.vendors.get(i)?.key.clone()),
                    None => None,
                })
            }
            C::Product(i) => {
                let p = self.projection.as_ref()?;
                BrowseAct::ProductKey(match i {
                    Some(i) => Some(p.products.get(i)?.key.clone()),
                    None => None,
                })
            }
            C::Bank(level, i) => {
                let p = self.projection.as_ref()?;
                let choices = p.banks.get(level)?;
                BrowseAct::BankKey {
                    level,
                    key: match i {
                        Some(i) => Some(choices.get(i)?.key.clone()),
                        None => None,
                    },
                    product: p.effective.product.clone()?,
                    parent: p.effective.bank.get(..level)?.to_vec(),
                }
            }
            C::Attribute(depth, i) => {
                let p = self.projection.as_ref().filter(|_| depth < 3)?;
                let (choices, parent) = self.attribute_choices(p, depth);
                if choices.is_empty() {
                    return None;
                }
                let (keys, edit) = match i {
                    Some(i) => (vec![choices.get(i)?.key.clone()], FilterEdit::Replace),
                    None => (Vec::new(), FilterEdit::Clear),
                };
                match parent {
                    Some(parent) => BrowseAct::TypeKeys { parent: parent.to_vec(), keys, edit },
                    None => BrowseAct::CharacterKeys { keys, edit },
                }
            }
            C::Focus(by) if !self.waiting() => BrowseAct::Focus((focus as i64 + by).max(0) as usize),
            C::Load if !self.waiting() => BrowseAct::Load(focus, None),
            C::ToggleFavorites => BrowseAct::Favorites(!q.favorites),
            C::Prehear if !self.waiting() => BrowseAct::Prehear(focus),
            C::Routing(on) => BrowseAct::Routing(on),
            C::Patterns(on) => BrowseAct::Patterns(on),
            _ => return None,
        })
    }

    pub fn selected_item(&self) -> Option<&Item> {
        self.selected.and_then(|i| self.results.items.get(i))
    }

    /// Whether the selected item has something to prehear ([`can_prehear`]). The panel
    /// asks every frame, and asking is up to six file lookups, so the answer is kept
    /// until the selection changes, or for a second (a preview saved meanwhile).
    pub fn can_prehear_selected(&self) -> bool {
        let Some(item) = self.selected_item() else { return false };
        let mut known = self.prehear_known.borrow_mut();
        if let Some((path, at, can)) = known.as_ref()
            && *path == item.path
            && at.elapsed() < std::time::Duration::from_secs(1)
        {
            return *can;
        }
        let can = can_prehear(item);
        *known = Some((item.path.clone(), std::time::Instant::now(), can));
        can
    }
}

/// Keep the newest query, and sort the jobs queued with it into those to run before it
/// is answered and those to hold until after. A scan queued in the same breath must not
/// run first: it walks the user's folders, and the expansions are already in the index.
/// Everything else is quick and belongs in the answer (a file just saved, a favourite
/// just set), so it runs first.
fn split_query(mut job: Job, rx: &mpsc::Receiver<Job>) -> (Job, Vec<Job>, Vec<Job>) {
    let mut first = Vec::new();
    let mut later = Vec::new();
    if matches!(job, Job::CatalogChanged) {
        while let Ok(next) = rx.try_recv() {
            match next {
                Job::CatalogChanged => continue,
                // This explicit action reprojects against the same committed data.
                explicit @ (Job::Query(..) | Job::Edit(..) | Job::Locate(..)) => job = explicit,
                other => {
                    later.push(other);
                    return (job, first, later);
                }
            }
            break;
        }
    }
    while matches!(job, Job::Query(..)) {
        match rx.try_recv() {
            Ok(next @ Job::Query(..)) => job = next,
            // These can amend session selections. Preserve the order of every edit
            // and recall even when the front end no longer needs their replies.
            Ok(edit @ (Job::Edit(..) | Job::Locate(..))) => {
                later.push(edit);
                break;
            }
            Ok(scan @ (Job::NativeScan(..) | Job::CatalogChanged)) => later.push(scan),
            // Forget cancels an earlier scan. Dispatch them in that order so the
            // deferred walk cannot reinsert rows from the removed folder.
            Ok(forget @ Job::Forget(_)) if later.iter().any(|j| matches!(j, Job::NativeScan(..))) => {
                later.push(forget);
                break;
            }
            Ok(other) => first.push(other),
            Err(_) => break,
        }
    }
    (job, first, later)
}

/// The searches that loaded items, newest last, for Quick Browse to recall (as
/// Maschine's does): an item's name, lower case, with the query that listed it. Kept in
/// `quick_browse.json` beside DECKARD's library index.
#[derive(Debug, Default)]
pub struct Searches {
    file: Option<PathBuf>,
    saved: Vec<(String, SavedSearch)>,
}

#[derive(Debug, Clone)]
pub(crate) struct SavedSearch {
    pub(crate) query: Query,
    pub(crate) filters: Option<EffectiveFilters>,
}

/// How many searches are kept; the oldest go first.
const SEARCHES_KEPT: usize = 500;

impl Searches {
    pub fn load(file: PathBuf) -> Searches {
        let saved = std::fs::read_to_string(&file)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|e| {
                let mut query = query_from_json(e.get("query")?)?;
                let snapshot = e.get("filters");
                let filters = snapshot.and_then(browser_filters::snapshot_types).map(|mut filters| {
                    if snapshot.and_then(|v| v.get("vendor")).is_none() && browser_filters::context(&query).has_vendor_filter() {
                        filters.vendor = query.vendor.take();
                    }
                    filters
                });
                Some((e.get("name")?.as_str()?.to_string(), SavedSearch { query, filters }))
            })
            .collect();
        Searches { file: Some(file), saved }
    }

    #[cfg(test)]
    pub fn remember(&mut self, item: &Item, query: &Query) {
        self.remember_search(item, SavedSearch { query: query.clone(), filters: None });
    }

    fn remember_search(&mut self, item: &Item, search: SavedSearch) {
        let stem = item.path.file_stem().map(|s| s.to_string_lossy().to_lowercase());
        let names = [Some(item.name.to_lowercase()), stem.filter(|s| !s.eq_ignore_ascii_case(&item.name))];
        for name in names.into_iter().flatten().filter(|n| !n.is_empty()) {
            self.saved.retain(|(n, _)| *n != name);
            self.saved.push((name, search.clone()));
        }
        let over = self.saved.len().saturating_sub(SEARCHES_KEPT);
        self.saved.drain(..over);
        self.save();
    }

    /// The search that loaded `name`, a sample's (`kind` a loop or a one-shot) or a
    /// preset's, the newest.
    #[cfg(test)]
    pub fn recall(&self, kind: deckard_library::Kind, name: &str) -> Option<Query> {
        self.recall_search(kind, name).map(|search| search.query)
    }

    fn recall_search(&self, kind: deckard_library::Kind, name: &str) -> Option<SavedSearch> {
        use deckard_library::Kind;
        let sample = |k: Kind| matches!(k, Kind::Loop | Kind::OneShot);
        let name = name.to_lowercase();
        self.saved.iter().rev().find(|(n, s)| *n == name && sample(s.query.kind) == sample(kind)).map(|(_, s)| s.clone())
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let all: Vec<_> = self
            .saved
            .iter()
            .map(|(name, search)| {
                let filters = search.filters.as_ref().map(|filters| {
                    serde_json::json!({
                        "vendor": filters.vendor, "product": filters.product, "bank": filters.bank,
                        "types": filters.types, "characters": filters.characters,
                    })
                });
                serde_json::json!({ "name": name, "query": query_to_json(&search.query), "filters": filters })
            })
            .collect();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(file, serde_json::Value::Array(all).to_string());
    }
}

fn query_to_json(q: &Query) -> serde_json::Value {
    serde_json::json!({
        "kind": deckard_library::Kind::ALL.iter().position(|k| *k == q.kind).unwrap_or(0),
        "user": q.user,
        "products": q.products,
        "vendor": q.vendor,
        "product": q.product,
        "bank": q.bank,
        "browser_bank": q.browser_bank,
        "types": q.types,
        "characters": q.characters,
        "text": q.text,
        "favorites": q.favorites,
    })
}

fn query_from_json(v: &serde_json::Value) -> Option<Query> {
    let strings = |key: &str| -> Vec<String> {
        v.get(key).and_then(|a| a.as_array()).map(|a| a.iter().filter_map(|s| s.as_str().map(str::to_string)).collect()).unwrap_or_default()
    };
    let text = |key: &str| v.get(key).and_then(|s| s.as_str()).map(str::to_string);
    Some(Query {
        kind: *deckard_library::Kind::ALL.get(v.get("kind")?.as_u64()? as usize)?,
        user: v.get("user").and_then(|b| b.as_bool()).unwrap_or(false),
        products: strings("products"),
        vendor: text("vendor"),
        product: text("product"),
        bank: strings("bank"),
        browser_bank: strings("browser_bank"),
        types: strings("types"),
        characters: strings("characters"),
        text: text("text").unwrap_or_default(),
        favorites: v.get("favorites").and_then(|b| b.as_bool()).unwrap_or(false),
    })
}

/// What the magnifier looks for in the library for `snd`: the sample of its Sampler's
/// zone `zone` (a loop when its path or name says so, else a one-shot), or of its Audio
/// plug-in's focused take (a loop), by file name without the extension; else the sound's
/// preset, by the sound's name, when it has a plug-in. `None` when it has neither.
pub fn locate_target(snd: &deckard_model::Sound, zone: usize) -> Option<(deckard_library::Kind, String)> {
    use deckard_library::Kind;
    let stem = |path: &str| {
        let file = path.rsplit(['/', '\\']).next().unwrap_or(path);
        file.rsplit_once('.').map_or(file, |(s, _)| s).to_string()
    };
    let sampler = snd
        .sampler
        .as_ref()
        .and_then(|x| x.zones.get(zone.min(x.zones.len().saturating_sub(1))))
        .map(|z| z.sample.path.as_str())
        .filter(|p| !p.is_empty());
    let audio = snd
        .audio
        .as_ref()
        .and_then(|a| a.takes.get(a.focused.min(a.takes.len().saturating_sub(1))))
        .map(|t| t.sample.path.as_str())
        .filter(|p| !p.is_empty());
    let (kind, name) = if let Some(path) = sampler {
        let name = stem(path);
        let kind = if path.to_lowercase().contains("loop") || deckard_library::names::tempo_in_name(&name).is_some() {
            Kind::Loop
        } else {
            Kind::OneShot
        };
        (kind, name)
    } else if let Some(path) = audio {
        (Kind::Loop, stem(path))
    } else if !snd.instrument.is_empty() {
        (Kind::Sound, snd.name.clone())
    } else {
        return None;
    };
    (!name.is_empty()).then_some((kind, name))
}

fn run(lib: &mut Library, job: Job) {
    match job {
        Job::Favorite(key, on) => lib.set_favorite_key(&key, on),
        Job::Saved(p) => lib.add_saved(&p),
        Job::Projects(dirs) => lib.look_for_projects(&dirs),
        Job::Forget(dir) => lib.forget(&dir),
        Job::Query(..) | Job::Edit(..) | Job::Locate(..) | Job::NativeScan(..) | Job::CatalogChanged => {}
    }
}

/// What the browser asks the app to do.
#[derive(Debug, Clone, PartialEq)]
pub enum BrowseAct {
    /// Show or hide the panel.
    Toggle,
    Tab(Tab),
    Kind(deckard_library::Kind),
    User(bool),
    Favorites(bool),
    VendorKey(Option<String>),
    ProductKey(Option<String>),
    BankKey {
        level: usize,
        key: Option<String>,
        product: String,
        parent: Vec<String>,
    },
    TypeKeys {
        parent: Vec<String>,
        keys: Vec<String>,
        edit: FilterEdit,
    },
    CharacterKeys {
        keys: Vec<String>,
        edit: FilterEdit,
    },
    #[cfg(test)]
    Product(Option<String>),
    /// Bank (0) or Sub-bank (1). None selects all at that level.
    #[cfg(test)]
    Bank(usize, Option<String>),
    /// The chosen type's levels.
    #[cfg(test)]
    Types(Vec<String>),
    /// Focus result `.0`, without prehearing it (the controller moves it).
    Focus(usize),
    /// A character chosen (true) or not.
    #[cfg(test)]
    Character(String, bool),
    Text(String),
    Select(usize),
    /// Load result `.0` into a sound (group, sound), else into the focus.
    Load(usize, Option<(usize, usize)>),
    Favorite(usize, bool),
    Prehear(usize),
    PrehearAuto(bool),
    Gain(f32),
    /// Load groups with (`true`) or without (`false`) their sound routing (`+ ROUTING`).
    Routing(bool),
    /// Load groups with (`true`) or without (`false`) their patterns (`+ PATTERNS`).
    Patterns(bool),
    /// FILES: show this folder.
    Folder(PathBuf),
    /// FILES: the folder above.
    Up,
    /// FILES: pin a folder (true) or unpin it.
    PinFolder(PathBuf, bool),
    /// FILES: a file chosen (prehears it).
    SelectFile(PathBuf),
    /// Stop the browser's prehear playback.
    StopPrehear,
    /// Restart a FILES sample or preview from the beginning.
    PrehearFile(PathBuf),
    /// FILES: load a file into a sound (group, sound), else into the focus.
    LoadFile(PathBuf, Option<(usize, usize)>),
    /// Preferences ▸ Library: a folder of sound packs added (true) or taken out.
    LibraryFolder(PathBuf, bool),
    /// Scan the library folders again (a newly installed expansion).
    Rescan,
    /// Open `path`'s folder in the system file manager (selecting the file when it exists).
    RevealFile(PathBuf),
}

/// Whether `item` has something to prehear: a sample, or a preset's preview.
pub fn can_prehear(item: &Item) -> bool {
    prehear_file(item).is_some()
}

/// The file to prehear for `item`: a sample itself; for a sound, group, instrument or
/// effect, the preview Maschine keeps beside it (`.previews/<file name>.ogg`, or a `.wav`
/// preview in `.previews/`, as Save Sound writes: [`preview_path`]) when there is one.
pub fn prehear_file(item: &Item) -> Option<PathBuf> {
    let roots = NBPL.get_or_init(Default::default).lock().expect("preview catalog").clone();
    prehear_file_with_nbpl(item, None).or_else(|| roots.iter().find_map(|root| prehear_file_with_nbpl(item, Some(root))))
}

pub(crate) fn prehear_file_with_nbpl(item: &Item, nbpl_samples: Option<&Path>) -> Option<PathBuf> {
    use deckard_library::Kind;
    match item.kind {
        Kind::Loop | Kind::OneShot => Some(item.path.clone()),
        Kind::Sound | Kind::Group | Kind::Instrument | Kind::Effect => {
            let name = item.path.file_name()?.to_string_lossy();
            let stem = item.path.file_stem().map(|s| s.to_string_lossy());
            let uuid = item.uuid.as_deref();
            if let Some(snapshot) = &item.reaktor_snapshot
                && uuid != Some(snapshot.uuid().as_str())
            {
                return None;
            }
            if let Some(parent) = item.path.parent()
                && let Some(hit) = preview_in_dir(&parent.join(".previews"), &name, stem.as_deref(), uuid)
            {
                return Some(hit);
            }
            let nbpl_previews = nbpl_samples?.join(item.preview_subpath.as_ref()?).join(".previews");
            preview_in_dir(&nbpl_previews, &name, stem.as_deref(), uuid)
        }
        Kind::Project => None,
    }
}

fn preview_in_dir(previews: &Path, name: &str, stem: Option<&str>, uuid: Option<&str>) -> Option<PathBuf> {
    if let Some(uuid) = uuid.filter(|u| !u.is_empty()) {
        for ext in ["ogg", "wav"] {
            let p = previews.join(format!("{name}-{uuid}.{ext}"));
            if p.is_file() {
                return Some(p);
            }
        }
    }
    if uuid.is_some() && Item::is_ensemble_container(Path::new(name)) {
        return None;
    }
    for ext in ["ogg", "wav"] {
        let p = previews.join(format!("{name}.{ext}"));
        if p.is_file() {
            return Some(p);
        }
    }
    let stem = stem?;
    for ext in ["ogg", "wav"] {
        let p = previews.join(format!("{stem}.{ext}"));
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

static NBPL: OnceLock<std::sync::Mutex<Vec<PathBuf>>> = OnceLock::new();
/// Called by discovery on its worker; a new revision replaces cached misses too.
pub fn set_content_catalog(_revision: u64, installations: &[deckard_ni_content::Installation]) {
    let roots = installations
        .iter()
        .filter(|i| i.name.eq_ignore_ascii_case("Native Browser Preview Library"))
        .filter_map(|i| i.root.as_ref())
        .map(|p| p.join("Samples"))
        .filter(|p| p.is_dir())
        .collect();
    *NBPL.get_or_init(Default::default).lock().expect("preview catalog") = roots;
}

/// Where the audio preview of the sound, group, instrument or effect file `file` goes:
/// `.previews/<file name>.wav` beside it, which [`prehear_file`] finds.
pub fn preview_path(file: &Path) -> PathBuf {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    file.parent().unwrap_or(Path::new("")).join(".previews").join(format!("{name}.wav"))
}

/// Write `audio` (interleaved stereo at `rate`) as the 16-bit WAV preview `out`.
pub fn write_preview(out: &Path, audio: &[f32], rate: u32) -> Result<(), String> {
    use deckard_engine::export::{BitDepth, FileType, encode};
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(out, encode(audio, rate, FileType::Wav, BitDepth::Int16, None)).map_err(|e| format!("{}: {e}", out.display()))
}

/// A FILES row: a folder, or a file the browser can load.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub dir: bool,
}

/// What `dir` holds that FILES shows: its folders, then the files DECKARD loads
/// (Maschine's, and samples), each by name ignoring case; hidden ones left out.
pub fn list_folder(dir: &Path) -> Vec<Entry> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Entry> = rd
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .filter_map(|e| {
            let path = e.path();
            let dir = e.file_type().ok()?.is_dir();
            (dir || deckard_library::Kind::of_file(&path).is_some()).then_some(Entry { path, dir })
        })
        .collect();
    out.sort_by_key(|e| (!e.dir, e.path.file_name().map(|n| n.to_string_lossy().to_lowercase())));
    out
}

/// An NKS preset as the library lists it: its tags, and its plug-in as product.
fn nks_item(path: &Path) -> std::io::Result<Option<Item>> {
    use deckard_plugins::nks;
    let bytes = std::fs::read(path)?;
    let (Ok(p), Some(stem)) = (nks::parse(&bytes), path.file_stem()) else { return Ok(None) };
    let fx = p.info.device_type == "FX" || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("nksfx"));
    Ok(Some(Item {
        vendor: if p.info.vendor.is_empty() { p.vendor.unwrap_or_default() } else { p.info.vendor },
        kind: if fx { deckard_library::Kind::Effect } else { deckard_library::Kind::Instrument },
        user: true,
        name: if p.info.name.is_empty() { stem.to_string_lossy().into_owned() } else { p.info.name },
        path: path.to_path_buf(),
        product: p.name,
        bank: deckard_ni_content::metadata::trim_bank_chain(p.info.bankchain),
        types: p.info.types,
        characters: p.info.characters,
        author: p.info.author,
        ..Item::default()
    }))
}

/// A file as a library item (its kind from its extension or name).
pub fn item_of(path: &Path) -> Option<Item> {
    let kind = deckard_library::Kind::of_file(path)?;
    let name = path.file_stem()?.to_string_lossy().into_owned();
    Some(Item { kind, user: true, name, path: path.to_path_buf(), ..Item::default() })
}

/// What [`reveal_file`] opens in the system file manager.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum RevealTarget {
    /// Open the containing folder and highlight this existing file.
    File(PathBuf),
    /// Open this existing folder directly.
    Folder(PathBuf),
}

/// Normalize `path` for the platform's file manager: absolute, and on Windows using
/// backslashes without a `\\?\` verbatim prefix (which `explorer.exe` rejects).
fn normalize_for_shell(path: &Path) -> PathBuf {
    let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    #[cfg(windows)]
    {
        let s = abs.to_string_lossy();
        let stripped = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = s.strip_prefix(r"\\?\") {
            rest.to_string()
        } else {
            s.into_owned()
        };
        PathBuf::from(stripped.replace('/', r"\"))
    }
    #[cfg(not(windows))]
    {
        abs
    }
}

/// Resolve `path` to an existing file to highlight or folder to open. If the file itself
/// is missing, fall back to its containing folder when that exists.
pub(crate) fn reveal_target(path: &Path) -> std::io::Result<RevealTarget> {
    if path.as_os_str().is_empty() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "no file path"));
    }
    if path.is_dir() {
        return Ok(RevealTarget::Folder(normalize_for_shell(path)));
    }
    if path.exists() || path.symlink_metadata().is_ok() {
        return Ok(RevealTarget::File(normalize_for_shell(path)));
    }
    if let Some(parent) = path.parent().filter(|p| p.is_dir()) {
        return Ok(RevealTarget::Folder(normalize_for_shell(parent)));
    }
    Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("{} does not exist", path.display())))
}

#[cfg(windows)]
pub(crate) fn windows_select_arg(path: &Path) -> std::ffi::OsString {
    let mut arg = std::ffi::OsString::from("/select,\"");
    arg.push(path.as_os_str());
    arg.push("\"");
    arg
}

pub(crate) fn reveal_command(target: &RevealTarget) -> std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let mut cmd = std::process::Command::new("explorer.exe");
        match target {
            RevealTarget::File(p) => {
                cmd.raw_arg(windows_select_arg(p));
            }
            RevealTarget::Folder(p) => {
                cmd.arg(p);
            }
        }
        cmd
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        match target {
            RevealTarget::File(p) => {
                cmd.arg("-R").arg(p);
            }
            RevealTarget::Folder(p) => {
                cmd.arg(p);
            }
        }
        cmd
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        match target {
            RevealTarget::File(p) => {
                cmd.arg(p.parent().unwrap_or(p));
            }
            RevealTarget::Folder(p) => {
                cmd.arg(p);
            }
        }
        cmd
    }
}

/// Open `path`'s folder in the system file manager, selecting the file when it exists.
pub fn reveal_file(path: &Path) -> std::io::Result<()> {
    let target = reveal_target(path)?;
    reveal_command(&target).spawn()?;
    Ok(())
}

impl crate::App {
    /// Open `path`'s location in the system file manager, reporting any error in `self.status`.
    pub(crate) fn reveal_browser_file(&mut self, path: &Path) {
        if let Err(e) = reveal_file(path) {
            self.status = format!("can't open file location: {e}");
        }
    }
}

#[cfg(test)]
mod query_order_tests {
    use super::*;

    fn scan_job() -> Job {
        Job::NativeScan(deckard_library::ScanRequest { generation: 1, discovery: Default::default(), manual: Vec::new() }, false)
    }

    /// A file saved (or a favourite set) just before a query is in that query's answer:
    /// only the folder walk waits until after it.
    #[test]
    fn a_save_queued_before_a_query_runs_before_its_answer() {
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Query(1, Query::default())).unwrap();
        tx.send(scan_job()).unwrap();
        tx.send(Job::Saved("Hit.wav".into())).unwrap();
        tx.send(Job::Favorite("k".into(), true)).unwrap();
        tx.send(Job::Query(2, Query::default())).unwrap();
        let (job, first, later) = split_query(rx.recv().unwrap(), &rx);
        assert!(matches!(job, Job::Query(2, _)), "the newest query");
        assert!(matches!(first.as_slice(), [Job::Saved(_), Job::Favorite(..)]), "run before the answer, in order");
        assert!(matches!(later.as_slice(), [Job::NativeScan(..)]), "the walk waits");
    }

    #[test]
    fn a_query_is_answered_before_a_scan_queued_behind_it() {
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Query(1, Query::default())).unwrap();
        tx.send(scan_job()).unwrap();
        tx.send(Job::Query(2, Query { text: "snare".into(), ..Query::default() })).unwrap();
        let (job, first, later) = split_query(rx.recv().unwrap(), &rx);
        match job {
            Job::Query(2, q) => assert_eq!(q.text, "snare"),
            _ => panic!("the newest query"),
        }
        assert!(first.is_empty());
        assert!(matches!(later.as_slice(), [Job::NativeScan(..)]));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn an_old_query_cannot_send_the_second_preset_back_to_the_first() {
        let items: Vec<_> = ["First", "Second", "Third"]
            .into_iter()
            .map(|name| Item {
                path: PathBuf::from(format!("{name}.nksf")),
                name: name.into(),
                kind: deckard_library::Kind::Instrument,
                ..Default::default()
            })
            .collect();
        let (jobs, _) = mpsc::channel();
        let (answers, received) = mpsc::channel();
        let mut browser = Browser {
            worker: Some((Arc::new(jobs), received)),
            asked: 2,
            selected: Some(1),
            results: BrowserResults { items: items.clone().into(), ..Default::default() }.into(),
            ..Default::default()
        };
        answers
            .send((
                1,
                BrowserProjection {
                    results: BrowserResults { items: vec![items[0].clone()].into(), ..Default::default() }.into(),
                    ..Default::default()
                },
                None,
                None,
                None,
                0,
            ))
            .unwrap();
        assert!(!browser.poll());
        assert_eq!(browser.selected_item().unwrap().name, "Second");
        assert!(browser.waiting());
        answers
            .send((
                2,
                BrowserProjection { results: BrowserResults { items: items.into(), ..Default::default() }.into(), ..Default::default() },
                None,
                None,
                None,
                0,
            ))
            .unwrap();
        assert!(browser.poll());
        assert_eq!(browser.selected_item().unwrap().name, "Second");
        assert!(!browser.waiting());
    }
}

#[cfg(test)]
mod current_query_tests {
    use super::*;
    #[test]
    fn stale_results_after_current_results_in_the_same_drain_are_ignored() {
        let (jobs, _) = mpsc::channel();
        let (answers, received) = mpsc::channel();
        let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 2, ..Default::default() };
        let current =
            Item { path: "current.nksf".into(), name: "Current".into(), kind: deckard_library::Kind::Instrument, ..Default::default() };
        answers
            .send((
                2,
                BrowserProjection {
                    results: BrowserResults { items: vec![current].into(), ..Default::default() }.into(),
                    ..Default::default()
                },
                None,
                None,
                None,
                0,
            ))
            .unwrap();
        answers.send((1, BrowserProjection::default(), Some("old failure".into()), None, None, 0)).unwrap();
        assert!(browser.poll());
        assert_eq!(browser.results.items[0].name, "Current");
        assert!(browser.error.is_none());
        assert!(!browser.waiting());
    }

    #[test]
    fn a_replayed_locate_focuses_an_item_after_an_initial_miss() {
        let (jobs, _) = mpsc::channel();
        let (answers, received) = mpsc::channel();
        let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 1, ..Default::default() };
        answers.send((1, BrowserProjection::default(), None, None, Some("New hit".into()), 0)).unwrap();
        assert!(browser.poll());
        assert!(browser.selected_item().is_none());
        let item = Item { name: "New hit".into(), path: "hit.wav".into(), ..Default::default() };
        let projection =
            BrowserProjection { results: BrowserResults { items: vec![item].into(), ..Default::default() }.into(), ..Default::default() };
        answers.send((1, projection, None, None, Some("New hit".into()), 0)).unwrap();
        assert!(browser.poll());
        assert_eq!(browser.selected_item().unwrap().name, "New hit");
    }

    #[test]
    fn prehear_file_resolves_ogg_and_wav_previews_for_instruments_effects_groups_and_sounds() {
        use deckard_library::Kind;
        let dir = std::env::temp_dir().join(format!("deckard_prehear_test_{}", std::process::id()));
        let previews = dir.join(".previews");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&previews).unwrap();

        let inst_ogg = previews.join("Lead.nksf.ogg");
        let fx_full_wav = previews.join("Chorus.nksfx.wav");
        let fx_wav = previews.join("Dub.wav");
        let grp_ogg = previews.join("Kit.mxgrp.ogg");
        let snd_ogg = previews.join("Kick.mxsnd.ogg");
        for p in [&inst_ogg, &fx_full_wav, &fx_wav, &grp_ogg, &snd_ogg] {
            std::fs::write(p, b"test").unwrap();
        }

        let item = |kind, file: &str| Item { kind, path: dir.join(file), name: file.into(), ..Default::default() };
        assert!(can_prehear(&item(Kind::Loop, "Break.wav")));
        assert_eq!(prehear_file(&item(Kind::Instrument, "Lead.nksf")), Some(inst_ogg));
        assert_eq!(prehear_file(&item(Kind::Effect, "Chorus.nksfx")), Some(fx_full_wav));
        assert_eq!(prehear_file(&item(Kind::Effect, "Dub.nksfx")), Some(fx_wav));
        assert_eq!(prehear_file(&item(Kind::Group, "Kit.mxgrp")), Some(grp_ogg));
        assert_eq!(prehear_file(&item(Kind::Sound, "Kick.mxsnd")), Some(snd_ogg));
        assert!(!can_prehear(&item(Kind::Instrument, "Missing.nksf")));
        assert!(!can_prehear(&item(Kind::Project, "Song.mxprj")));
        let mut app = crate::App::default();
        app.prehear_item(&item(Kind::Instrument, "Missing.nksf"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn toggling_user_keeps_product_when_present_and_resets_when_absent() {
        use deckard_library::Kind;
        use deckard_plugins::nks;
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let ni_path = deckard_library::testing::fixture(d);

        let mut roots = Vec::new();
        for (prod, preset) in [("Massive X", "Factory Lead"), ("Monark", "Factory Bass"), ("Pigments", "Factory Pad")] {
            let root = d.join("Factory").join(prod);
            deckard_library::testing::tagged_file(&root.join(format!("{preset}.mxinst")), preset, &[], &[]);
            roots.push(Root { path: root, factory: true, product: Some(prod.into()) });
        }
        let user_root = d.join("User Content");
        for (prod, preset) in [("Massive X", "User Lead"), ("Omnisphere", "User Arp"), ("PIGMENTS", "User Pad")] {
            let path = user_root.join(prod).join(format!("{preset}.nksf"));
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, nks::fixture(None, 0, prod, b"state")).unwrap();
        }
        roots.push(Root { path: user_root, factory: false, product: None });

        let mut app = crate::App::default();
        app.browser.start(Some(ni_path), d.join("library.db3"), roots);
        // The first query can finish while the scanner is still reading the fixture.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while app.browser.scanning {
            app.browser.poll();
            assert!(std::time::Instant::now() < deadline, "fixture scan did not finish");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(app.browser.scan_status.starts_with("Library refreshed"), "{}", app.browser.scan_status);
        app.browser.wait();

        let item_names = |app: &crate::App| -> Vec<String> { app.browser.results.items.iter().map(|i| i.name.clone()).collect() };

        // 1. Product present in both Factory and User ("Massive X"): kept across USER toggles.
        app.browse(BrowseAct::Kind(Kind::Instrument));
        app.browser.wait();
        app.browse(BrowseAct::Product(Some("Massive X".into())));
        app.browser.wait();
        assert_eq!(item_names(&app), ["Factory Lead"]);
        assert_eq!(app.browser.view().product, Some(0));

        let call = app.browser.from_controller(deckard_lua_host::state::BrowseCall::User(true)).unwrap();
        app.browse(call);
        app.browser.wait();
        assert!(app.browser.query.user);
        assert_eq!(app.browser.query.product.as_deref(), Some("Massive X"));
        assert_eq!(item_names(&app), ["User Lead"]);
        assert_eq!(app.browser.view().product, Some(0));

        app.browse(BrowseAct::User(false));
        app.browser.wait();
        assert!(!app.browser.query.user);
        assert_eq!(app.browser.query.product.as_deref(), Some("Massive X"));
        assert_eq!(item_names(&app), ["Factory Lead"]);

        // 2. Product present in the new view with different casing ("Pigments" <-> "PIGMENTS"): kept.
        app.browse(BrowseAct::Product(Some("Pigments".into())));
        app.browser.wait();
        assert_eq!(item_names(&app), ["Factory Pad"]);
        app.browse(BrowseAct::User(true));
        app.browser.wait();
        assert_eq!(app.browser.query.product.as_deref(), Some("PIGMENTS"));
        assert_eq!(item_names(&app), ["User Pad"]);
        assert_eq!(app.browser.view().product, Some(2));

        // 3. Product absent in the new view ("Omnisphere" only in User, "Monark" only in Factory): reset to None.
        app.browse(BrowseAct::Product(Some("Omnisphere".into())));
        app.browser.wait();
        assert_eq!(item_names(&app), ["User Arp"]);
        app.browse(BrowseAct::User(false));
        app.browser.wait();
        assert_eq!(app.browser.query.product, None);
        assert_eq!(app.browser.view().product, None);
        assert_eq!(item_names(&app), ["Factory Bass", "Factory Lead", "Factory Pad"]);

        app.browse(BrowseAct::Product(Some("Monark".into())));
        app.browser.wait();
        assert_eq!(item_names(&app), ["Factory Bass"]);
        app.browse(BrowseAct::User(true));
        app.browser.wait();
        assert_eq!(app.browser.query.product, None);
        assert_eq!(app.browser.view().product, None);
        assert_eq!(item_names(&app), ["User Arp", "User Lead", "User Pad"]);
    }

    #[test]
    fn prehear_file_resolves_uuid_and_nbpl_previews_for_ensembles() {
        use deckard_library::Kind;
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();

        // 1. Sibling .previews/<file_name>-<uuid>.ogg (Monark / Prism layout)
        let sibling = d.join("Monark/.previews");
        std::fs::create_dir_all(&sibling).unwrap();
        let uuid = "6d63bc67-8fd2-9fb4-786f-75f05c168407";
        let monark_ogg = sibling.join(format!("Monark.ens-{uuid}.ogg"));
        std::fs::write(&monark_ogg, b"test").unwrap();
        let monark = Item {
            kind: Kind::Instrument,
            path: d.join("Monark/Monark.ens"),
            name: "Bass Sting".into(),
            uuid: Some(uuid.into()),
            ..Default::default()
        };
        assert_eq!(prehear_file_with_nbpl(&monark, None), Some(monark_ogg));

        // 2. Central NBPL Samples/<preview_subpath>/.previews/<file_name>-<uuid>.ogg (Kontour / Reaktor Factory layout)
        let nbpl_samples = d.join("Previews/Samples");
        let nbpl_previews = nbpl_samples.join("kontour-upid/Presets/Bass/.previews");
        std::fs::create_dir_all(&nbpl_previews).unwrap();
        let kontour_uuid = "11112222-3333-4444-5555-666677778888";
        let kontour_ogg = nbpl_previews.join(format!("Kontour.ens-{kontour_uuid}.ogg"));
        std::fs::write(&kontour_ogg, b"test").unwrap();
        let kontour = Item {
            kind: Kind::Instrument,
            path: d.join("Kontour/Presets/Bass/Kontour.ens"),
            name: "Sub".into(),
            uuid: Some(kontour_uuid.into()),
            preview_subpath: Some(PathBuf::from("kontour-upid/Presets/Bass")),
            ..Default::default()
        };
        assert_eq!(prehear_file_with_nbpl(&kontour, None), None);
        assert_eq!(prehear_file_with_nbpl(&kontour, Some(&nbpl_samples)), Some(kontour_ogg));
    }
}

#[cfg(test)]
mod locate_tests {
    use super::*;
    use deckard_library::Kind;

    fn browser(dir: &Path) -> Browser {
        let mut b = Browser::default();
        b.start(Some(deckard_library::testing::fixture(dir)), dir.join("library.db3"), Vec::new());
        b.wait();
        b
    }

    #[test]
    fn the_magnifier_looks_for_the_zones_sample_else_the_preset() {
        use deckard_model::{SampleRef, Sampler, Sound, Zone};
        let zone = |path: &str| Zone { sample: SampleRef { path: path.into(), ..SampleRef::default() }, ..Zone::default() };
        let sampler = Sampler { zones: vec![zone("Samples/Drums/Kick Dust.wav"), zone(r"Loops\Snare[90] Dust.wav")], ..Sampler::default() };
        let snd = Sound { name: "Dusty Kit".into(), sampler: Some(sampler), ..Sound::default() };
        assert_eq!(locate_target(&snd, 0), Some((Kind::OneShot, "Kick Dust".into())));
        assert_eq!(locate_target(&snd, 1), Some((Kind::Loop, "Snare[90] Dust".into())));
        assert_eq!(locate_target(&snd, 9), Some((Kind::Loop, "Snare[90] Dust".into())), "past the last: the last");
        // No sample: the sound's preset; nothing to look for: nothing.
        let preset = Sound {
            name: "Dusty Kit".into(),
            instrument: "Sampler".into(),
            sampler: Some(Sampler { zones: vec![zone("")], ..Sampler::default() }),
            ..Sound::default()
        };
        assert_eq!(locate_target(&preset, 0), Some((Kind::Sound, "Dusty Kit".into())));
        assert_eq!(locate_target(&Sound { name: "Sound 2".into(), ..Sound::default() }, 0), None, "an empty sound");
    }

    #[test]
    fn locating_sets_the_items_own_filters_and_focuses_it() {
        let tmp = tempfile::tempdir().unwrap();
        let mut b = browser(tmp.path());
        // Filters that would hide it: the user's favourites, a text, another kind.
        b.set_query(Query { kind: Kind::Sound, user: true, favorites: true, text: "zzz".into(), ..Query::default() });
        b.wait();
        b.locate_item(Kind::Loop, "Snare[90] Dust".into());
        b.wait();
        let q = &b.query;
        assert_eq!((q.kind, q.user, q.favorites, q.text.as_str()), (Kind::Loop, false, false, ""));
        assert_eq!(q.product.as_deref(), Some("Deep Matter"));
        assert_eq!(q.types, ["Drums"]);
        assert!(b.view().attributes[0].0.contains(&"Bass".to_string()));
        assert_eq!(b.selected_item().map(|i| i.name.as_str()), Some("Snare[90] Dust"));
    }

    #[test]
    fn locating_recalls_the_search_that_loaded_it() {
        let tmp = tempfile::tempdir().unwrap();
        let mut b = browser(tmp.path());
        // Found with a text search, among the user's and the factory's loops.
        let found = Query { kind: Kind::Loop, text: "snare".into(), ..Query::default() };
        b.set_query(found.clone());
        b.wait();
        let item = b.results.items.iter().find(|i| i.name == "Snare[90] Dust").cloned().unwrap();
        b.searches.remember(&item, &b.query);
        // Elsewhere since; Quick Browse brings that search back, the item focused.
        b.set_query(Query { kind: Kind::Sound, favorites: true, ..Query::default() });
        b.wait();
        b.locate_item(Kind::Loop, "Snare[90] Dust".into());
        b.wait();
        assert_eq!(b.query, found);
        assert_eq!(b.selected_item().map(|i| i.name.as_str()), Some("Snare[90] Dust"));
        // Kept beside the library's index, for the next time DECKARD starts.
        let again = Searches::load(tmp.path().join("quick_browse.json"));
        assert_eq!(again.recall(Kind::OneShot, "SNARE[90] DUST"), Some(found.clone()), "a sample's, whichever sample kind");
        assert_eq!(again.recall(Kind::Sound, "Snare[90] Dust"), None, "not a preset's");
        // A search that no longer lists it: the item's own filters instead.
        b.searches.remember(&item, &Query { kind: Kind::Loop, text: "zzz".into(), ..Query::default() });
        b.locate_item(Kind::Loop, "Snare[90] Dust".into());
        b.wait();
        assert_eq!((b.query.text.as_str(), b.query.product.as_deref()), ("", Some("Deep Matter")));
        assert_eq!(b.selected_item().map(|i| i.name.as_str()), Some("Snare[90] Dust"));
    }

    #[test]
    fn searches_keep_the_newest() {
        let tmp = tempfile::tempdir().unwrap();
        let mut s = Searches::default();
        let item =
            |n: usize| Item { name: format!("Kick {n}"), path: format!("Kick {n}.wav").into(), kind: Kind::OneShot, ..Item::default() };
        for n in 0..SEARCHES_KEPT + 5 {
            s.remember(&item(n), &Query { text: n.to_string(), ..Query::default() });
        }
        assert_eq!(s.saved.len(), SEARCHES_KEPT);
        assert_eq!(s.recall(Kind::OneShot, "Kick 4"), None);
        assert_eq!(s.recall(Kind::OneShot, "kick 5").map(|q| q.text), Some("5".into()));
        // The same item again: once, with its newest search.
        s.remember(&item(5), &Query { text: "again".into(), ..Query::default() });
        assert_eq!(s.saved.iter().filter(|(n, _)| n == "kick 5").count(), 1);
        assert_eq!(s.recall(Kind::Loop, "Kick 5").map(|q| q.text), Some("again".into()));
        // An unreadable file: none.
        std::fs::write(tmp.path().join("bad.json"), "{").unwrap();
        assert!(Searches::load(tmp.path().join("bad.json")).saved.is_empty());
    }

    #[test]
    fn an_item_not_in_the_library_leaves_its_kind_unfiltered() {
        let tmp = tempfile::tempdir().unwrap();
        let mut b = browser(tmp.path());
        b.set_query(Query { kind: Kind::Loop, favorites: true, text: "Kick".into(), ..Query::default() });
        b.wait();
        b.locate_item(Kind::Loop, "Nowhere".into());
        b.wait();
        assert_eq!((b.query.favorites, b.query.text.as_str(), b.query.types.len()), (false, "", 0));
        assert_eq!(b.results.items.len(), 3);
        assert!(b.locate.is_none());
    }

    #[test]
    fn the_magnifier_looks_for_an_audio_loops_focused_take() {
        use deckard_model::{AudioLoop, SampleRef, Sampler, Sound, Take, Zone};
        let take = |path: &str| Take { sample: SampleRef { path: path.into(), ..SampleRef::default() }, ..Take::default() };
        let snd = Sound {
            name: "OtherSound".into(),
            instrument: "AudioModule".into(),
            audio: Some(AudioLoop {
                takes: vec![take(r"Global Shake Samples\Handrum[125] Stompola 1.wav"), take("Samples/Break Beat.wav")],
                focused: 0,
                ..AudioLoop::default()
            }),
            ..Sound::default()
        };
        assert_eq!(locate_target(&snd, 0), Some((Kind::Loop, "Handrum[125] Stompola 1".into())));
        let mut second = snd.clone();
        second.audio.as_mut().unwrap().focused = 1;
        assert_eq!(locate_target(&second, 0), Some((Kind::Loop, "Break Beat".into())));
        let mut past = snd.clone();
        past.audio.as_mut().unwrap().focused = 9;
        assert_eq!(locate_target(&past, 0), Some((Kind::Loop, "Break Beat".into())), "past the last: the last");
        // Empty takes: falls back to the sound's preset name.
        let empty_audio =
            Sound { name: "OtherSound".into(), instrument: "AudioModule".into(), audio: Some(AudioLoop::default()), ..Sound::default() };
        assert_eq!(locate_target(&empty_audio, 0), Some((Kind::Sound, "OtherSound".into())));
        // A Sampler zone whose filename carries a tempo (without "loop" in the path) is a Loop.
        let sampler = Sound {
            name: "Sound 1".into(),
            instrument: "Sampler".into(),
            sampler: Some(Sampler {
                zones: vec![Zone {
                    sample: SampleRef { path: r"Global Shake Samples\Handrum[125] Stompola 1.wav".into(), ..SampleRef::default() },
                    ..Zone::default()
                }],
                ..Sampler::default()
            }),
            ..Sound::default()
        };
        assert_eq!(locate_target(&sampler, 0), Some((Kind::Loop, "Handrum[125] Stompola 1".into())));
    }

    #[test]
    fn locating_finds_user_loops_and_companion_kinds() {
        let tmp = tempfile::tempdir().unwrap();
        let d = tmp.path();
        let mut b = browser(d);
        let loop_a = d.join("Samples/Handrum[125] Stompola 1.wav");
        let loop_b = d.join("Samples/Metal[100] Bowls 7.wav");
        let untempo = d.join("Samples/Break Beat.wav");
        let user_snd = d.join("Sounds/OtherSound.mxsnd");
        for p in [&loop_a, &loop_b, &untempo, &user_snd] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"").unwrap();
            b.add_saved(p);
        }
        b.wait();
        b.locate_item(Kind::Loop, "Handrum[125] Stompola 1".into());
        b.wait();
        assert_eq!((b.query.kind, b.query.user), (Kind::Loop, true));
        assert_eq!(b.selected_item().map(|i| i.name.as_str()), Some("Handrum[125] Stompola 1"));
        // An Audio loop whose filename has no tempo (indexed as OneShot) is still found.
        b.locate_item(Kind::Loop, "Break Beat".into());
        b.wait();
        assert_eq!((b.query.kind, b.query.user), (Kind::OneShot, true));
        assert_eq!(b.selected_item().map(|i| i.name.as_str()), Some("Break Beat"));
    }
}
