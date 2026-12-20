//! What a sync copies, worked out without touching a file.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A file's size and modified time (seconds).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub size: u64,
    pub modified: u64,
}

/// Files by path (relative, with `/`s), with their stamps.
pub(crate) type Listing = BTreeMap<String, Stamp>;

/// The paths of `from` missing in `to` or different there.
pub(crate) fn differing(from: &Listing, to: &Listing) -> Vec<String> {
    from.iter().filter(|(p, s)| to.get(*p) != Some(s)).map(|(p, _)| p.clone()).collect()
}

/// A project as the last sync left it: the same file on both sides.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Record {
    pub desktop: PathBuf,
    pub card: String,
    pub at: Stamp,
}

/// What the last sync left with one card.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Past {
    pub records: Vec<Record>,
    /// The card's projects left there, as they were.
    pub left: Vec<(String, Stamp)>,
}

/// A project on the desktop.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Desk {
    pub path: PathBuf,
    pub at: Stamp,
    pub chosen: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Move {
    Fetch { card: String, to: PathBuf },
    Send { from: PathBuf, card: String },
}

/// One copy, what's remembered when it's done (in place of `old`), and a card file it
/// leaves behind.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Step {
    pub mv: Move,
    pub record: Record,
    pub old: Option<Record>,
    pub leave: Option<(String, Stamp)>,
}

pub(crate) struct Inputs<'a> {
    pub records: &'a [Record],
    pub left: &'a [(String, Stamp)],
    pub desk: &'a [Desk],
    pub card: &'a Listing,
    /// The project open on the Maschine+, and the one open here.
    pub open: Option<&'a str>,
    pub open_here: Option<&'a Path>,
    pub home: &'a Path,
    pub card_dir: &'a str,
    pub exists: &'a dyn Fn(&Path) -> bool,
}

/// The projects' copies, those coming back first; and the records no copy changes.
#[derive(Debug, Default)]
pub(crate) struct Projects {
    pub steps: Vec<Step>,
    pub keep: Vec<Record>,
    /// Projects changed on the Maschine+ that wait: they're open here.
    pub waiting: Vec<PathBuf>,
}

/// The rules (the design's "Projects in both directions"):
///
/// - Coming back, first. A project changed on the Maschine+ since the last sync replaces
///   the desktop's, unless the desktop's changed too: then it comes back beside it, as
///   "<name> (Maschine+)", and the desktop's goes beside the card's, as "<name> (Desktop)".
///   One open in DECKARD here waits for the next sync: its edits aren't in the file yet.
///   One the desktop doesn't know (made there, or left there and changed since) comes
///   back to `home`; one already on both sides alike is only remembered.
/// - Sending, the chosen ones. Changed only on the desktop, it replaces the card's, but
///   never the project open on the Maschine+: that one goes beside as "(Desktop)". New
///   to the card, it is `<card_dir>/<name>`, or "<name> (2)" and on when that's taken.
pub(crate) fn projects(i: &Inputs) -> Projects {
    use std::collections::BTreeSet;
    let mut out = Projects::default();
    let mut records: Vec<Record> = i.records.to_vec();
    let desk_at = |p: &Path| i.desk.iter().find(|d| d.path == p).map(|d| d.at);
    let mut card_taken: BTreeSet<String> = i.card.keys().cloned().collect();
    let mut desk_taken: BTreeSet<PathBuf> = BTreeSet::new();
    // Desktop projects whose card side came back beside them: (desktop, card).
    let mut split: Vec<(PathBuf, String)> = Vec::new();
    let is_project = |p: &str| p.to_ascii_lowercase().ends_with(".mxprj");

    for (card, &now) in i.card.iter().filter(|(p, _)| is_project(p)) {
        let fetch = |to: PathBuf, old: Option<Record>| Step {
            mv: Move::Fetch { card: card.clone(), to: to.clone() },
            record: Record { desktop: to, card: card.clone(), at: now },
            old,
            leave: None,
        };
        if let Some(n) = records.iter().position(|r| &r.card == card) {
            if now == records[n].at {
                continue;
            }
            let changed_here = desk_at(&records[n].desktop).is_some_and(|d| d != records[n].at);
            if !changed_here && i.open_here == Some(records[n].desktop.as_path()) {
                out.waiting.push(records[n].desktop.clone());
                continue;
            }
            let r = records.remove(n);
            if changed_here {
                let to = beside(&r.desktop, "Maschine+", &|p| (i.exists)(p) || desk_taken.contains(p));
                desk_taken.insert(to.clone());
                split.push((r.desktop.clone(), r.card.clone()));
                out.steps.push(fetch(to, None));
            } else {
                desk_taken.insert(r.desktop.clone());
                out.steps.push(fetch(r.desktop.clone(), Some(r)));
            }
            continue;
        }
        if i.left.iter().any(|(p, s)| p == card && *s == now) {
            continue;
        }
        let name = card.rsplit('/').next().unwrap_or(card);
        let alike = i.desk.iter().find(|d| {
            d.at == now && d.path.file_name().is_some_and(|f| f.to_string_lossy() == name) && !records.iter().any(|r| r.desktop == d.path)
        });
        if let Some(d) = alike {
            records.push(Record { desktop: d.path.clone(), card: card.clone(), at: now });
            continue;
        }
        let plain = i.home.join(name);
        let taken = |p: &Path| (i.exists)(p) || desk_taken.contains(p);
        let to = if taken(&plain) { beside(&plain, "Maschine+", &taken) } else { plain };
        desk_taken.insert(to.clone());
        out.steps.push(fetch(to, None));
    }

    for d in i.desk.iter().filter(|d| d.chosen && !desk_taken.contains(&d.path)) {
        let send = |card: String, old: Option<Record>, leave: Option<(String, Stamp)>| Step {
            mv: Move::Send { from: d.path.clone(), card: card.clone() },
            record: Record { desktop: d.path.clone(), card, at: d.at },
            old,
            leave,
        };
        if let Some((_, card)) = split.iter().find(|(p, _)| p == &d.path) {
            let to = beside_card(card, "Desktop", &card_taken);
            card_taken.insert(to.clone());
            out.steps.push(send(to, None, None));
            continue;
        }
        let Some(n) = records.iter().position(|r| r.desktop == d.path) else {
            let file = d.path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            let card = numbered(&format!("{}/{file}", i.card_dir), &card_taken);
            card_taken.insert(card.clone());
            out.steps.push(send(card, None, None));
            continue;
        };
        let r = records.remove(n);
        match i.card.get(&r.card).copied() {
            Some(_) if d.at == r.at => records.push(r),
            Some(now) if i.open == Some(r.card.as_str()) => {
                let to = beside_card(&r.card, "Desktop", &card_taken);
                card_taken.insert(to.clone());
                let leave = Some((r.card.clone(), now));
                out.steps.push(send(to, Some(r), leave));
            }
            _ => out.steps.push(send(r.card.clone(), Some(r), None)),
        }
    }
    out.keep = records;
    out
}

/// `path` as "<stem> (<tag>).<ext>", then " (2)" and on until `taken` says no.
fn beside(path: &Path, tag: &str, taken: &dyn Fn(&Path) -> bool) -> PathBuf {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let dir = path.parent().unwrap_or(Path::new(""));
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{stem} ({tag}){ext}") } else { format!("{stem} ({tag}) ({n}){ext}") }))
        .find(|p| !taken(p))
        .unwrap()
}

fn beside_card(card: &str, tag: &str, taken: &std::collections::BTreeSet<String>) -> String {
    slashed(&beside(Path::new(card), tag, &|p| taken.contains(&slashed(p))))
}

/// `card`, or "<stem> (2).<ext>" and on, the first not `taken`.
fn numbered(card: &str, taken: &std::collections::BTreeSet<String>) -> String {
    if !taken.contains(card) {
        return card.to_string();
    }
    let (stem, ext) = card.rsplit_once('.').map_or((card, String::new()), |(s, e)| (s, format!(".{e}")));
    (2..).map(|n| format!("{stem} ({n}){ext}")).find(|c| !taken.contains(c)).unwrap()
}

fn slashed(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/")
}

/// Where a sample a project names by full path goes on the card: under
/// `DECKARD/From Desktop`, its leading `/` dropped and a drive's `C:` as `C`.
pub(crate) fn from_desktop(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let b = path.as_bytes();
    let rest = if b.get(1) == Some(&b':') && b.first().is_some_and(u8::is_ascii_alphabetic) {
        format!("{}{}", &path[..1], &path[2..])
    } else if path.starts_with('/') {
        path.clone()
    } else {
        return None;
    };
    let rest = rest.trim_start_matches('/');
    (!rest.is_empty()).then(|| format!("{FROM_DESKTOP}/{rest}"))
}

pub(crate) const FROM_DESKTOP: &str = "DECKARD/From Desktop";
/// Where the Maschine+'s SD card is mounted there: projects name its samples so.
pub(crate) const CARD_MOUNT: &str = "/run/media/mmcblk0p1/";
/// Where its USB stick keeps files (the drive's `DECKARD_STORAGE`).
pub(crate) const STICK_MOUNT: &str = "/data/deckard/files/";
/// Where samples recorded on the Maschine+ go on the desktop, in Maschine's user folder.
pub(crate) const FROM_MASCHINE: &str = "From Maschine+";

/// A sample a project from the Maschine+ names on its card: its path on the card, and
/// where it goes on the desktop (`<user>/From Maschine+/<path on the card>`).
pub(crate) fn from_maschine(path: &str, user: &Path) -> Option<(String, PathBuf)> {
    let (rest, stick) = match path.strip_prefix(STICK_MOUNT) {
        Some(rest) => (rest, true),
        None => (path.strip_prefix(CARD_MOUNT)?, false),
    };
    let rest = rest.trim_start_matches('/');
    let there = if stick { format!("{}/{rest}", super::card::STICK) } else { rest.to_string() };
    (!rest.is_empty()).then(|| (there.clone(), user.join(FROM_MASCHINE).join(there)))
}
