use super::card::{Card, Reader, Tally};
use super::desk::{Library, ProjectFiles};
use super::job::*;
use super::plan::{Desk, Listing, Stamp};
use deckard_model::SampleRef;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

const CARD_PROJECTS: &str = "Native Instruments/Maschine 3/Projects";

/// Projects' samples, as the test says (no real project files).
struct Fake {
    refs: BTreeMap<PathBuf, Vec<SampleRef>>,
    libraries: Vec<Library>,
}

impl ProjectFiles for Fake {
    fn refs(&self, project: &Path) -> Vec<SampleRef> {
        self.refs.get(project).cloned().unwrap_or_default()
    }

    fn resolve(&mut self, _project: &Path, r: &SampleRef) -> Option<PathBuf> {
        if r.kind == 2 {
            return self.libraries.iter().map(|l| l.path.join(&r.path)).find(|p| p.is_file());
        }
        Some(PathBuf::from(&r.path)).filter(|p| p.is_file())
    }
}

fn full(path: &Path) -> SampleRef {
    SampleRef { kind: 0, path: path.to_string_lossy().into_owned(), library_root: String::new(), library: String::new() }
}

fn put(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

struct World {
    desk: tempfile::TempDir,
    card: tempfile::TempDir,
    user: PathBuf,
    song: PathBuf,
    kick: PathBuf,
    library: Library,
}

/// A desktop with a project (a sample by full path, one from a library), Maschine
/// content and a library; a card with a project made on the Maschine+, which names a
/// recording there.
fn world() -> World {
    let desk = tempfile::tempdir().unwrap();
    let card = tempfile::tempdir().unwrap();
    let user = desk.path().join("Maschine 3");
    let song = user.join("Projects/Song.mxprj");
    put(&song, b"song");
    put(&user.join("Sounds/Pad.nksf"), b"pad");
    let kick = desk.path().join("Elsewhere/k.wav");
    put(&kick, b"RIFFkick");
    let lib = desk.path().join("Libs/Deep Matter");
    put(&lib.join("Samples/x.wav"), b"RIFFx");
    let library = Library { name: "Deep Matter".into(), path: lib, size: 5 };
    put(&card.path().join(format!("{CARD_PROJECTS}/Jam.mxprj")), b"jam");
    put(&card.path().join("Native Instruments/Maschine 3/Recordings/r.wav"), b"RIFFr");
    World { desk, card, user, song, kick, library }
}

impl World {
    fn files(&self) -> Fake {
        let jam_back = self.user.join("Projects/Jam.mxprj");
        let x = SampleRef { kind: 2, path: "Samples/x.wav".into(), library_root: String::new(), library: "Deep Matter".into() };
        let recorded = SampleRef {
            kind: 0,
            path: "/run/media/mmcblk0p1/Native Instruments/Maschine 3/Recordings/r.wav".into(),
            ..full(Path::new(""))
        };
        Fake {
            refs: [(self.song.clone(), vec![full(&self.kick), x]), (jam_back, vec![recorded])].into(),
            libraries: vec![self.library.clone()],
        }
    }

    fn choice(&self, chosen_library: bool) -> Choice {
        let stamp = super::card::stamp(&std::fs::metadata(&self.song).unwrap());
        Choice {
            user_dir: self.user.clone(),
            user_content: true,
            libraries: vec![self.library.clone()],
            chosen_libraries: if chosen_library { vec!["Deep Matter".into()] } else { Vec::new() },
            projects: vec![Desk { path: self.song.clone(), at: stamp, chosen: true }],
            plugins: Vec::new(),
            records: Vec::new(),
            left: Vec::new(),
        }
    }

    fn card(&self) -> Reader {
        Reader { root: self.card.path().to_path_buf() }
    }
}

#[test]
fn a_sync_sends_the_chosen_and_brings_projects_back() {
    let w = world();
    let p = Progress::default();
    let out = run(&w.card(), &w.choice(false), &mut w.files(), &p);
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let card = w.card.path();
    assert!(card.join(format!("{CARD_PROJECTS}/Song.mxprj")).is_file(), "the project");
    let kick = super::plan::from_desktop(&w.kick.to_string_lossy()).unwrap();
    assert_eq!(std::fs::read(card.join(&kick)).unwrap(), b"RIFFkick", "its sample named by full path, under From Desktop");
    assert!(card.join("Native Instruments/Maschine 3/Sounds/Pad.nksf").is_file(), "Maschine content");
    assert!(!card.join("Native Instruments/Deep Matter").exists(), "a library not chosen stays");
    assert_eq!(std::fs::read(w.user.join("Projects/Jam.mxprj")).unwrap(), b"jam", "a project made there came back");
    assert_eq!(
        std::fs::read(w.user.join("From Maschine+/Native Instruments/Maschine 3/Recordings/r.wav")).unwrap(),
        b"RIFFr",
        "with what it recorded there"
    );
    assert_eq!(out.records.len(), 2, "{:?}", out.records);
    assert_eq!(p.files_done.load(Ordering::Relaxed), p.files_total.load(Ordering::Relaxed));

    // Again, as it left them: nothing to copy.
    let mut again = w.choice(false);
    again.records = out.records.clone();
    let jam = w.user.join("Projects/Jam.mxprj");
    again.projects.push(Desk { path: jam.clone(), at: super::card::stamp(&std::fs::metadata(&jam).unwrap()), chosen: false });
    let p = Progress::default();
    let out = run(&w.card(), &again, &mut w.files(), &p);
    assert_eq!((out.copied, out.errors.len()), (0, 0), "{:?}", out.errors);
}

#[test]
fn a_chosen_library_goes_whole() {
    let w = world();
    let out = run(&w.card(), &w.choice(true), &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(std::fs::read(w.card.path().join("Native Instruments/Deep Matter/Samples/x.wav")).unwrap(), b"RIFFx");
}

#[test]
fn a_survey_shows_sizes_what_comes_back_and_libraries_not_chosen() {
    let w = world();
    let s = survey(&w.card(), &w.choice(false), &mut w.files()).unwrap();
    assert_eq!(s.coming_back, [format!("{CARD_PROJECTS}/Jam.mxprj")]);
    assert_eq!(s.needs.get(&w.song).map(Vec::as_slice), Some(&["Deep Matter".to_string()][..]), "uses a library not chosen");
    assert_eq!(s.user_size, 3, "Maschine content, less its projects");
    assert!(s.space.1 > 0);
    let s = survey(&w.card(), &w.choice(true), &mut w.files()).unwrap();
    assert!(s.needs.get(&w.song).is_none_or(Vec::is_empty), "chosen: no warning");
}

/// A card with no room left.
struct Full(Reader);

impl Card for Full {
    fn list(&self, dir: &str) -> Result<Listing, String> {
        self.0.list(dir)
    }
    fn folders(&self, dir: &str) -> Result<Vec<String>, String> {
        self.0.folders(dir)
    }
    fn space(&self) -> Result<(u64, u64), String> {
        Ok((3, 1000))
    }
    fn open(&self) -> Option<String> {
        None
    }
    fn fetch(&self, path: &str, to: &Path, modified: u64, t: &Tally) -> Result<(), String> {
        self.0.fetch(path, to, modified, t)
    }
    fn send(&self, from: &Path, path: &str, modified: u64, t: &Tally) -> Result<(), String> {
        self.0.send(from, path, modified, t)
    }
    fn rescan(&self) {}
}

#[test]
fn a_sync_that_would_not_fit_is_refused_before_it_starts() {
    let w = world();
    let out = run(&Full(w.card()), &w.choice(false), &mut w.files(), &Progress::default());
    assert!(out.errors.iter().any(|e| e.contains("free")), "{:?}", out.errors);
    assert_eq!(out.copied, 0);
    assert!(!w.card.path().join(format!("{CARD_PROJECTS}/Song.mxprj")).exists());
}

#[test]
fn cancel_stops_it_and_what_was_done_is_kept() {
    let w = world();
    let p = Progress::default();
    p.tally.cancel.store(true, Ordering::Relaxed);
    let out = run(&w.card(), &w.choice(false), &mut w.files(), &p);
    assert!(out.cancelled);
    assert_eq!(out.copied, 0);
    let _ = Stamp::default();
}
