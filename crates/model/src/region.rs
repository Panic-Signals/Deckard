//! An audio region: a stretch of an audio file placed on the arrangement (DECKARD's own).
//! A sound keeps its regions as [`crate::Sound::regions`], saved in the DECKARD block as
//! [`to_text`]'s text. A region is placed in ticks and lasts as long as its audio, so
//! where it ends depends on the song's tempo.

use crate::{PPQ, Project};
use std::path::{Component, Path, PathBuf};

/// The field on a sound's object holding [`to_text`]'s text.
pub const FIELD: &str = "deckard:regions";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Where it starts in the song (ticks).
    pub position: i64,
    /// Its file: relative to the project's folder, or absolute.
    pub path: String,
    /// The file's sample rate, and how many frames it has.
    pub rate: u32,
    pub length: u64,
    /// The first frame of the file it plays, and how many.
    pub start: u64,
    pub frames: u64,
}

impl Region {
    /// How long it plays.
    pub fn seconds(&self) -> f64 {
        self.frames as f64 / self.rate.max(1) as f64
    }

    /// The song tick where it ends.
    pub fn end(&self, p: &Project) -> i64 {
        tick_after(p, self.position, self.seconds())
    }
}

/// One line a region: position, rate, length, start, frames, path, tab-separated.
/// The path is last, so it may hold tabs.
pub fn to_text(regions: &[Region]) -> String {
    regions.iter().map(|r| format!("{}\t{}\t{}\t{}\t{}\t{}\n", r.position, r.rate, r.length, r.start, r.frames, r.path)).collect()
}

/// The regions in `text`, by position. A line that doesn't parse is skipped.
pub fn from_text(text: &str) -> Vec<Region> {
    let mut v: Vec<Region> = text.lines().filter_map(line).collect();
    v.sort_by_key(|r| r.position);
    v
}

fn line(l: &str) -> Option<Region> {
    let mut f = l.splitn(6, '\t');
    let position = f.next()?.parse().ok()?;
    let rate = f.next()?.parse().ok()?;
    let length = f.next()?.parse().ok()?;
    let start = f.next()?.parse().ok()?;
    let frames = f.next()?.parse().ok()?;
    let path = f.next().filter(|p| !p.is_empty())?.to_string();
    Some(Region { position, path, rate, length, start, frames })
}

/// The tempo (BPM) at `tick` and the tick it next may change, as the engine's timeline
/// has them: a section's scene tempo holds from that section on, and before any the
/// project's does.
fn tempo_at(p: &Project, tick: i64) -> (f64, Option<i64>) {
    let (mut bpm, mut start) = (p.tempo, 0);
    for s in &p.sections {
        if start > tick {
            return (bpm, Some(start));
        }
        if let Some(t) = s.scene.and_then(|i| p.scenes.get(i)).and_then(|sc| sc.tempo) {
            bpm = t;
        } else {
            bpm = p.tempo;
        }
        start += s.length;
    }
    (bpm, None)
}

fn seconds_per_tick(bpm: f64) -> f64 {
    60.0 / (bpm.max(1.0) * PPQ as f64)
}

/// The song tick `seconds` after `tick`, by the song's tempo and its sections' scene tempos.
pub fn tick_after(p: &Project, tick: i64, seconds: f64) -> i64 {
    let (mut at, mut left) = (tick, seconds.max(0.0));
    loop {
        let (bpm, next) = tempo_at(p, at);
        let spt = seconds_per_tick(bpm);
        match next {
            Some(n) if (n - at) as f64 * spt < left => {
                left -= (n - at) as f64 * spt;
                at = n;
            }
            _ => return at + (left / spt).round() as i64,
        }
    }
}

/// Seconds from `a` to `b` (b >= a) by the same tempos.
pub fn seconds_between(p: &Project, a: i64, b: i64) -> f64 {
    let (mut at, mut seconds) = (a, 0.0);
    while at < b {
        let (bpm, next) = tempo_at(p, at);
        let to = next.map_or(b, |n| n.min(b));
        seconds += (to - at) as f64 * seconds_per_tick(bpm);
        at = to;
    }
    seconds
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
#[path = "region_tests.rs"]
mod tests;
