//! The user's script folders, listed off the UI thread. Each controller checks twice a
//! second whether its scripts were edited; listing the folder there took ~4.5 ms a time
//! on a busy disk (trace 2026-12-08, MK3 and JAM each), a hitch on every check. One thread
//! lists every folder a controller asked about in the last few seconds, twice a second,
//! and a check compares that listing: no file system work on the UI thread, and the MK3,
//! the JAM and the MIDI devices sharing a folder share one listing.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::sources::{Stamp, list_lua};

/// How often the folders are listed.
const EVERY: Duration = Duration::from_millis(500);
/// A folder nobody asked about for this long isn't listed any more.
const FORGET: Duration = Duration::from_secs(10);

struct Folder {
    listing: Option<Arc<Vec<Stamp>>>,
    asked: Instant,
}

fn folders() -> &'static Mutex<HashMap<PathBuf, Folder>> {
    static FOLDERS: OnceLock<Mutex<HashMap<PathBuf, Folder>>> = OnceLock::new();
    FOLDERS.get_or_init(|| {
        let _ = std::thread::Builder::new().name("deckard-script-watch".into()).spawn(watch);
        Mutex::new(HashMap::new())
    })
}

/// `dir`'s `.lua` files (as [`list_lua`] gives them) when the watcher last listed it, at
/// most [`EVERY`] old; `None` until it has. Asking keeps `dir` listed.
pub(crate) fn latest(dir: &Path) -> Option<Arc<Vec<Stamp>>> {
    let mut f = folders().lock().unwrap_or_else(|e| e.into_inner());
    let e = f.entry(dir.to_path_buf()).or_insert_with(|| Folder { listing: None, asked: Instant::now() });
    e.asked = Instant::now();
    e.listing.clone()
}

fn watch() {
    loop {
        let dirs: Vec<PathBuf> = {
            let mut f = folders().lock().unwrap_or_else(|e| e.into_inner());
            f.retain(|_, e| e.asked.elapsed() < FORGET);
            f.keys().cloned().collect()
        };
        for dir in dirs {
            let listing = Arc::new(list_lua(&dir));
            if let Some(e) = folders().lock().unwrap_or_else(|e| e.into_inner()).get_mut(&dir) {
                e.listing = Some(listing);
            }
        }
        std::thread::sleep(EVERY);
    }
}
