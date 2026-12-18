//! What this computer has to send: libraries, the user folders (Maschine 3, Maschine 2,
//! User Content) by kind, projects and their samples, pictures, Linux plug-ins. Each file
//! goes to the place on the card it has on the computer, so the Maschine+ browses alike.

use super::card::{stamp, walk};
use super::plan::{Desk, Listing, Stamp};
use deckard_model::SampleRef;
use std::path::{Path, PathBuf};

/// The libraries every Maschine+ has built in, by their folders' names there.
const BUILT_IN: [&str; 5] =
    ["Maschine 2 Factory Library", "Kontakt Factory Selection", "Monark", "Reaktor Factory Selection R2", "Reaktor Prism"];

/// A content library (an NI library or expansion, or a folder from Preferences): on the
/// card at `Native Instruments/<name there>`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Library {
    pub name: String,
    pub path: PathBuf,
    pub size: u64,
}

impl Library {
    pub(crate) fn card(&self) -> String {
        format!("Native Instruments/{}", self.card_name())
    }

    /// Its folder's name as the Maschine+ has it when it installs the library itself:
    /// without the desktop's " Library".
    fn card_name(&self) -> &str {
        match self.name.as_str() {
            "Maschine 2 Library" => "Maschine 2 Factory Library",
            name => name.strip_suffix(" Library").filter(|n| !n.starts_with("Maschine ")).unwrap_or(name),
        }
    }

    pub(crate) fn built_in(&self) -> bool {
        BUILT_IN.contains(&self.card_name())
    }

    /// Whether the Maschine+ has it: built in, or among the card's folders `on_card`.
    pub(crate) fn is_there(&self, on_card: &[String]) -> bool {
        self.built_in() || on_card.iter().any(|n| n == self.card_name())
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

/// A user folder the browser shows (`Documents/Native Instruments/<name>`), and where it
/// goes on the card (`Native Instruments/<name>`).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct UserFolder {
    pub path: PathBuf,
    pub card: String,
}

impl UserFolder {
    fn at(path: PathBuf) -> UserFolder {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        UserFolder { path, card: format!("Native Instruments/{name}") }
    }

    /// Whether Maschine keeps projects in it.
    pub(crate) fn has_projects(&self) -> bool {
        !self.card.ends_with("/User Content")
    }
}

/// Maschine's user folder `user` (always), and beside it Maschine 2's and NI's User
/// Content (NKS presets) where they exist: as the browser takes them.
pub(crate) fn user_folders(user: &Path) -> Vec<UserFolder> {
    let mut out = vec![UserFolder::at(user.to_path_buf())];
    if let Some(ni) = user.parent() {
        for name in ["Maschine 2", "User Content"] {
            let p = ni.join(name);
            if p.is_dir() && p != user {
                out.push(UserFolder::at(p));
            }
        }
    }
    out
}

/// What a person picks the user folders' files by, as the browser groups them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Kind {
    Projects,
    Groups,
    Sounds,
    Samples,
    Presets,
    Other,
}

impl Kind {
    pub(crate) const ALL: [Kind; 6] = [Kind::Projects, Kind::Groups, Kind::Sounds, Kind::Samples, Kind::Presets, Kind::Other];
    /// Sent whole (projects are picked one by one).
    pub(crate) const FILES: [Kind; 5] = [Kind::Groups, Kind::Sounds, Kind::Samples, Kind::Presets, Kind::Other];

    pub(crate) fn key(self) -> &'static str {
        match self {
            Kind::Projects => "projects",
            Kind::Groups => "groups",
            Kind::Sounds => "sounds",
            Kind::Samples => "samples",
            Kind::Presets => "presets",
            Kind::Other => "other",
        }
    }

    pub(crate) fn from_key(key: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.key() == key)
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Kind::Projects => "Projects",
            Kind::Groups => "Groups",
            Kind::Sounds => "Sounds",
            Kind::Samples => "Samples, recordings and exports",
            Kind::Presets => "Effect & instrument presets",
            Kind::Other => "Other files",
        }
    }
}

/// The kind of `rel`, a file in user folder `f`: by its first folder, as Maschine files
/// them; anything in User Content is a plug-in preset.
pub(crate) fn kind_of(f: &UserFolder, rel: &str) -> Kind {
    if !f.has_projects() {
        return Kind::Presets;
    }
    match rel.split('/').next().unwrap_or("") {
        "Projects" => Kind::Projects,
        "Groups" => Kind::Groups,
        "Sounds" => Kind::Sounds,
        "Samples" | "Recordings" | "Exports" => Kind::Samples,
        "Plug-ins" => Kind::Presets,
        _ => Kind::Other,
    }
}

/// The user folders' files (less projects, sent one by one, and what came back from the
/// Maschine+), as on the card, with their kinds.
pub(crate) fn user_files(folders: &[UserFolder]) -> Vec<(PathBuf, String, Stamp, Kind)> {
    let mut out = Vec::new();
    for f in folders {
        let mut l = Listing::new();
        walk(&f.path, &f.path, &mut l);
        for (p, s) in l {
            let kind = kind_of(f, &p);
            if kind == Kind::Projects || p.starts_with(&format!("{}/", super::plan::FROM_MASCHINE)) {
                continue;
            }
            out.push((f.path.join(&p), format!("{}/{p}", f.card), s, kind));
        }
    }
    out
}

/// NI's product and preset pictures (`NI Resources/image`), as on the card.
pub(crate) fn pictures(dir: &Path) -> Vec<(PathBuf, String, Stamp)> {
    let mut l = Listing::new();
    walk(dir, dir, &mut l);
    l.into_iter().map(|(p, s)| (dir.join(&p), format!("{PICTURES_ON_CARD}/{p}"), s)).collect()
}

pub(crate) const PICTURES_ON_CARD: &str = "Native Instruments/NI Resources/image";

pub(crate) const USER_ON_CARD: &str = "Native Instruments/Maschine 3";
pub(crate) const PROJECTS_ON_CARD: &str = "Native Instruments/Maschine 3/Projects";
pub(crate) const PLUGINS_ON_CARD: &str = "Native Instruments/VST";

/// The projects to offer: those under each user folder's Projects folder, and the recent
/// ones.
pub(crate) fn projects(folders: &[UserFolder], recent: &[PathBuf]) -> Vec<(PathBuf, Stamp)> {
    let mut out: Vec<(PathBuf, Stamp)> = Vec::new();
    for f in folders.iter().filter(|f| f.has_projects()) {
        let dir = f.path.join("Projects");
        let mut l = Listing::new();
        walk(&dir, &dir, &mut l);
        out.extend(l.into_iter().filter(|(p, _)| is_project(p)).map(|(p, s)| (dir.join(p), s)));
    }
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

/// The user folder a project belongs with: the one it's in, else the first (Maschine's).
pub(crate) fn folder_of<'a>(folders: &'a [UserFolder], project: &Path) -> Option<&'a UserFolder> {
    folders.iter().find(|f| f.has_projects() && project.starts_with(f.path.join("Projects"))).or(folders.first())
}

/// The samples a project, group or sound names, to send with it: (on this computer, on
/// the card); and the libraries it takes samples from (by name).
pub(crate) fn needs(
    files: &mut dyn ProjectFiles,
    project: &Path,
    folders: &[UserFolder],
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
        } else if let Some((f, rel)) = folders.iter().find_map(|f| Some((f, found.strip_prefix(&f.path).ok()?))) {
            let rel: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            send.push((found.clone(), format!("{}/{}", f.card, rel.join("/"))));
        }
    }
    (send, libs)
}

/// The desktop's projects as the sync takes them, `chosen` saying which go.
pub(crate) fn desks(found: &[(PathBuf, Stamp)], chosen: &dyn Fn(&Path) -> bool) -> Vec<Desk> {
    found.iter().map(|(p, s)| Desk { path: p.clone(), at: *s, chosen: chosen(p) }).collect()
}
