//! A sound's audio regions ([`deckard_model::region`]): a DECKARD-only text field on the
//! sound's object, so copying, pasting, moving and undo carry them, saved in the DECKARD
//! block. A region's file is stored relative to the project's folder when it's inside it
//! ([`stored_path`]), so Save As elsewhere copies those files along.

use super::{Document, Op, Target};
use deckard_model::region::{FIELD, Region, to_text};
use mxprj::decode::{Obj, Value};
use std::path::{Component, Path, PathBuf};

impl Document {
    /// Give sound (g, s) these regions (sorted by position), one undo step named `label`.
    pub fn set_regions(&mut self, g: usize, s: usize, regions: Vec<Region>, label: &str) -> Result<(), String> {
        let ops = self.region_ops(g, s, &regions)?;
        if ops.is_empty() { Ok(()) } else { self.apply(label, ops) }
    }

    /// The ops that give sound (`g`, `s`) these regions, by position (none if it has them).
    pub(crate) fn region_ops(&self, g: usize, s: usize, regions: &[Region]) -> Result<Vec<Op>, String> {
        let path = self.owner(Target::Sound(g, s)).ok_or_else(|| format!("no sound {} in group {}", s + 1, g + 1))?;
        let Some(Value::Obj(o)) = self.tree.at(&path) else { return Err("a sound that isn't an object".into()) };
        let mut sorted = regions.to_vec();
        sorted.sort_by_key(|r| r.position);
        let want = (!sorted.is_empty()).then(|| Value::Str(to_text(&sorted)));
        Ok(if o.get(FIELD) != want.as_ref() { vec![Op::SetField { path, field: FIELD.to_string(), value: want }] } else { Vec::new() })
    }

    /// Move a region to another sound in one step.
    pub fn move_region(&mut self, from: (usize, usize, usize), to: (usize, usize), position: i64) -> Result<(), String> {
        let (g, s, i) = from;
        let sound = |g: usize, s: usize| self.project.groups.get(g).and_then(|x| x.sounds.get(s)).map(|x| x.regions.clone());
        let mut source = sound(g, s).ok_or_else(|| format!("no sound {} in group {}", s + 1, g + 1))?;
        let mut target = sound(to.0, to.1).ok_or_else(|| format!("no sound {} in group {}", to.1 + 1, to.0 + 1))?;
        if i >= source.len() {
            return Err(format!("no audio clip {} on sound {} in group {}", i + 1, s + 1, g + 1));
        }
        let moved = Region { position, ..source.remove(i) };
        let ops = if (g, s) == to {
            source.push(moved);
            self.region_ops(g, s, &source)?
        } else {
            target.push(moved);
            let mut ops = self.region_ops(g, s, &source)?;
            ops.extend(self.region_ops(to.0, to.1, &target)?);
            ops
        };
        if ops.is_empty() { Ok(()) } else { self.apply("Move Audio Clip", ops) }
    }

    /// Before saving to `path`: when its folder isn't the project's, each region file
    /// stored relatively is copied to the same place under the new folder (one already
    /// there is left, one that's missing is skipped). A copy that fails is an error
    /// naming the file.
    pub(crate) fn copy_region_files(&self, path: &Path) -> Result<(), String> {
        let (Some(old), Some(new)) = (self.path.as_deref().and_then(Path::parent), path.parent()) else { return Ok(()) };
        if old == new {
            return Ok(());
        }
        let regions = self.project.groups.iter().flat_map(|g| &g.sounds).flat_map(|s| &s.regions);
        for stored in regions.map(|r| r.path.as_str()).filter(|p| Path::new(p).is_relative()) {
            let (from, to) = (old.join(stored), new.join(stored));
            // One already there is left; one that's missing stays missing (it plays silent).
            if to.exists() || !from.exists() {
                continue;
            }
            if let Some(dir) = to.parent() {
                std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", from.display()))?;
            }
            std::fs::copy(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
        }
        Ok(())
    }
}

/// Sound `to` given `from`'s regions (none if `from` has none), as loading a file onto a
/// sound keeps the sound's own.
pub(crate) fn carry_regions(from: &Obj, to: &mut Obj) {
    to.fields.retain(|(f, _)| f != FIELD);
    if let Some(v) = from.get(FIELD) {
        to.fields.push((FIELD.to_string(), v.clone()));
    }
}

/// `file` as a region stores it: relative to `project`'s folder when inside it, else absolute.
pub fn stored_path(project: Option<&Path>, file: &Path) -> String {
    let inside = project.and_then(Path::parent).and_then(|dir| file.strip_prefix(dir).ok());
    match inside {
        // With `/` between folders on every system, so a project moves between them.
        Some(rel) => rel
            .components()
            .filter_map(|c| if let Component::Normal(n) = c { Some(n.to_string_lossy()) } else { None })
            .collect::<Vec<_>>()
            .join("/"),
        None => file.to_string_lossy().into_owned(),
    }
}

/// The file a stored path names, for the project at `project`.
pub fn resolved_path(project: Option<&Path>, stored: &str) -> PathBuf {
    let path = Path::new(stored);
    match project.and_then(Path::parent) {
        Some(dir) if path.is_relative() => dir.join(path),
        _ => path.to_path_buf(),
    }
}

#[cfg(test)]
#[path = "regions_tests.rs"]
mod tests;
