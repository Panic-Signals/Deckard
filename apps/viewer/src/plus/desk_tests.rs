use super::desk::{Library, ProjectFiles, needs};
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
    let (send, libs) = needs(&mut files, &song, &user, &libraries);
    assert_eq!(send, vec![(sample, "Native Instruments/Maschine 3/Projects/Song Samples/Chop 1.wav".to_string())]);
    assert!(libs.is_empty());
}
