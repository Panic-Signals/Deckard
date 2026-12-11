//! The browser (docs/superpowers/specs/2026-10-22-browser-design.md): its state, and
//! the library it shows, kept on a thread of its own so the window never waits on a
//! query (NI's index holds tens of thousands of items). The newest query wins; results
//! of older ones are dropped.

use deckard_library::user::Root;
use deckard_library::{Item, Library, Query, Results};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, mpsc};

/// The browser's tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Library,
    Files,
}

enum Job {
    Query(u64, Query),
    Favorite(String, bool),
    Saved(PathBuf),
    Scan(Vec<Root>),
    Forget(PathBuf),
    /// Find an item, then ask for the list it's in (see [`locate`]).
    Locate(u64, Query, Find),
}

/// What Quick Browse looks for: an item's name (or file name without its extension), and
/// the search that found it when it was loaded, if that's known.
#[derive(Clone, Debug)]
struct Find {
    name: String,
    recalled: Option<Query>,
}

/// A query's answer: its number, the results, why NI's index isn't there, when
/// `query.product` wasn't in the new view's products (or matched with different casing)
/// the reconciled product choice, and, for a locate, the query it settled on with that
/// kind's top-level types.
type Answer = (u64, Results, Option<String>, Option<Option<String>>, Option<(Query, Vec<String>)>);

pub struct Browser {
    pub open: bool,
    pub tab: Tab,
    pub query: Query,
    pub results: Results,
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
    /// The top-level types and the chosen type's sub-types, as last listed (the
    /// controller's Type and Sub-type lists stay while one is chosen).
    top_types: Vec<String>,
    sub_types: Vec<String>,
    /// The FILES tab's folder, what's in it, and the file chosen.
    pub files_dir: PathBuf,
    pub files: Vec<Entry>,
    pub file_selected: Option<PathBuf>,
    worker: Option<(mpsc::Sender<Job>, mpsc::Receiver<Answer>)>,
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
            results: Results::default(),
            selected: None,
            locate: None,
            searches: Searches::default(),
            prehear_auto: true,
            prehear_gain: 0.8,
            routing: true,
            patterns: true,
            error: None,
            top_types: Vec::new(),
            sub_types: Vec::new(),
            files_dir: music_dir(),
            files: Vec::new(),
            file_selected: None,
            worker: None,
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
    /// Start the library: NI's index at `ni` (read-only), DECKARD's at `own`, the
    /// folders `roots` scanned into it; then the current query.
    pub fn start(&mut self, ni: Option<PathBuf>, own: PathBuf, roots: Vec<Root>) {
        self.searches = Searches::load(own.with_file_name("quick_browse.json"));
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, answers) = mpsc::channel::<Answer>();
        std::thread::Builder::new()
            .name("library".into())
            .spawn(move || {
                let mut lib = match Library::new(ni, &own) {
                    Ok(mut l) => {
                        l.set_reader(nks_item);
                        l
                    }
                    Err(e) => {
                        // Answer every query with the error.
                        while let Ok(job) = rx.recv() {
                            if let Job::Query(n, _) | Job::Locate(n, ..) = job
                                && tx.send((n, Results::default(), Some(e.clone()), None, None)).is_err()
                            {
                                return;
                            }
                        }
                        return;
                    }
                };
                let reply = |lib: &mut Library, n: u64, mut q: Query, find: Option<&Find>| -> bool {
                    if let Some(find) = find {
                        let (q, top, r) = locate(lib, &q, find);
                        return tx.send((n, r, lib.ni_error.clone(), None, Some((q, top)))).is_ok();
                    }
                    let mut r = lib.query(&q);
                    let product = if let Some(want) = &q.product
                        && !r.products.contains(want)
                    {
                        let next = r.products.iter().find(|p| p.eq_ignore_ascii_case(want)).cloned();
                        if next.is_none() {
                            q.bank.clear();
                        }
                        q.product = next.clone();
                        r = lib.query(&q);
                        Some(next)
                    } else {
                        None
                    };
                    tx.send((n, r, lib.ni_error.clone(), product, None)).is_ok()
                };
                // The last query answered. A folder walk that arrives on its own runs
                // after it, then this query runs again so the new files show up.
                let mut last: Option<(u64, Query, Option<Find>)> = None;
                while let Ok(mut job) = rx.recv() {
                    loop {
                        let (current, first, later) = split_query(job, &rx);
                        let query = match current {
                            Job::Query(n, ref q) => Some((n, q.clone(), None)),
                            Job::Locate(n, ref q, ref find) => Some((n, q.clone(), Some(find.clone()))),
                            _ => None,
                        };
                        if let Some((n, q, name)) = query {
                            for other in first {
                                run(&mut lib, other);
                            }
                            last = Some((n, q.clone(), name.clone()));
                            if !reply(&mut lib, n, q, name.as_ref()) {
                                return;
                            }
                            let again = !later.is_empty();
                            for other in later {
                                run(&mut lib, other);
                            }
                            if again {
                                match rx.try_recv() {
                                    Ok(next) => {
                                        job = next;
                                        continue;
                                    }
                                    Err(_) => {
                                        if let Some((n, q, name)) = last.clone()
                                            && !reply(&mut lib, n, q, name.as_ref())
                                        {
                                            return;
                                        }
                                    }
                                }
                            }
                        } else {
                            let scanned = matches!(current, Job::Scan(_));
                            run(&mut lib, current);
                            if scanned {
                                match rx.try_recv() {
                                    Ok(next) => {
                                        job = next;
                                        continue;
                                    }
                                    Err(_) => {
                                        if let Some((n, q, name)) = last.clone()
                                            && !reply(&mut lib, n, q, name.as_ref())
                                        {
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        break;
                    }
                }
            })
            .expect("a thread for the library");
        self.worker = Some((jobs, answers));
        // The index DECKARD already has, including NI's, answers before the folder
        // walk. That walk is Maschine's user folders and any library folders, and it
        // is what used to hold the installed expansions off the screen.
        self.refresh();
        self.send(Job::Scan(roots));
    }

    pub fn started(&self) -> bool {
        self.worker.is_some()
    }

    fn send(&mut self, job: Job) {
        if let Some((jobs, _)) = &self.worker {
            let _ = jobs.send(job);
        }
    }

    /// Ask for `q` (the results come in through [`Browser::poll`]).
    pub fn set_query(&mut self, q: Query) {
        self.query = q;
        self.refresh();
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

    /// Scan `roots` again (Maschine's user folders, library folders).
    pub fn rescan(&mut self, roots: Vec<Root>) {
        self.send(Job::Scan(roots));
        self.refresh();
    }

    /// Drop what's listed from under `dir` (a library folder taken out).
    pub fn forget(&mut self, dir: &Path) {
        self.send(Job::Forget(dir.to_path_buf()));
    }

    /// Take up results that came in; true when they changed.
    pub fn poll(&mut self) -> bool {
        let Some((_, answers)) = &self.worker else { return false };
        let mut newest = None;
        while let Ok(a) = answers.try_recv() {
            if a.0 == self.asked {
                newest = Some(a);
            }
        }
        let Some((n, results, error, product, located)) = newest else { return false };
        self.rev += 1;
        if let Some(product) = product {
            if product.is_none() {
                self.query.bank.clear();
            }
            self.query.product = product;
        }
        if let Some((q, top)) = located {
            self.query = q;
            self.top_types = top;
        }
        // An old filter's results can omit the selected preset and send focus
        // back to the first row. Only the current query may replace the list.
        self.shown = n;
        let keep = self.selected.and_then(|i| self.results.items.get(i)).map(|i| (i.path.clone(), i.uuid.clone()));
        match self.query.types.len() {
            0 => self.top_types = results.types.iter().map(|t| t.0.clone()).collect(),
            1 => self.sub_types = results.types.iter().map(|t| t.0.clone()).collect(),
            _ => {}
        }
        self.results = results;
        self.selected = keep.and_then(|(p, u)| self.results.items.iter().position(|i| i.path == p && i.uuid == u));
        self.error = error;
        self.resolve_locate();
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
        self.locate = Some(name.clone());
        let recalled = self.searches.recall(kind, &name);
        self.send(Job::Locate(self.asked, base, Find { name, recalled }));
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
        self.rev += 1;
    }

    /// Whether results are still to come.
    pub fn waiting(&self) -> bool {
        self.worker.is_some() && self.shown < self.asked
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
        let pick = |list: &[String], chosen: Option<&String>| chosen.and_then(|c| list.iter().position(|x| x == c));
        let subs = if q.types.is_empty() { Vec::new() } else { self.sub_types.clone() };
        let characters: Vec<String> = self.results.characters.iter().map(|c| c.0.clone()).collect();
        deckard_lua_host::state::BrowserView {
            kind: Kind::ALL.iter().position(|k| *k == q.kind).unwrap_or(0),
            user: q.user,
            product: q.product.as_ref().and_then(|p| self.results.products.iter().position(|x| x == p)),
            products: self.results.products.clone(),
            attributes: [
                (self.top_types.clone(), pick(&self.top_types, q.types.first())),
                (subs.clone(), pick(&subs, q.types.get(1))),
                (characters.clone(), pick(&characters, q.characters.first())),
            ],
            results: self.results.items.iter().map(|i| (i.name.clone(), i.favorite)).collect(),
            focus: self.selected.unwrap_or(0),
            busy: self.waiting(),
            favorites: q.favorites,
            routing: self.routing,
            patterns: self.patterns,
        }
    }

    /// What the controller's BROWSE asked for, as the panel would ask it.
    pub fn from_controller(&self, call: deckard_lua_host::state::BrowseCall) -> Option<BrowseAct> {
        use deckard_lua_host::state::BrowseCall as C;
        let q = &self.query;
        let focus = self.selected.unwrap_or(0);
        Some(match call {
            C::Kind(k) => BrowseAct::Kind(*deckard_library::Kind::ALL.get(k)?),
            C::User(u) => BrowseAct::User(u),
            C::Product(p) => BrowseAct::Product(p.and_then(|p| self.results.products.get(p).cloned())),
            C::Attribute(0, i) => BrowseAct::Types(i.and_then(|i| self.top_types.get(i).cloned()).into_iter().collect()),
            C::Attribute(1, i) => {
                let mut t: Vec<String> = q.types.first().cloned().into_iter().collect();
                t.extend(i.and_then(|i| self.sub_types.get(i).cloned()));
                BrowseAct::Types(t)
            }
            C::Attribute(_, i) => {
                BrowseAct::Characters(i.and_then(|i| self.results.characters.get(i).map(|c| c.0.clone())).into_iter().collect())
            }
            C::Focus(by) => BrowseAct::Focus(match self.selected {
                Some(i) => (i as i64 + by).max(0) as usize,
                None => {
                    if by >= 0 {
                        (by - 1).max(0) as usize
                    } else {
                        0
                    }
                }
            }),
            C::Load => BrowseAct::Load(focus, None),
            C::ToggleFavorites => BrowseAct::Favorites(!q.favorites),
            C::Prehear => BrowseAct::Prehear(focus),
            C::Routing(on) => BrowseAct::Routing(on),
            C::Patterns(on) => BrowseAct::Patterns(on),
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
    while matches!(job, Job::Query(..) | Job::Locate(..)) {
        match rx.try_recv() {
            Ok(next @ (Job::Query(..) | Job::Locate(..))) => job = next,
            Ok(scan @ Job::Scan(_)) => later.push(scan),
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
    saved: Vec<(String, Query)>,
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
            .filter_map(|e| Some((e.get("name")?.as_str()?.to_string(), query_from_json(e.get("query")?)?)))
            .collect();
        Searches { file: Some(file), saved }
    }

    /// `item` was loaded from what `query` listed.
    pub fn remember(&mut self, item: &Item, query: &Query) {
        let stem = item.path.file_stem().map(|s| s.to_string_lossy().to_lowercase());
        let names = [Some(item.name.to_lowercase()), stem.filter(|s| !s.eq_ignore_ascii_case(&item.name))];
        for name in names.into_iter().flatten().filter(|n| !n.is_empty()) {
            self.saved.retain(|(n, _)| *n != name);
            self.saved.push((name, query.clone()));
        }
        let over = self.saved.len().saturating_sub(SEARCHES_KEPT);
        self.saved.drain(..over);
        self.save();
    }

    /// The search that loaded `name`, a sample's (`kind` a loop or a one-shot) or a
    /// preset's, the newest.
    pub fn recall(&self, kind: deckard_library::Kind, name: &str) -> Option<Query> {
        use deckard_library::Kind;
        let sample = |k: Kind| matches!(k, Kind::Loop | Kind::OneShot);
        let name = name.to_lowercase();
        self.saved.iter().rev().find(|(n, q)| *n == name && sample(q.kind) == sample(kind)).map(|(_, q)| q.clone())
    }

    fn save(&self) {
        let Some(file) = &self.file else { return };
        let all: Vec<serde_json::Value> =
            self.saved.iter().map(|(n, q)| serde_json::json!({ "name": n, "query": query_to_json(q) })).collect();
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

/// The query that shows `find`'s item, its kind's top-level types, and its results: the
/// recalled search when it still lists the item; else its kind (`base.kind`, or its
/// companion kind: Loop/OneShot, Sound/Instrument) with the item's own user or factory
/// side, product and top-level type, the item looked for whatever `base` filters, in the
/// user's content and the factory's.
fn locate(lib: &mut Library, base: &Query, find: &Find) -> (Query, Vec<String>, Results) {
    use deckard_library::Kind;
    let name = find.name.as_str();
    let wanted = name.to_lowercase();
    let is = |i: &Item| i.name.to_lowercase() == wanted || i.path.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == wanted);
    if let Some(q) = &find.recalled {
        let r = lib.query(q);
        if r.items.iter().any(|i| is(i)) {
            let top = if q.types.is_empty() { r.types.clone() } else { lib.query(&Query { types: Vec::new(), ..q.clone() }).types };
            return (q.clone(), top.into_iter().map(|t| t.0).collect(), r);
        }
    }
    let alt = match base.kind {
        Kind::Loop => Some(Kind::OneShot),
        Kind::OneShot => Some(Kind::Loop),
        Kind::Sound => Some(Kind::Instrument),
        Kind::Instrument => Some(Kind::Sound),
        _ => None,
    };
    let found = std::iter::once(base.kind).chain(alt).find_map(|kind| {
        [base.user, !base.user].into_iter().find_map(|user| {
            let q = Query { kind, user, text: name.to_string(), ..Query::default() };
            lib.query(&q).items.into_iter().find(|i| is(i))
        })
    });
    let mut q = Query { kind: base.kind, user: base.user, ..Query::default() };
    if let Some(item) = &found {
        q.kind = item.kind;
        q.user = item.user;
        q.product = item.product.clone();
    }
    let all = lib.query(&q);
    let top: Vec<String> = all.types.iter().map(|t| t.0.clone()).collect();
    let Some(ty) = found.as_ref().and_then(|i| i.types.first()).and_then(|levels| levels.first()).filter(|t| top.contains(t)) else {
        return (q, top, all);
    };
    q.types = vec![ty.clone()];
    let r = lib.query(&q);
    (q, top, r)
}

fn run(lib: &mut Library, job: Job) {
    match job {
        Job::Favorite(key, on) => lib.set_favorite_key(&key, on),
        Job::Saved(p) => lib.add_saved(&p),
        Job::Scan(roots) => {
            let _ = lib.scan(&roots);
        }
        Job::Forget(dir) => lib.forget(&dir),
        Job::Query(..) | Job::Locate(..) => {}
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
    Product(Option<String>),
    /// The chosen type's levels.
    Types(Vec<String>),
    /// The characters chosen (all of them).
    Characters(Vec<String>),
    /// Focus result `.0`, without prehearing it (the controller moves it).
    Focus(usize),
    /// A character chosen (true) or not.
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
    prehear_file_with_nbpl(item, nbpl_samples_dir())
}

pub(crate) fn prehear_file_with_nbpl(item: &Item, nbpl_samples: Option<&Path>) -> Option<PathBuf> {
    use deckard_library::Kind;
    match item.kind {
        Kind::Loop | Kind::OneShot => Some(item.path.clone()),
        Kind::Sound | Kind::Group | Kind::Instrument | Kind::Effect => {
            let name = item.path.file_name()?.to_string_lossy();
            let stem = item.path.file_stem().map(|s| s.to_string_lossy());
            let uuid = item.uuid.as_deref();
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

fn nbpl_samples_dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(find_nbpl_samples_dir).as_deref()
}

#[cfg(windows)]
fn find_nbpl_samples_dir() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() };
    let val = wide("ContentDir");
    for subkey in [
        "SOFTWARE\\Native Instruments\\Native Browser Preview Library",
        "SOFTWARE\\WOW6432Node\\Native Instruments\\Native Browser Preview Library",
    ] {
        let subkey_w = wide(subkey);
        let mut buf = [0u16; 4096];
        let mut size = (buf.len() * 2) as u32;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                subkey_w.as_ptr(),
                val.as_ptr(),
                RRF_RT_REG_SZ,
                std::ptr::null_mut(),
                buf.as_mut_ptr().cast(),
                &mut size,
            )
        };
        if rc == 0 {
            let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            if len > 0 {
                let samples = PathBuf::from(String::from_utf16_lossy(&buf[..len])).join("Samples");
                if samples.is_dir() {
                    return Some(samples);
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn find_nbpl_samples_dir() -> Option<PathBuf> {
    None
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
fn nks_item(path: &Path) -> Option<Item> {
    use deckard_plugins::nks;
    let p = nks::parse(&std::fs::read(path).ok()?).ok()?;
    let fx = p.info.device_type == "FX" || path.extension().is_some_and(|e| e.eq_ignore_ascii_case("nksfx"));
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    Some(Item {
        vendor: if p.info.vendor.is_empty() { p.vendor.unwrap_or_default() } else { p.info.vendor },
        kind: if fx { deckard_library::Kind::Effect } else { deckard_library::Kind::Instrument },
        user: true,
        name: if p.info.name.is_empty() { stem } else { p.info.name },
        path: path.to_path_buf(),
        product: p.name,
        bank: p.info.bankchain.into_iter().filter(|b| !b.is_empty()).collect(),
        types: p.info.types,
        characters: p.info.characters,
        author: p.info.author,
        ..Item::default()
    })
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
    /// A file saved (or a favourite set) just before a query is in that query's answer:
    /// only the folder walk waits until after it.
    #[test]
    fn a_save_queued_before_a_query_runs_before_its_answer() {
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Query(1, Query::default())).unwrap();
        tx.send(Job::Scan(Vec::new())).unwrap();
        tx.send(Job::Saved("Hit.wav".into())).unwrap();
        tx.send(Job::Favorite("k".into(), true)).unwrap();
        tx.send(Job::Query(2, Query::default())).unwrap();
        let (job, first, later) = split_query(rx.recv().unwrap(), &rx);
        assert!(matches!(job, Job::Query(2, _)), "the newest query");
        assert!(matches!(first.as_slice(), [Job::Saved(_), Job::Favorite(..)]), "run before the answer, in order");
        assert!(matches!(later.as_slice(), [Job::Scan(_)]), "the walk waits");
    }

    #[test]
    fn a_query_is_answered_before_a_scan_queued_behind_it() {
        let (tx, rx) = mpsc::channel();
        tx.send(Job::Query(1, Query::default())).unwrap();
        tx.send(Job::Scan(Vec::new())).unwrap();
        tx.send(Job::Query(2, Query { text: "snare".into(), ..Query::default() })).unwrap();
        let (job, first, later) = split_query(rx.recv().unwrap(), &rx);
        match job {
            Job::Query(2, q) => assert_eq!(q.text, "snare"),
            _ => panic!("the newest query"),
        }
        assert!(first.is_empty());
        assert!(matches!(later.as_slice(), [Job::Scan(_)]));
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
            worker: Some((jobs, received)),
            asked: 2,
            selected: Some(1),
            results: Results { items: items.clone(), ..Default::default() },
            ..Default::default()
        };
        answers.send((1, Results { items: vec![items[0].clone()], ..Default::default() }, None, None, None)).unwrap();
        assert!(!browser.poll());
        assert_eq!(browser.selected_item().unwrap().name, "Second");
        assert!(browser.waiting());
        answers.send((2, Results { items, ..Default::default() }, None, None, None)).unwrap();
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
        let mut browser = Browser { worker: Some((jobs, received)), asked: 2, ..Default::default() };
        let current =
            Item { path: "current.nksf".into(), name: "Current".into(), kind: deckard_library::Kind::Instrument, ..Default::default() };
        answers.send((2, Results { items: vec![current], ..Default::default() }, None, None, None)).unwrap();
        answers.send((1, Results::default(), Some("old failure".into()), None, None)).unwrap();
        assert!(browser.poll());
        assert_eq!(browser.results.items[0].name, "Current");
        assert!(browser.error.is_none());
        assert!(!browser.waiting());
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
        assert!(b.top_types.contains(&"Bass".to_string()), "{:?}", b.top_types);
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
