//! The user's script folders, watched off the UI thread. Each controller checks twice a
//! second whether its scripts were edited; listing the folder there took ~4.5 ms a time
//! on a busy disk (trace 2026-12-08, MK3 and JAM each), a hitch on every check. Now the
//! system tells one thread when a file in a folder a controller asked about changes, and
//! the thread lists that folder again once the edit has settled; a check compares that
//! listing. Nothing is listed while nobody edits a script, and the MK3, the JAM and the
//! MIDI devices sharing a folder share one listing. A folder that can't be watched (not
//! made yet, or a share that sends no notices) is listed every [`POLL`] instead.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::sources::{Stamp, list_lua};

/// How long after the first notice of a change a folder is listed: an editor saves in
/// steps (a temporary file written, then renamed over the script).
const SETTLE: Duration = Duration::from_millis(100);
/// How often a folder that isn't watched is listed.
const POLL: Duration = Duration::from_secs(2);
/// A folder nobody asked about for this long isn't watched any more.
const FORGET: Duration = Duration::from_secs(10);

struct Folder {
    listing: Option<Arc<Vec<Stamp>>>,
    asked: Instant,
    /// `None` until the folder is watched, and again once it's gone.
    watcher: Option<RecommendedWatcher>,
    /// When the system first told of a change not listed yet.
    changed: Option<Instant>,
    listed: Option<Instant>,
}

struct Shared {
    folders: Mutex<HashMap<PathBuf, Folder>>,
    /// Wakes the watcher thread: a folder asked about, or a change told of.
    wake: Sender<()>,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let (wake, woken) = channel();
        let _ = std::thread::Builder::new().name("deckard-script-watch".into()).spawn(move || run(woken));
        Shared { folders: Mutex::new(HashMap::new()), wake }
    })
}

fn folders() -> MutexGuard<'static, HashMap<PathBuf, Folder>> {
    shared().folders.lock().unwrap_or_else(|e| e.into_inner())
}

/// `dir`'s `.lua` files (as [`list_lua`] gives them) when the watcher last listed it: a
/// new listing (a new `Arc`) once it changed; `None` until it's first listed. Asking
/// keeps `dir` watched.
pub(crate) fn latest(dir: &Path) -> Option<Arc<Vec<Stamp>>> {
    let mut f = folders();
    if let Some(e) = f.get_mut(dir) {
        e.asked = Instant::now();
        return e.listing.clone();
    }
    let folder = Folder { listing: None, asked: Instant::now(), watcher: None, changed: None, listed: None };
    f.insert(dir.to_path_buf(), folder);
    let _ = shared().wake.send(());
    None
}

fn run(woken: Receiver<()>) {
    let mut wait = Duration::ZERO;
    loop {
        let _ = woken.recv_timeout(wait);
        let now = Instant::now();
        let (todo, forgotten) = {
            let mut f = folders();
            let gone: Vec<PathBuf> = f.iter().filter(|(_, e)| e.asked.elapsed() >= FORGET).map(|(d, _)| d.clone()).collect();
            let forgotten: Vec<Folder> = gone.iter().filter_map(|d| f.remove(d)).collect();
            let todo: Vec<(PathBuf, bool)> = f
                .iter_mut()
                .filter(|(_, e)| {
                    e.listing.is_none()
                        || e.changed.is_some_and(|t| now - t >= SETTLE)
                        || (e.watcher.is_none() && e.listed.is_none_or(|t| now - t >= POLL))
                })
                .map(|(d, e)| {
                    e.changed = None;
                    (d.clone(), e.watcher.is_none())
                })
                .collect();
            (todo, forgotten)
        };
        // (A watcher is dropped with the lock free: its thread may be waiting on it.)
        drop(forgotten);
        for (dir, unwatched) in todo {
            // Watched before it's listed, so an edit in between isn't missed.
            let watcher = if unwatched { watch(&dir) } else { None };
            let listing = Arc::new(list_lua(&dir));
            let there = dir.is_dir();
            let mut f = folders();
            let Some(e) = f.get_mut(&dir) else { continue };
            if e.listing.as_deref() != Some(&*listing) {
                e.listing = Some(listing);
            }
            e.listed = Some(now);
            // A folder taken away stops its watcher: it's watched again once it's back.
            let old = if there {
                if watcher.is_some() { std::mem::replace(&mut e.watcher, watcher) } else { None }
            } else {
                e.watcher.take().or(watcher)
            };
            drop(f);
            drop(old);
        }
        let f = folders();
        wait = if f.values().any(|e| e.changed.is_some()) {
            SETTLE
        } else if f.values().any(|e| e.watcher.is_none()) {
            POLL
        } else {
            FORGET
        };
    }
}

/// A watcher telling of every change under `dir`; `None` if it can't be watched.
fn watch(dir: &Path) -> Option<RecommendedWatcher> {
    let at = dir.to_path_buf();
    let mut w = notify::recommended_watcher(move |e: notify::Result<notify::Event>| {
        // (Reads, and files that aren't scripts, change nothing; an error, such as missed
        // notices, lists the folder again.)
        let script = |p: &PathBuf| p.extension().is_none_or(|x| x.eq_ignore_ascii_case("lua"));
        if matches!(&e, Ok(e) if matches!(e.kind, EventKind::Access(_)) || !(e.paths.is_empty() || e.paths.iter().any(script))) {
            return;
        }
        if let Some(f) = folders().get_mut(&at) {
            f.changed.get_or_insert_with(Instant::now);
        }
        let _ = shared().wake.send(());
    })
    .ok()?;
    w.watch(dir, RecursiveMode::Recursive).ok()?;
    Some(w)
}
