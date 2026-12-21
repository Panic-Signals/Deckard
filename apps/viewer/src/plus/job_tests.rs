use super::card::{Card, Reader, STICK, Tally};
use super::desk::{Kind, Library, ProjectFiles};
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
    // (Not a hidden folder, as tempdir's are: those aren't listed.)
    let desk = tempfile::Builder::new().prefix("desk").tempdir().unwrap();
    let card = tempfile::tempdir().unwrap();
    let user = desk.path().join("Maschine 3");
    let song = user.join("Projects/Song.mxprj");
    put(&song, b"song");
    put(&user.join("Sounds/Pad.nksf"), b"pad");
    let kick = desk.path().join("Elsewhere/k.wav");
    put(&kick, b"RIFFkick");
    let lib = desk.path().join("Libs/Deep Matter");
    put(&lib.join("Samples/x.wav"), b"RIFFx");
    let library = Library { name: "Deep Matter".into(), path: lib, size: 5, ..Default::default() };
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
            folders: super::desk::user_folders(&self.user),
            kinds: Kind::FILES.to_vec(),
            pictures: None,
            libraries: vec![self.library.clone()],
            libraries_to_card: false,
            sample_folders: Vec::new(),
            chosen_libraries: if chosen_library { vec!["Deep Matter".into()] } else { Vec::new() },
            projects: vec![Desk { path: self.song.clone(), at: stamp, chosen: true }],
            plugins: Vec::new(),
            open_here: None,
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
    assert!(s.kinds.contains(&(Kind::Sounds, 1, 3)), "Maschine content by kind, less its projects: {:?}", s.kinds);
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

/// A Maschine 2 project goes to Maschine 2's Projects on the card, and one made there on
/// the Maschine+ comes back to the desktop's Maschine 2 folder.
#[test]
fn a_maschine_2_project_goes_to_maschine_2_and_comes_back_there() {
    let w = world();
    let m2 = w.desk.path().join("Maschine 2");
    let beat = m2.join("Projects/Beat.mxprj");
    put(&beat, b"beat");
    put(&w.card.path().join("Native Instruments/Maschine 2/Projects/Made.mxprj"), b"made");
    let mut c = w.choice(false);
    c.folders = super::desk::user_folders(&w.user);
    c.projects.push(Desk { path: beat.clone(), at: super::card::stamp(&std::fs::metadata(&beat).unwrap()), chosen: true });
    let out = run(&w.card(), &c, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(std::fs::read(w.card.path().join("Native Instruments/Maschine 2/Projects/Beat.mxprj")).unwrap(), b"beat");
    assert_eq!(std::fs::read(m2.join("Projects/Made.mxprj")).unwrap(), b"made");
    assert!(!w.card.path().join(format!("{CARD_PROJECTS}/Beat.mxprj")).exists(), "not in Maschine 3's");
}

/// A group takes the samples it names, as a project does; only the kinds chosen go.
#[test]
fn a_group_takes_its_samples_and_only_chosen_kinds_go() {
    let w = world();
    let group = w.user.join("Groups/Kit.mxgrp");
    put(&group, b"kit");
    let snare = w.desk.path().join("Elsewhere/snare.wav");
    put(&snare, b"RIFFsnare");
    let mut files = w.files();
    files.refs.insert(group.clone(), vec![full(&snare)]);
    let mut c = w.choice(false);
    c.kinds = vec![Kind::Groups];
    let out = run(&w.card(), &c, &mut files, &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let card = w.card.path();
    assert!(card.join("Native Instruments/Maschine 3/Groups/Kit.mxgrp").is_file());
    let snare_card = super::plan::from_desktop(&snare.to_string_lossy()).unwrap();
    assert_eq!(std::fs::read(card.join(snare_card)).unwrap(), b"RIFFsnare");
    assert!(!card.join("Native Instruments/Maschine 3/Sounds/Pad.nksf").exists(), "sounds weren't chosen");
}

/// The pictures go to NI Resources on the card, as on the computer.
#[test]
fn pictures_go_to_ni_resources() {
    let w = world();
    let pics = w.desk.path().join("NI Resources/image");
    put(&pics.join("deepmatter/MST_artwork.png"), b"PNG");
    let mut c = w.choice(false);
    c.pictures = Some(pics);
    let out = run(&w.card(), &c, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(std::fs::read(w.card.path().join("Native Instruments/NI Resources/image/deepmatter/MST_artwork.png")).unwrap(), b"PNG");
}

/// A card that counts how often it's asked to look at what it has again.
struct Asked(Reader, std::sync::atomic::AtomicUsize);

impl Card for Asked {
    fn list(&self, dir: &str) -> Result<Listing, String> {
        self.0.list(dir)
    }
    fn folders(&self, dir: &str) -> Result<Vec<String>, String> {
        self.0.folders(dir)
    }
    fn space(&self) -> Result<(u64, u64), String> {
        self.0.space()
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
    fn rescan(&self) {
        self.1.fetch_add(1, Ordering::Relaxed);
    }
}

/// What was sent shows in the Maschine+'s browser without a restart: it's asked to look
/// again, once, after a project alone and after a sound alone, and not when nothing went.
#[test]
fn projects_and_content_sent_make_the_maschine_look_again() {
    let w = world();
    let card = Asked(w.card(), Default::default());
    let mut projects = w.choice(false);
    projects.kinds = Vec::new();
    let out = run(&card, &projects, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(card.1.load(Ordering::Relaxed), 1, "a project");

    let mut sounds = w.choice(false);
    sounds.kinds = vec![Kind::Sounds];
    sounds.projects.clear();
    sounds.records = out.records;
    let out = run(&card, &sounds, &mut w.files(), &Progress::default());
    assert!(out.copied > 0 && out.errors.is_empty(), "{:?}", out.errors);
    assert_eq!(card.1.load(Ordering::Relaxed), 2, "a sound");

    sounds.records = out.records;
    let out = run(&card, &sounds, &mut w.files(), &Progress::default());
    assert_eq!((out.copied, card.1.load(Ordering::Relaxed)), (0, 2), "nothing sent");
}

/// A library the Maschine+ has (built in, or downloaded there: other times, the same
/// files) isn't sent again.
#[test]
fn a_library_the_maschine_has_is_not_sent_again() {
    let mut w = world();
    let downloaded = w.card.path().join("Native Instruments/Deep Matter/Samples/x.wav");
    put(&downloaded, b"RIFFx");
    std::fs::File::options().write(true).open(&downloaded).unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    let monark = w.desk.path().join("Libs/Monark");
    put(&monark.join("a.nrkt"), b"monark");
    w.library.name = "Deep Matter Library".into();
    let mut c = w.choice(true);
    c.libraries.push(Library { name: "Monark".into(), path: monark, size: 6, ..Default::default() });
    c.chosen_libraries = vec!["Deep Matter Library".into(), "Monark".into()];
    c.projects.clear();
    c.kinds.clear();
    let out = run(&w.card(), &c, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert!(!w.card.path().join("Native Instruments/Monark").exists(), "built in");
    assert!(!w.card.path().join("Native Instruments/Deep Matter Library").exists(), "under the Maschine+'s name");
    let at = std::fs::metadata(&downloaded).unwrap().modified().unwrap();
    assert_eq!(at, std::time::UNIX_EPOCH, "left as it was");
}

/// A Maschine+ with its USB stick: its files under the card's `USB stick`, and the space
/// on each.
struct WithStick {
    card: Reader,
    card_free: u64,
    stick_free: u64,
}

impl Card for WithStick {
    fn list(&self, dir: &str) -> Result<Listing, String> {
        self.card.list(dir)
    }
    fn folders(&self, dir: &str) -> Result<Vec<String>, String> {
        self.card.folders(dir).or(Ok(Vec::new()))
    }
    fn space(&self) -> Result<(u64, u64), String> {
        Ok((self.card_free, 1 << 40))
    }
    fn stick(&self) -> Result<Option<(u64, u64)>, String> {
        Ok(Some((self.stick_free, 1 << 40)))
    }
    fn open(&self) -> Option<String> {
        None
    }
    fn fetch(&self, path: &str, to: &Path, modified: u64, t: &Tally) -> Result<(), String> {
        self.card.fetch(path, to, modified, t)
    }
    fn send(&self, from: &Path, path: &str, modified: u64, t: &Tally) -> Result<(), String> {
        self.card.send(from, path, modified, t)
    }
    fn rescan(&self) {}
}

/// Libraries and pictures go to the stick, unless the card is chosen for them or has the
/// library already; the person's own files stay on the card.
#[test]
fn libraries_go_to_the_stick_and_your_own_files_to_the_card() {
    let pictures = tempfile::tempdir().unwrap();
    put(&pictures.path().join("deepmatter/MST_artwork.png"), b"PNG");
    let x = "Native Instruments/Deep Matter/Samples/x.wav";
    let png = "Native Instruments/NI Resources/image/deepmatter/MST_artwork.png";
    let sync = |w: &World, to_card: bool| {
        let card = WithStick { card: w.card(), card_free: 1 << 30, stick_free: 1 << 30 };
        let choice = Choice { pictures: Some(pictures.path().to_path_buf()), libraries_to_card: to_card, ..w.choice(true) };
        let out = run(&card, &choice, &mut w.files(), &Progress::default());
        assert!(out.errors.is_empty(), "{:?}", out.errors);
    };
    let w = world();
    sync(&w, false);
    let (card, stick) = (w.card.path().to_path_buf(), w.card.path().join(STICK));
    assert!(stick.join(x).exists() && stick.join(png).exists());
    assert!(!card.join(x).exists() && !card.join(png).exists(), "not twice");
    assert!(stick.join("DECKARD/From Desktop").exists(), "a project's samples");
    assert!(!stick.join(CARD_PROJECTS).exists(), "projects stay on the card");
    // On the stick already: it stays there whatever is chosen now.
    sync(&w, true);
    assert!(!card.join(x).exists());

    let w = world();
    sync(&w, true);
    assert!(w.card.path().join(x).exists(), "the card chosen");

    let w = world();
    put(&w.card.path().join("Native Instruments/Deep Matter/half.wav"), b"RIFF");
    sync(&w, false);
    assert!(w.card.path().join(x).exists(), "goes on where it was begun");
}

/// Each is checked for room: a full stick is no matter to what goes to the card.
#[test]
fn the_stick_and_the_card_are_each_checked_for_room() {
    let w = world();
    let full_stick = || WithStick { card: w.card(), card_free: 1 << 30, stick_free: 2 };
    let out = run(&full_stick(), &w.choice(true), &mut w.files(), &Progress::default());
    assert_eq!(out.copied, 0);
    assert!(out.errors[0].contains("USB stick") && out.errors[0].contains("2 bytes free"), "{:?}", out.errors);
    let full_card = WithStick { card: w.card(), card_free: 1, stick_free: 1 << 30 };
    let out = run(&full_card, &w.choice(true), &mut w.files(), &Progress::default());
    assert!(out.copied == 0 && out.errors[0].contains("SD card"), "{:?}", out.errors);
    let recordings = Choice { projects: Vec::new(), ..w.choice(false) };
    let out = run(&full_stick(), &recordings, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
}

/// A library on the stick is there for the projects that use it.
#[test]
fn a_library_on_the_stick_is_there() {
    let w = world();
    put(&w.card.path().join(STICK).join("Native Instruments/Deep Matter/Samples/x.wav"), b"RIFFx");
    let card = WithStick { card: w.card(), card_free: 1, stick_free: 5 };
    let s = survey(&card, &w.choice(false), &mut w.files()).unwrap();
    assert!(s.needs.is_empty(), "{:?}", s.needs);
    assert_eq!(s.places.stick.map(|s| s.0), Some(5));
}

/// A project already on the Maschine+ whose samples aren't (copied there by hand, or a
/// sync cancelled between the two): they go all the same.
#[test]
fn a_project_already_there_still_gets_its_samples() {
    let w = world();
    let mut first = w.choice(false);
    first.kinds.clear();
    let out = run(&w.card(), &first, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    std::fs::remove_dir_all(w.card.path().join("DECKARD")).unwrap();
    first.records = out.records;
    let out = run(&w.card(), &first, &mut w.files(), &Progress::default());
    assert_eq!((out.copied, out.errors.len()), (1, 0), "{:?}", out.errors);
    let kick = super::plan::from_desktop(&w.kick.to_string_lossy()).unwrap();
    assert_eq!(std::fs::read(w.card.path().join(kick)).unwrap(), b"RIFFkick");
}

/// Before a sync each project says how many samples go with it and which aren't found on
/// this computer; and a sample folder added goes whole.
#[test]
fn projects_tell_their_samples_and_sample_folders_go() {
    let w = world();
    let gone = full(Path::new("/nowhere/lost.wav"));
    let mut files = w.files();
    files.refs.get_mut(&w.song).unwrap().push(gone);
    let waves = w.desk.path().join("Waves");
    put(&waves.join("saw.wav"), b"RIFFsaw");
    let mut c = w.choice(false);
    c.sample_folders = vec![waves.clone()];
    let s = survey(&w.card(), &c, &mut files).unwrap();
    assert_eq!(s.samples[&w.song], (1, vec!["/nowhere/lost.wav".to_string()]));
    assert_eq!(s.sample_folders, [(waves.clone(), 1, 7)]);
    let out = run(&w.card(), &c, &mut files, &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let saw = super::plan::from_desktop(&waves.join("saw.wav").to_string_lossy()).unwrap();
    assert_eq!(std::fs::read(w.card.path().join(saw)).unwrap(), b"RIFFsaw");
}

/// What a sync would copy is known beforehand, and nothing is copied finding out.
#[test]
fn a_sync_can_be_worked_out_without_copying() {
    let w = world();
    let plan = prepare(&w.card(), &w.choice(true), &mut w.files(), &Progress::default()).unwrap();
    let t = plan.totals();
    // Song, its kick, the pad and the library's one file go; Jam comes back.
    assert_eq!((t.send, t.back, t.bytes), (4, 1, 4 + 8 + 3 + 5 + 3), "{t:?}");
    assert_eq!(t.refused, None);
    assert!(!w.card.path().join("Native Instruments/Deep Matter").exists());
    assert!(!w.user.join("Projects/Jam.mxprj").exists());
    let out = run(&w.card(), &w.choice(true), &mut w.files(), &Progress::default());
    // (And the recording Jam names, which is only known once Jam is here.)
    assert_eq!(out.copied, t.send + t.back + 1);
}

/// A library only for plug-ins the Maschine+ can't run isn't sent, ticked or not.
#[test]
fn a_library_nothing_there_plays_stays() {
    let w = world();
    let mut c = w.choice(true);
    c.libraries[0].shelf = super::desk::Shelf::None;
    let out = run(&w.card(), &c, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty());
    assert!(!w.card.path().join("Native Instruments/Deep Matter").exists());
}

/// A project that names a folder as a sample: it's missing, not a file to send.
#[test]
fn a_folder_named_as_a_sample_isnt_sent() {
    struct Folder(SampleRef);
    impl ProjectFiles for Folder {
        fn refs(&self, _: &Path) -> Vec<SampleRef> {
            vec![self.0.clone()]
        }
        fn resolve(&mut self, _: &Path, r: &SampleRef) -> Option<PathBuf> {
            Some(PathBuf::from(&r.path))
        }
    }
    let w = world();
    let folder = full(w.kick.parent().unwrap());
    let n = super::desk::needs(&mut Folder(folder.clone()), &w.song, &super::desk::user_folders(&w.user), &[]);
    assert_eq!((n.send.len(), n.missing), (0, vec![folder.path]));
}

/// A card that fails to list one folder.
struct Failing(Reader, String);

impl Card for Failing {
    fn list(&self, dir: &str) -> Result<Listing, String> {
        if dir == self.1 { Err("the connection was lost".into()) } else { self.0.list(dir) }
    }
    fn folders(&self, dir: &str) -> Result<Vec<String>, String> {
        self.0.folders(dir)
    }
    fn space(&self) -> Result<(u64, u64), String> {
        self.0.space()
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

/// A folder that can't be listed isn't an empty one: a project changed there would be
/// taken for gone, and the desktop's sent over it. Nothing is copied.
#[test]
fn a_folder_that_cant_be_listed_stops_the_sync() {
    let w = world();
    let beat = w.desk.path().join("Maschine 2/Projects/Beat.mxprj");
    put(&beat, b"beat");
    let there = "Native Instruments/Maschine 2/Projects";
    put(&w.card.path().join(there).join("Beat.mxprj"), b"changed there");
    let at = super::card::stamp(&std::fs::metadata(&beat).unwrap());
    let mut c = w.choice(false);
    c.folders = super::desk::user_folders(&w.user);
    c.projects.push(Desk { path: beat.clone(), at, chosen: true });
    c.records = vec![super::plan::Record { desktop: beat, card: format!("{there}/Beat.mxprj"), at }];
    let out = run(&Failing(w.card(), there.into()), &c, &mut w.files(), &Progress::default());
    assert!(out.errors.iter().any(|e| e.contains("connection was lost")), "{:?}", out.errors);
    assert_eq!((out.copied, out.records), (0, c.records));
    assert_eq!(std::fs::read(w.card.path().join(there).join("Beat.mxprj")).unwrap(), b"changed there");
}

/// Two cards (two Maschine+ units, or a card swapped): the older copy on the second isn't
/// taken for a change made there, and the desktop's project stays.
#[test]
fn a_second_cards_older_copy_doesnt_replace_the_desktops() {
    let w = world();
    let at = format!("{CARD_PROJECTS}/Song.mxprj");
    let second = tempfile::tempdir().unwrap();
    put(&second.path().join(&at), b"an older song");
    let mut cards = BTreeMap::new();
    let mut c = w.choice(false);
    c.kinds.clear();
    let out = sync(&w.card(), c.clone(), &cards, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    let first = out.card.unwrap();
    assert_eq!(w.card().id(), Ok(Some(first.clone())));
    cards.insert(first.clone(), super::plan::Past { records: out.records, left: out.left });

    let out = sync(&Reader { root: second.path().into() }, c, &cards, &mut w.files(), &Progress::default());
    assert!(out.errors.is_empty(), "{:?}", out.errors);
    assert_ne!(out.card, Some(first));
    assert_eq!(std::fs::read(&w.song).unwrap(), b"song");
    assert_eq!(std::fs::read(second.path().join(at)).unwrap(), b"an older song");
    assert_eq!(std::fs::read(w.user.join("Projects/Song (Maschine+).mxprj")).unwrap(), b"an older song");
}

/// A project changed on the Maschine+ but open here: left as it is, and said so.
#[test]
fn a_project_open_here_waits_and_says_so() {
    let w = world();
    let there = format!("{CARD_PROJECTS}/Song.mxprj");
    put(&w.card.path().join(&there), b"changed there");
    let mut c = w.choice(false);
    c.records = vec![super::plan::Record { desktop: w.song.clone(), card: there, at: c.projects[0].at }];
    c.open_here = Some(w.song.clone());
    let out = run(&w.card(), &c, &mut w.files(), &Progress::default());
    assert!(out.errors.len() == 1 && out.errors[0].contains("Song.mxprj") && out.errors[0].contains("open here"), "{:?}", out.errors);
    assert_eq!(std::fs::read(&w.song).unwrap(), b"song");
    assert!(out.records.contains(&c.records[0]));
}
