//! Content folders as installations: each library folder in a folder of NI content (a
//! Maschine+'s SD card's `Native Instruments`, named by `DECKARD_CONTENT`) is an
//! installed library there, with that folder's `NI Resources/image` for its pictures.

use crate::{DiscoveryReport, Installation};
use std::path::PathBuf;

pub const SOURCE: &str = "folders";

/// Folders in a content folder that aren't libraries: Maschine's and NI's user folders,
/// the pictures, plug-ins and downloads.
pub const NOT_LIBRARIES: [&str; 8] =
    ["Maschine 3", "Maschine 2", "Maschine Resources", "NTKDaemon", "VST", "User Content", "Downloads", "NI Resources"];

pub fn discover(folders: &[PathBuf]) -> DiscoveryReport {
    let mut report = DiscoveryReport { sources: Some(vec![SOURCE.into()]), ..Default::default() };
    // (The folder's own pictures first, then the others'.)
    let pictures: Vec<PathBuf> = folders.iter().map(|f| f.join("NI Resources/image")).filter(|p| p.is_dir()).collect();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        let mut found: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        found.sort();
        for dir in found {
            let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if name.starts_with('.') || NOT_LIBRARIES.contains(&name.as_str()) {
                continue;
            }
            let mut i = Installation::registered(SOURCE, &name, Some(dir), None);
            let (own, others): (Vec<_>, Vec<_>) = pictures.iter().cloned().partition(|p| p.starts_with(folder));
            i.image_roots.extend(own.into_iter().chain(others));
            report.installations.push(i);
        }
    }
    report.complete_sources.push(SOURCE.into());
    report
}

#[cfg(test)]
#[path = "folders_tests.rs"]
mod folders_tests;
