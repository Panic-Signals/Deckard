//! The user's controller scripts as files: which there are, switching one off and on,
//! starting one from DECKARD's own, bringing one in, and where an error points.
//!
//! The folder is `<settings>/controller` (docs/controller-api.md): a file there replaces
//! DECKARD's script at the same path, and `defaults/` holds copies of DECKARD's own. A
//! script switched off is the same file with `.off` after its name, which DECKARD doesn't
//! load: its own script is back until the file is switched on again.

use std::path::{Path, PathBuf};

/// The end of a script's name while it is switched off.
const OFF: &str = ".off";
/// The folder of DECKARD's own scripts inside the user's.
const DEFAULTS: &str = "defaults";

/// One of the user's scripts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Script {
    /// Its place in the folder, `/` between parts, as when switched on (`pages/control.lua`).
    pub rel: String,
    pub enabled: bool,
    /// DECKARD has a script of its own at this place: this one stands in for it.
    pub replaces: bool,
}

fn rel_of(dir: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(dir).ok()?;
    Some(rel.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/"))
}

fn lua_files(dir: &Path, at: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(at) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            if !(at == dir && e.file_name() == DEFAULTS) {
                lua_files(dir, &path, out);
            }
        } else {
            out.push(path);
        }
    }
}

/// The user's scripts in `dir`, by place: switched on (`.lua`) or off (`.lua.off`).
pub fn list(dir: &Path) -> Vec<Script> {
    let mut files = Vec::new();
    lua_files(dir, dir, &mut files);
    let mut out: Vec<Script> = files
        .iter()
        .filter_map(|p| {
            let rel = rel_of(dir, p)?;
            let (rel, enabled) = match rel.strip_suffix(OFF) {
                Some(on) => (on.to_string(), false),
                None => (rel, true),
            };
            rel.ends_with(".lua").then(|| Script { replaces: dir.join(DEFAULTS).join(&rel).is_file(), rel, enabled })
        })
        .collect();
    out.sort_by(|a, b| a.rel.cmp(&b.rel));
    // (Both there, on and off: the one that is on is the script.)
    out.dedup_by(|b, a| a.rel == b.rel);
    out
}

/// Where a script's file is.
pub fn file(dir: &Path, rel: &str, enabled: bool) -> PathBuf {
    dir.join(if enabled { rel.to_string() } else { format!("{rel}{OFF}") })
}

/// Switch a script on or off: its file is renamed, nothing is deleted.
pub fn set_enabled(dir: &Path, rel: &str, on: bool) -> std::io::Result<()> {
    let (from, to) = (file(dir, rel, !on), file(dir, rel, on));
    if to.exists() {
        return Err(std::io::Error::other(format!("{} is already there", to.display())));
    }
    std::fs::rename(from, to)
}

/// DECKARD's own scripts the user has no copy of yet, by place.
pub fn defaults(dir: &Path) -> Vec<String> {
    let root = dir.join(DEFAULTS);
    let mut files = Vec::new();
    lua_files(&root, &root, &mut files);
    let mut out: Vec<String> = files
        .iter()
        .filter_map(|p| rel_of(&root, p))
        .filter(|rel| rel.ends_with(".lua") && !file(dir, rel, true).exists() && !file(dir, rel, false).exists())
        .collect();
    out.sort();
    out
}

/// Start a script from DECKARD's own at `rel`: a copy in the user's folder, to edit.
pub fn copy_default(dir: &Path, rel: &str) -> std::io::Result<()> {
    let to = file(dir, rel, true);
    if to.exists() || file(dir, rel, false).exists() {
        return Err(std::io::Error::other(format!("{rel} is already yours")));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(dir.join(DEFAULTS).join(rel), to).map(|_| ())
}

/// The folders a script can be brought into, and what each is for.
pub const FOLDERS: &[(&str, &str)] = &[
    ("pages", "a page: what a button's page shows and does"),
    ("lib", "helpers the pages require"),
    ("themes", "a theme: colours for the screens, pads and groups"),
    ("devices/mk3", "for the MK3 only"),
    ("", "the top: global.lua, always on"),
];

/// Bring `from` (a `.lua` file) into `folder` of the user's scripts, under its own name.
/// A script already there is never written over.
pub fn import(dir: &Path, folder: &str, from: &Path) -> std::io::Result<String> {
    let name = from.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|n| n.ends_with(".lua"));
    let name = name.ok_or_else(|| std::io::Error::other("not a .lua file"))?;
    let rel = if folder.is_empty() { name } else { format!("{folder}/{name}") };
    let to = file(dir, &rel, true);
    if to.exists() || file(dir, &rel, false).exists() {
        return Err(std::io::Error::other(format!("{rel} is already there")));
    }
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(from, to)?;
    Ok(rel)
}

/// The file and line a script error names (`…/pages/control.lua:12: attempt to…`).
pub fn error_place(error: &str) -> Option<(&str, usize)> {
    let mut from = 0;
    while let Some(at) = error[from..].find(".lua:") {
        let end = from + at + 4;
        let digits: String = error[end + 1..].chars().take_while(char::is_ascii_digit).collect();
        if let Ok(line) = digits.parse::<usize>() {
            let start = error[..end].rfind(|c: char| c.is_whitespace() || c == '"' || c == '@').map_or(0, |i| i + 1);
            return Some((&error[start..end], line));
        }
        from = end + 1;
    }
    None
}

/// The line of script `rel` (in folder `dir`) an error is on, when it is in that script.
/// (A message cuts a path with a space in it short, so the path is matched from its end.)
pub fn error_line_in(error: &str, dir: &Path, rel: &str) -> Option<usize> {
    let (path, line) = error_place(error)?;
    let path = path.replace('\\', "/");
    let full = format!("{}/{rel}", dir.display().to_string().replace('\\', "/"));
    (path.ends_with(rel) && full.ends_with(&path)).then_some(line)
}
