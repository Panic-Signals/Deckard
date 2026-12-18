//! What this computer has to send: libraries, Maschine's user folder, projects and their
//! samples, Linux plug-ins.

use super::card::{stamp, walk};
use super::plan::{Desk, Listing, Stamp};
use deckard_model::SampleRef;
use std::path::{Path, PathBuf};

/// A content library (an NI library or expansion, or a folder from Preferences): on the
/// card at `Native Instruments/<name>`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Library {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

impl Library {
    pub(crate) fn card(&self) -> String {
        format!("Native Instruments/{}", self.name)
    }
}

/// The libraries in `folders` (each once, by its folder's name), with their sizes.
pub(crate) fn libraries(folders: &[PathBuf]) -> Vec<Library> {
    let mut out: Vec<Library> = Vec::new();
    for f in folders {
        let Some(name) = f.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if !f.is_dir() || out.iter().any(|l| l.name == name) {
            continue;
        }
        out.push(Library { size: size(f), name, path: f.clone() });
    }
    out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    out
}

/// Every file's bytes under `dir`.
pub(crate) fn size(dir: &Path) -> u64 {
    let mut l = Listing::new();
    walk(dir, dir, &mut l);
    l.values().map(|s| s.size).sum()
}

/// Maschine's user folder's files, as on the card (`Native Instruments/Maschine 3/…`),
/// less its projects (sent one by one) and what came back from the Maschine+.
pub(crate) fn user_content(user: &Path) -> Vec<(PathBuf, String, Stamp)> {
    let mut l = Listing::new();
    walk(user, user, &mut l);
    l.into_iter()
        .filter(|(p, _)| !p.starts_with("Projects/") && !p.starts_with(&format!("{}/", super::plan::FROM_MASCHINE)))
        .map(|(p, s)| (user.join(&p), format!("{USER_ON_CARD}/{p}"), s))
        .collect()
}

pub(crate) const USER_ON_CARD: &str = "Native Instruments/Maschine 3";
pub(crate) const PROJECTS_ON_CARD: &str = "Native Instruments/Maschine 3/Projects";
pub(crate) const PLUGINS_ON_CARD: &str = "Native Instruments/VST";

/// The projects to offer: those under Maschine's Projects folder, and the recent ones.
pub(crate) fn projects(user: &Path, recent: &[PathBuf]) -> Vec<(PathBuf, Stamp)> {
    let dir = user.join("Projects");
    let mut l = Listing::new();
    walk(&dir, &dir, &mut l);
    let mut out: Vec<(PathBuf, Stamp)> = l.into_iter().filter(|(p, _)| is_project(p)).map(|(p, s)| (dir.join(p), s)).collect();
    for r in recent.iter().filter(|r| is_project(&r.to_string_lossy())) {
        if !out.iter().any(|(p, _)| p == r)
            && let Ok(m) = std::fs::metadata(r)
        {
            out.push((r.clone(), stamp(&m)));
        }
    }
    out
}

fn is_project(p: &str) -> bool {
    p.to_ascii_lowercase().ends_with(".mxprj")
}

/// The `.vst3` bundles under `dirs` built for Linux (holding `Contents/x86_64-linux`).
pub(crate) fn linux_plugins(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for d in dirs {
        find_bundles(d, 0, &mut out);
    }
    out.sort();
    out.dedup();
    out
}

fn find_bundles(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vst3")) {
            if p.join("Contents/x86_64-linux").is_dir() {
                out.push(p);
            }
        } else if depth < 3 {
            find_bundles(&p, depth + 1, out);
        }
    }
}

/// A plug-in bundle's files, as on the card (`Native Instruments/VST/<bundle>/…`).
pub(crate) fn plugin_files(bundle: &Path) -> Vec<(PathBuf, String, Stamp)> {
    let name = bundle.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut l = Listing::new();
    walk(bundle, bundle, &mut l);
    l.into_iter().map(|(p, s)| (bundle.join(&p), format!("{PLUGINS_ON_CARD}/{name}/{p}"), s)).collect()
}

/// A project file's samples, and where they are on this computer.
pub(crate) trait ProjectFiles: Send {
    fn refs(&self, project: &Path) -> Vec<SampleRef>;
    fn resolve(&mut self, project: &Path, r: &SampleRef) -> Option<PathBuf>;
}

/// Read from the project files, found as playback finds them.
pub(crate) struct Files {
    pub samples: deckard_engine::SampleCache,
}

impl ProjectFiles for Files {
    fn refs(&self, project: &Path) -> Vec<SampleRef> {
        let Ok(bytes) = std::fs::read(project) else { return Vec::new() };
        mxprj::Project::parse(&bytes)
            .ok()
            .and_then(|p| p.decode(&mxprj::types::Types::new()).ok())
            .map(|root| deckard_doc::sample_refs(&root))
            .unwrap_or_default()
    }

    fn resolve(&mut self, project: &Path, r: &SampleRef) -> Option<PathBuf> {
        self.samples.resolver(Some(project)).resolve(r)
    }
}

/// A project's samples to send with it: (on this computer, on the card); and the
/// libraries it takes samples from (by name).
pub(crate) fn needs(
    files: &mut dyn ProjectFiles,
    project: &Path,
    user: &Path,
    libraries: &[Library],
) -> (Vec<(PathBuf, String)>, Vec<String>) {
    let (mut send, mut libs) = (Vec::new(), Vec::new());
    for r in files.refs(project) {
        let Some(found) = files.resolve(project, &r) else { continue };
        // A full path goes where the Maschine+ mirrors full paths; one relative to the
        // user folder (kind 1, as Maschine saves a sampler's samples) or to a library
        // goes by where it was found.
        let full = if r.kind == 2 { None } else { super::plan::from_desktop(&r.path) };
        if let Some(card) = full {
            send.push((found, card));
        } else if r.kind == 2
            && let Some(l) = libraries.iter().find(|l| found.starts_with(&l.path))
        {
            if !libs.contains(&l.name) {
                libs.push(l.name.clone());
            }
        } else if let Ok(rel) = found.strip_prefix(user) {
            let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            send.push((found.clone(), format!("{USER_ON_CARD}/{}", rel.join("/"))));
        }
    }
    (send, libs)
}

/// The desktop's projects as the sync takes them, `chosen` saying which go.
pub(crate) fn desks(found: &[(PathBuf, Stamp)], chosen: &dyn Fn(&Path) -> bool) -> Vec<Desk> {
    found.iter().map(|(p, s)| Desk { path: p.clone(), at: *s, chosen: chosen(p) }).collect()
}
