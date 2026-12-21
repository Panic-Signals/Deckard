use super::plan::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const DIR: &str = "Native Instruments/Maschine 3/Projects";

fn at(size: u64, modified: u64) -> Stamp {
    Stamp { size, modified }
}

fn card(files: &[(&str, Stamp)]) -> Listing {
    files.iter().map(|(p, s)| (format!("{DIR}/{p}"), *s)).collect()
}

fn desk(path: &str, stamp: Stamp) -> Desk {
    Desk { path: PathBuf::from(path), at: stamp, chosen: true }
}

fn record(desktop: &str, card: &str, stamp: Stamp) -> Record {
    Record { desktop: PathBuf::from(desktop), card: format!("{DIR}/{card}"), at: stamp }
}

struct Case {
    records: Vec<Record>,
    left: Vec<(String, Stamp)>,
    desk: Vec<Desk>,
    card: Listing,
    open: Option<String>,
    open_here: Option<PathBuf>,
    files: BTreeSet<PathBuf>,
}

impl Case {
    fn new(desk: Vec<Desk>, card: Listing) -> Case {
        let files = desk.iter().map(|d| d.path.clone()).collect();
        Case { records: Vec::new(), left: Vec::new(), desk, card, open: None, open_here: None, files }
    }

    fn plan(&self) -> Projects {
        let exists = |p: &Path| self.files.contains(p);
        projects(&Inputs {
            records: &self.records,
            left: &self.left,
            desk: &self.desk,
            card: &self.card,
            open: self.open.as_deref(),
            open_here: self.open_here.as_deref(),
            home: Path::new("/Users/a/Maschine 3/Projects"),
            card_dir: DIR,
            exists: &exists,
        })
    }
}

fn moves(p: &Projects) -> Vec<Move> {
    p.steps.iter().map(|s| s.mv.clone()).collect()
}

fn send(from: &str, card: &str) -> Move {
    Move::Send { from: PathBuf::from(from), card: format!("{DIR}/{card}") }
}

fn fetch(card: &str, to: &str) -> Move {
    Move::Fetch { card: format!("{DIR}/{card}"), to: PathBuf::from(to) }
}

#[test]
fn a_file_is_copied_when_missing_or_different() {
    let from: Listing = [("a", at(1, 10)), ("b", at(2, 20)), ("c", at(3, 30)), ("d", at(4, 40))].map(|(p, s)| (p.to_string(), s)).into();
    let to: Listing = [("b", at(2, 20)), ("c", at(9, 30)), ("d", at(4, 41))].map(|(p, s)| (p.to_string(), s)).into();
    assert_eq!(differing(&from, &to), ["a", "c", "d"]);
}

#[test]
fn a_new_project_is_sent_and_remembered() {
    let c = Case::new(vec![desk("/Users/a/Beats/Song.mxprj", at(100, 5))], Listing::new());
    let p = c.plan();
    assert_eq!(moves(&p), [send("/Users/a/Beats/Song.mxprj", "Song.mxprj")]);
    assert_eq!(p.steps[0].record, record("/Users/a/Beats/Song.mxprj", "Song.mxprj", at(100, 5)));
    assert_eq!(p.steps[0].old, None);
}

#[test]
fn a_project_not_chosen_is_not_sent() {
    let mut d = desk("/Users/a/Song.mxprj", at(100, 5));
    d.chosen = false;
    assert!(Case::new(vec![d], Listing::new()).plan().steps.is_empty());
}

#[test]
fn same_named_projects_are_numbered_on_the_card() {
    let mut c = Case::new(
        vec![desk("/Users/a/One/Song.mxprj", at(1, 1)), desk("/Users/a/Two/Song.mxprj", at(2, 2))],
        card(&[("Song (2).mxprj", at(7, 7))]),
    );
    c.left = vec![(format!("{DIR}/Song (2).mxprj"), at(7, 7))];
    assert_eq!(moves(&c.plan()), [send("/Users/a/One/Song.mxprj", "Song.mxprj"), send("/Users/a/Two/Song.mxprj", "Song (3).mxprj")]);
}

#[test]
fn unchanged_projects_stay() {
    let mut c = Case::new(vec![desk("/Users/a/Song.mxprj", at(100, 5))], card(&[("Song.mxprj", at(100, 5))]));
    c.records = vec![record("/Users/a/Song.mxprj", "Song.mxprj", at(100, 5))];
    let p = c.plan();
    assert!(p.steps.is_empty());
    assert_eq!(p.keep, c.records);
}

#[test]
fn changed_on_one_side_replaces_the_other() {
    let mut c = Case::new(
        vec![desk("/Users/a/Desk.mxprj", at(101, 6)), desk("/Users/a/Plus.mxprj", at(100, 5))],
        card(&[("Desk.mxprj", at(100, 5)), ("Plus.mxprj", at(120, 9))]),
    );
    c.records = vec![record("/Users/a/Desk.mxprj", "Desk.mxprj", at(100, 5)), record("/Users/a/Plus.mxprj", "Plus.mxprj", at(100, 5))];
    let p = c.plan();
    assert_eq!(moves(&p), [fetch("Plus.mxprj", "/Users/a/Plus.mxprj"), send("/Users/a/Desk.mxprj", "Desk.mxprj")], "back first, then sent");
    assert_eq!(p.steps[0].record, record("/Users/a/Plus.mxprj", "Plus.mxprj", at(120, 9)));
    assert_eq!(p.steps[1].record, record("/Users/a/Desk.mxprj", "Desk.mxprj", at(101, 6)));
    assert_eq!(p.steps[1].old, Some(c.records[0].clone()));
}

#[test]
fn changed_on_both_sides_each_goes_beside_the_other() {
    let mut c = Case::new(vec![desk("/Users/a/Song.mxprj", at(101, 6))], card(&[("Song.mxprj", at(120, 9))]));
    c.records = vec![record("/Users/a/Song.mxprj", "Song.mxprj", at(100, 5))];
    let p = c.plan();
    assert_eq!(
        moves(&p),
        [fetch("Song.mxprj", "/Users/a/Song (Maschine+).mxprj"), send("/Users/a/Song.mxprj", "Song (Desktop).mxprj")],
        "nothing overwritten"
    );
    assert_eq!(p.steps[0].record, record("/Users/a/Song (Maschine+).mxprj", "Song.mxprj", at(120, 9)));
    assert_eq!(p.steps[1].record, record("/Users/a/Song.mxprj", "Song (Desktop).mxprj", at(101, 6)));
}

#[test]
fn the_project_open_on_the_maschine_is_never_replaced() {
    let mut c = Case::new(vec![desk("/Users/a/Song.mxprj", at(101, 6))], card(&[("Song.mxprj", at(100, 5))]));
    c.records = vec![record("/Users/a/Song.mxprj", "Song.mxprj", at(100, 5))];
    c.open = Some(format!("{DIR}/Song.mxprj"));
    let p = c.plan();
    assert_eq!(moves(&p), [send("/Users/a/Song.mxprj", "Song (Desktop).mxprj")]);
    assert_eq!(p.steps[0].leave, Some((format!("{DIR}/Song.mxprj"), at(100, 5))), "the one left there doesn't come back unchanged");
}

#[test]
fn a_project_made_on_the_maschine_comes_back_to_the_projects_folder() {
    let mut c = Case::new(
        Vec::new(),
        card(&[("Jam.mxprj", at(50, 3)), ("Old.mxprj", at(60, 4)), ("Song.mxprj", at(70, 4)), ("notes.txt", at(1, 1))]),
    );
    c.left = vec![(format!("{DIR}/Old.mxprj"), at(60, 4))];
    c.files.insert(PathBuf::from("/Users/a/Maschine 3/Projects/Song.mxprj"));
    let p = c.plan();
    assert_eq!(
        moves(&p),
        [
            fetch("Jam.mxprj", "/Users/a/Maschine 3/Projects/Jam.mxprj"),
            fetch("Song.mxprj", "/Users/a/Maschine 3/Projects/Song (Maschine+).mxprj"),
        ],
        "one left there unchanged stays; a name taken on the desktop goes beside"
    );
}

#[test]
fn a_project_already_on_both_is_remembered_not_copied() {
    let c = Case::new(vec![desk("/Users/a/Song.mxprj", at(100, 5))], card(&[("Song.mxprj", at(100, 5))]));
    let p = c.plan();
    assert!(p.steps.is_empty(), "{:?}", moves(&p));
    assert_eq!(p.keep, [record("/Users/a/Song.mxprj", "Song.mxprj", at(100, 5))]);
}

#[test]
fn a_project_gone_from_the_card_is_sent_again() {
    let mut c = Case::new(vec![desk("/Users/a/Song.mxprj", at(100, 5))], Listing::new());
    c.records = vec![record("/Users/a/Song.mxprj", "Song.mxprj", at(100, 5))];
    assert_eq!(moves(&c.plan()), [send("/Users/a/Song.mxprj", "Song.mxprj")]);
}

#[test]
fn a_full_path_goes_under_from_desktop() {
    assert_eq!(from_desktop("/Users/a/k.wav").as_deref(), Some("DECKARD/From Desktop/Users/a/k.wav"));
    assert_eq!(from_desktop(r"C:\x\k.wav").as_deref(), Some("DECKARD/From Desktop/C/x/k.wav"));
    assert_eq!(from_desktop("k.wav"), None);
}

#[test]
fn a_card_path_comes_back_under_from_maschine() {
    let user = Path::new("/Users/a/Maschine 3");
    assert_eq!(
        from_maschine("/run/media/mmcblk0p1/Native Instruments/Maschine 3/Recordings/r1.wav", user),
        Some((
            "Native Instruments/Maschine 3/Recordings/r1.wav".to_string(),
            user.join("From Maschine+/Native Instruments/Maschine 3/Recordings/r1.wav")
        ))
    );
    assert_eq!(from_maschine("/Users/a/k.wav", user), None);
    let _ = BTreeMap::<String, Stamp>::new();
}

#[test]
fn a_stick_path_comes_back_under_from_maschine() {
    let user = Path::new("/Users/a/Maschine 3");
    assert_eq!(
        from_maschine("/data/deckard/files/Native Instruments/Utopia/k.wav", user),
        Some(("USB stick/Native Instruments/Utopia/k.wav".into(), user.join("From Maschine+/USB stick/Native Instruments/Utopia/k.wav")))
    );
}

/// A project open in DECKARD here isn't replaced by the Maschine+'s: its edits may not be
/// in its file yet. It waits; once it's saved here too, each goes beside the other.
#[test]
fn the_project_open_here_is_never_replaced() {
    let mut c = Case::new(vec![desk("/Users/a/Song.mxprj", at(100, 5))], card(&[("Song.mxprj", at(120, 9))]));
    c.records = vec![record("/Users/a/Song.mxprj", "Song.mxprj", at(100, 5))];
    c.open_here = Some("/Users/a/Song.mxprj".into());
    let p = c.plan();
    assert_eq!((moves(&p), &p.keep, &p.waiting), (Vec::new(), &c.records, &vec![PathBuf::from("/Users/a/Song.mxprj")]));
    c.desk[0].at = at(101, 12);
    let p = c.plan();
    assert!(p.waiting.is_empty());
    assert_eq!(moves(&p)[0], fetch("Song.mxprj", "/Users/a/Song (Maschine+).mxprj"));
}
