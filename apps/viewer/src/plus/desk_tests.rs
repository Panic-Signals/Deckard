use super::desk::{Kind, Library, ProjectFiles, kind_of, needs, user_files, user_folders};
use deckard_model::SampleRef;
use std::path::{Path, PathBuf};

/// Resolves as playback does for these: kind 1 in the user folder, the rest by full path.
struct Fake {
    refs: Vec<SampleRef>,
    user: PathBuf,
}

impl ProjectFiles for Fake {
    fn refs(&self, _project: &Path) -> Vec<SampleRef> {
        self.refs.clone()
    }

    fn resolve(&mut self, _project: &Path, r: &SampleRef) -> Option<PathBuf> {
        let p = if r.kind == 1 { self.user.join(&r.path) } else { PathBuf::from(&r.path) };
        p.is_file().then_some(p)
    }
}

/// A sampler's sample Maschine saved relative to the user folder ("Standard User
/// Directory", kind 1) goes to the same place in the card's user folder, where the
/// Maschine+ finds it beside the project's folder.
#[test]
fn a_sample_in_the_user_folder_goes_with_its_project() {
    let dir = tempfile::tempdir().unwrap();
    let user = dir.path().join("Maschine 3");
    let song = user.join("Projects/Song.mxprj");
    let sample = user.join("Projects/Song Samples/Chop 1.wav");
    for f in [&song, &sample] {
        std::fs::create_dir_all(f.parent().unwrap()).unwrap();
        std::fs::write(f, b"x").unwrap();
    }
    let r = SampleRef {
        kind: 1,
        path: "Projects/Song Samples/Chop 1.wav".into(),
        library_root: String::new(),
        library: "Standard User Directory".into(),
    };
    let mut files = Fake { refs: vec![r], user: user.clone() };
    let libraries: Vec<Library> = Vec::new();
    let (send, libs) = needs(&mut files, &song, &user_folders(&user), &libraries);
    assert_eq!(send, vec![(sample, "Native Instruments/Maschine 3/Projects/Song Samples/Chop 1.wav".to_string())]);
    assert!(libs.is_empty());
}

fn put(f: &Path) {
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(f, b"x").unwrap();
}

/// Each user folder's files go to the same place on the card, picked by the kind the
/// browser groups them as.
#[test]
fn kinds_follow_the_browsers_folders() {
    let dir = tempfile::tempdir().unwrap();
    let ni = dir.path().join("Native Instruments");
    let m3 = ni.join("Maschine 3");
    for f in [
        "Maschine 3/Groups/Kit.mxgrp",
        "Maschine 3/Sounds/Pad.mxsnd",
        "Maschine 3/Recordings/r.wav",
        "Maschine 3/Plug-ins/Massive/p.mxinst",
        "Maschine 3/Test/x.txt",
        "Maschine 3/Projects/Song.mxprj",
        "Maschine 3/From Maschine+/back.wav",
        "Maschine 2/Samples/s.wav",
        "User Content/Massive/m.nksf",
    ] {
        put(&ni.join(f));
    }
    let folders = user_folders(&m3);
    assert_eq!(
        folders.iter().map(|f| f.card.as_str()).collect::<Vec<_>>(),
        ["Native Instruments/Maschine 3", "Native Instruments/Maschine 2", "Native Instruments/User Content"]
    );
    let mut got: Vec<(String, Kind)> = user_files(&folders).into_iter().map(|(_, card, _, k)| (card, k)).collect();
    got.sort();
    let want = [
        ("Native Instruments/Maschine 2/Samples/s.wav", Kind::Samples),
        ("Native Instruments/Maschine 3/Groups/Kit.mxgrp", Kind::Groups),
        ("Native Instruments/Maschine 3/Plug-ins/Massive/p.mxinst", Kind::Presets),
        ("Native Instruments/Maschine 3/Recordings/r.wav", Kind::Samples),
        ("Native Instruments/Maschine 3/Sounds/Pad.mxsnd", Kind::Sounds),
        ("Native Instruments/Maschine 3/Test/x.txt", Kind::Other),
        ("Native Instruments/User Content/Massive/m.nksf", Kind::Presets),
    ];
    assert_eq!(got, want.map(|(c, k)| (c.to_string(), k)), "projects go one by one; what came back stays");
    assert_eq!(kind_of(&folders[0], "Projects/Song.mxprj"), Kind::Projects);
}

/// A Maschine 2 project's sample in Maschine 2's user folder goes to Maschine 2's on the
/// card.
#[test]
fn a_maschine_2_projects_user_folder_sample_goes_to_maschine_2() {
    let dir = tempfile::tempdir().unwrap();
    let ni = dir.path().join("Native Instruments");
    let (m3, m2) = (ni.join("Maschine 3"), ni.join("Maschine 2"));
    let beat = m2.join("Projects/Beat.mxprj");
    let sample = m2.join("Samples/Hit.wav");
    put(&beat);
    put(&sample);
    std::fs::create_dir_all(&m3).unwrap();
    let r = SampleRef { kind: 1, path: "Samples/Hit.wav".into(), library_root: String::new(), library: "Standard User Directory".into() };
    let mut files = Fake { refs: vec![r], user: m2 };
    let (send, _) = needs(&mut files, &beat, &user_folders(&m3), &[]);
    assert_eq!(send, vec![(sample, "Native Instruments/Maschine 2/Samples/Hit.wav".to_string())]);
}

/// The Maschine+ names a library's folder without " Library": one it installed itself and
/// the desktop's copy are the same folder there, not two. The factory library has a name
/// of its own (and "Maschine 2" is the user folder).
#[test]
fn a_library_goes_where_the_maschine_keeps_it() {
    let on_card = |name: &str| Library { name: name.into(), path: PathBuf::new(), size: 0 }.card();
    assert_eq!(on_card("Body Mechanik Library"), "Native Instruments/Body Mechanik");
    assert_eq!(on_card("24K Drums"), "Native Instruments/24K Drums");
    assert_eq!(on_card("Maschine 2 Library"), "Native Instruments/Maschine 2 Factory Library");
}
