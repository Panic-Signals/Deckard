//! The Windows backend's plain logic: what an executable is called, which Windows
//! builds have process loopback, and which processes start an app's process tree.
//! Nothing here calls Windows, so it is built (and tested) on every OS.

use crate::AppId;
use std::collections::HashMap;

/// Process loopback arrived in Windows 10 2004 (build 19041).
pub const FIRST_BUILD: u32 = 19041;

pub fn is_supported(build: u32) -> bool {
    build >= FIRST_BUILD
}

/// The executable's file name without its extension, as on disk:
/// `C:\Program Files\Spotify\Spotify.exe` → `Spotify`.
pub fn exe_stem(path: &str) -> &str {
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path);
    match file.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => file,
    }
}

/// An app's identity on Windows: its executable's stem, lowercased.
pub fn app_id_of(path: &str) -> AppId {
    AppId(exe_stem(path).to_lowercase())
}

/// The name to show: the executable's file description, else its stem as on disk.
pub fn display_name(description: Option<&str>, path: &str) -> String {
    match description.map(str::trim) {
        Some(d) if !d.is_empty() => d.to_string(),
        _ => exe_stem(path).to_string(),
    }
}

/// A running process, as a process snapshot gives it.
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub id: AppId,
}

/// The processes of `id` whose parent is not of `id` too: each starts a tree, and one
/// process loopback client that includes the tree hears all of it.
pub fn roots(procs: &[Process], id: &AppId) -> Vec<u32> {
    let by_pid: HashMap<u32, &AppId> = procs.iter().map(|p| (p.pid, &p.id)).collect();
    let mut out: Vec<u32> = procs
        .iter()
        .filter(|p| &p.id == id && (p.parent == p.pid || by_pid.get(&p.parent).is_none_or(|parent| *parent != id)))
        .map(|p| p.pid)
        .collect();
    out.sort_unstable();
    out
}
