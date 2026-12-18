//! A sync, run off the UI thread: what's on both sides looked at, what to copy worked
//! out (src/plus/plan.rs), the free space checked, then projects brought back and
//! everything chosen sent. Progress and Cancel go through [`Progress`].

use super::card::{Card, Tally, stamp, walk};
use super::desk::{self, Kind, Library, ProjectFiles, UserFolder};
use super::plan::{self, Desk, Inputs, Listing, Move, Record, Stamp};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// What the person chose, and what the last sync left.
#[derive(Clone, Debug, Default)]
pub(crate) struct Choice {
    /// The user folders, Maschine's first.
    pub folders: Vec<UserFolder>,
    /// The kinds of their files to send (projects are picked one by one).
    pub kinds: Vec<Kind>,
    /// NI's pictures folder, to send.
    pub pictures: Option<PathBuf>,
    /// The desktop's libraries, and the names of those to send.
    pub libraries: Vec<Library>,
    pub chosen_libraries: Vec<String>,
    pub projects: Vec<Desk>,
    /// Linux plug-in bundles to send.
    pub plugins: Vec<PathBuf>,
    pub records: Vec<Record>,
    pub left: Vec<(String, Stamp)>,
}

#[derive(Default)]
pub(crate) struct Progress {
    pub tally: Tally,
    pub files_done: AtomicUsize,
    pub files_total: AtomicUsize,
    pub bytes_total: AtomicU64,
    /// What it's doing.
    pub now: Mutex<String>,
}

impl Progress {
    fn say(&self, what: impl Into<String>) {
        *self.now.lock().unwrap() = what.into();
    }

    fn cancelled(&self) -> bool {
        self.tally.cancel.load(Ordering::Relaxed)
    }
}

/// How it went: the records and left files to remember for the next sync.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    pub records: Vec<Record>,
    pub left: Vec<(String, Stamp)>,
    pub copied: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

/// Where on the card a path's listing comes from (its first two folders), so each is
/// listed once.
fn listing_root(card: &str) -> String {
    card.splitn(3, '/').take(2).collect::<Vec<_>>().join("/")
}

/// A card's listings, each fetched once.
struct Listings<'a> {
    card: &'a dyn Card,
    got: HashMap<String, Listing>,
}

impl Listings<'_> {
    fn stamp(&mut self, path: &str) -> Option<Stamp> {
        let root = listing_root(path);
        let card = self.card;
        self.got.entry(root.clone()).or_insert_with(|| card.list(&root).unwrap_or_default()).get(path).copied()
    }
}

pub(crate) fn run(card: &dyn Card, c: &Choice, files: &mut dyn ProjectFiles, p: &Progress) -> Outcome {
    let mut out = Outcome { left: c.left.clone(), ..Outcome::default() };
    p.say("Looking at the Maschine+…");
    let open = card.open();
    let projects = match plan_projects(card, c, &c.projects, open.as_deref()) {
        Ok(projects) => projects,
        Err(e) => {
            out.records = c.records.clone();
            out.errors.push(e);
            return out;
        }
    };
    out.records = projects.keep.clone();

    // Everything else to send: the sent projects' samples, Maschine content, libraries, plug-ins.
    p.say("Comparing…");
    let mut sends: BTreeMap<String, (PathBuf, Stamp)> = BTreeMap::new();
    let mut add = |from: PathBuf, to: String, s: Stamp| {
        sends.entry(to).or_insert((from, s));
    };
    let sending: Vec<&PathBuf> =
        projects.steps.iter().filter_map(|s| if let Move::Send { from, .. } = &s.mv { Some(from) } else { None }).collect();
    for (i, from) in sending.iter().enumerate() {
        if p.cancelled() {
            break;
        }
        p.say(format!(
            "Finding the samples of {} ({} of {})",
            from.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned()),
            i + 1,
            sending.len()
        ));
        for (f, to) in desk::needs(files, from, &c.folders, &c.libraries).0 {
            if let Ok(m) = std::fs::metadata(&f) {
                add(f, to, stamp(&m));
            }
        }
    }
    let chosen: Vec<_> = desk::user_files(&c.folders).into_iter().filter(|(_, _, _, k)| c.kinds.contains(k)).collect();
    let items: Vec<&PathBuf> = chosen.iter().map(|(f, ..)| f).filter(|f| names_samples(f)).collect();
    for (i, f) in items.iter().enumerate() {
        if p.cancelled() {
            break;
        }
        p.say(format!("Finding the samples of {} ({} of {})", name(&f.to_string_lossy()), i + 1, items.len()));
        for (f, to) in desk::needs(files, f, &c.folders, &c.libraries).0 {
            if let Ok(m) = std::fs::metadata(&f) {
                add(f, to, stamp(&m));
            }
        }
    }
    for (f, to, s, _) in chosen {
        add(f, to, s);
    }
    if let Some(dir) = &c.pictures {
        for (f, to, s) in desk::pictures(dir) {
            add(f, to, s);
        }
    }
    for l in c.libraries.iter().filter(|l| c.chosen_libraries.contains(&l.name) && !l.built_in()) {
        let mut found = Listing::new();
        walk(&l.path, &l.path, &mut found);
        // (One the Maschine+ downloaded has the same files with other times.)
        let there = card.list(&l.card()).unwrap_or_default();
        found.retain(|rel, s| there.get(&format!("{}/{rel}", l.card())).is_none_or(|t| t.size != s.size));
        for (rel, s) in found {
            add(l.path.join(&rel), format!("{}/{rel}", l.card()), s);
        }
    }
    for b in &c.plugins {
        for (f, to, s) in desk::plugin_files(b) {
            add(f, to, s);
        }
    }
    p.say("Comparing with what's on the Maschine+…");
    let mut listings = Listings { card, got: HashMap::new() };
    let ours: Listing = sends.iter().map(|(to, (_, s))| (to.clone(), *s)).collect();
    let theirs: Listing = ours.keys().filter_map(|to| Some((to.clone(), listings.stamp(to)?))).collect();
    let changed = plan::differing(&ours, &theirs);
    sends.retain(|to, _| changed.binary_search(to).is_ok());

    let step_bytes = |m: &Move, s: Stamp| match m {
        Move::Send { .. } => s.size,
        Move::Fetch { .. } => 0,
    };
    let needed: u64 =
        sends.values().map(|(_, s)| s.size).sum::<u64>() + projects.steps.iter().map(|s| step_bytes(&s.mv, s.record.at)).sum::<u64>();
    match card.space() {
        Ok((free, _)) if needed > free => {
            out.records = c.records.clone();
            out.errors.push(format!(
                "Nothing was copied: what's ticked needs {} but the card has {} free. Untick some libraries, or use a larger card",
                bytes(needed),
                bytes(free)
            ));
            return out;
        }
        Err(e) => {
            out.records = c.records.clone();
            out.errors.push(e);
            return out;
        }
        _ => {}
    }
    p.files_total.store(projects.steps.len() + sends.len(), Ordering::Relaxed);
    let fetched: u64 = projects.steps.iter().filter(|s| matches!(s.mv, Move::Fetch { .. })).map(|s| s.record.at.size).sum();
    p.bytes_total.store(needed + fetched, Ordering::Relaxed);

    // Back first, then sent.
    let done = |ok: Result<(), String>, out: &mut Outcome| match ok {
        Ok(()) => {
            out.copied += 1;
            p.files_done.fetch_add(1, Ordering::Relaxed);
            true
        }
        Err(e) => {
            if !p.cancelled() {
                out.errors.push(e);
            }
            false
        }
    };
    let (fetches, sent): (Vec<_>, Vec<_>) = projects.steps.into_iter().partition(|s| matches!(s.mv, Move::Fetch { .. }));
    // Something new on the card: the Maschine+ looks again, so its browser shows it.
    let mut new = false;
    for step in fetches.into_iter().chain(sent) {
        if p.cancelled() {
            out.records.extend(step.old);
            continue;
        }
        let ok = match &step.mv {
            Move::Fetch { card: path, to } => {
                p.say(format!("Bringing back {}", name(path)));
                card.fetch(path, to, step.record.at.modified, &p.tally)
            }
            Move::Send { from, card: path } => {
                p.say(format!("Sending {}", name(path)));
                card.send(from, path, step.record.at.modified, &p.tally)
            }
        };
        if done(ok, &mut out) {
            new |= matches!(step.mv, Move::Send { .. });
            if let Move::Fetch { to, .. } = &step.mv {
                let user = c.folders.first().map_or_else(PathBuf::new, |f| f.path.clone());
                recordings(card, files, to, &user, &mut listings, p, &mut out);
            }
            out.records.push(step.record);
            out.left.extend(step.leave);
        } else {
            out.records.extend(step.old);
        }
    }
    for (to, (from, s)) in sends {
        if p.cancelled() {
            break;
        }
        p.say(format!("Sending {}", name(&to)));
        let ok = card.send(&from, &to, s.modified, &p.tally);
        new |= done(ok, &mut out);
    }
    out.cancelled = p.cancelled();
    if new {
        card.rescan();
    }
    p.say(if out.cancelled { "Cancelled" } else { "Done" });
    out
}

/// The samples a project brought back recorded on the Maschine+: into Maschine's user
/// folder's `From Maschine+` (where playback looks for them), if not there yet.
fn recordings(
    card: &dyn Card,
    files: &mut dyn ProjectFiles,
    project: &Path,
    user: &Path,
    listings: &mut Listings,
    p: &Progress,
    out: &mut Outcome,
) {
    for r in files.refs(project) {
        let Some((path, to)) = plan::from_maschine(&r.path, user) else { continue };
        if to.exists() || p.cancelled() {
            continue;
        }
        let modified = listings.stamp(&path).map_or(0, |s| s.modified);
        p.files_total.fetch_add(1, Ordering::Relaxed);
        match card.fetch(&path, &to, modified, &p.tally) {
            Ok(()) => {
                out.copied += 1;
                p.files_done.fetch_add(1, Ordering::Relaxed);
            }
            Err(e) => out.errors.push(e),
        }
    }
}

fn name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Bytes, for people: "1.2 GB".
pub(crate) fn bytes(n: u64) -> String {
    let n = n as f64;
    if n >= 1e9 {
        format!("{:.1} GB", n / 1e9)
    } else if n >= 1e6 {
        format!("{:.0} MB", n / 1e6)
    } else if n >= 1e3 {
        format!("{:.0} KB", n / 1e3)
    } else {
        format!("{n} bytes")
    }
}

/// What the window shows before a sync.
#[derive(Debug, Default, Clone)]
pub(crate) struct Survey {
    /// Projects that would come back (paths on the card).
    pub coming_back: Vec<String>,
    /// Per desktop project, the libraries it uses that are neither on the card nor chosen.
    pub needs: BTreeMap<PathBuf, Vec<String>>,
    /// The user folders' files by kind: (kind, how many, bytes).
    pub kinds: Vec<(Kind, usize, u64)>,
    /// NI's pictures folder's size.
    pub pictures: u64,
    /// Free and total bytes on the card.
    pub space: (u64, u64),
    /// The library folders on the card.
    pub on_card: Vec<String>,
    pub open: Option<String>,
}

pub(crate) fn survey(card: &dyn Card, c: &Choice, files: &mut dyn ProjectFiles) -> Result<Survey, String> {
    let space = card.space()?;
    let on_card = card.folders("Native Instruments")?;
    let open = card.open();
    let none: Vec<Desk> = c.projects.iter().map(|d| Desk { chosen: false, ..d.clone() }).collect();
    let back = plan_projects(card, c, &none, open.as_deref())?;
    let coming_back = back
        .steps
        .iter()
        .filter_map(|s| match &s.mv {
            Move::Fetch { card, .. } => Some(card.clone()),
            Move::Send { .. } => None,
        })
        .collect();
    let mut needs = BTreeMap::new();
    for d in &c.projects {
        let libs: Vec<String> = desk::needs(files, &d.path, &c.folders, &c.libraries)
            .1
            .into_iter()
            .filter(|l| !c.chosen_libraries.contains(l) && !c.libraries.iter().any(|x| x.name == *l && x.is_there(&on_card)))
            .collect();
        if !libs.is_empty() {
            needs.insert(d.path.clone(), libs);
        }
    }
    let mut kinds: Vec<(Kind, usize, u64)> = Kind::FILES.iter().map(|&k| (k, 0, 0)).collect();
    for (_, _, s, k) in desk::user_files(&c.folders) {
        if let Some(e) = kinds.iter_mut().find(|e| e.0 == k) {
            e.1 += 1;
            e.2 += s.size;
        }
    }
    let pictures = c.pictures.as_deref().map_or(0, desk::size);
    Ok(Survey { coming_back, needs, kinds, pictures, space, on_card, open })
}

/// The projects' copies for every user folder that keeps projects: each planned against
/// its own Projects folder on both sides, with the records and left files under it.
fn plan_projects(card: &dyn Card, c: &Choice, desk: &[Desk], open: Option<&str>) -> Result<plan::Projects, String> {
    let mut all = plan::Projects::default();
    let exists = |p: &Path| p.exists();
    for (n, f) in c.folders.iter().enumerate().filter(|(_, f)| f.has_projects()) {
        let card_dir = format!("{}/Projects", f.card);
        let under = |p: &str| p.starts_with(&format!("{card_dir}/"));
        // Maschine's own folder is listed even when it isn't there yet; the others only
        // when the card has them.
        let listing = match card.list(&card_dir) {
            Ok(l) => l,
            Err(e) if n == 0 => return Err(e),
            Err(_) => Listing::new(),
        };
        // A project synced before stays where it went; a new one goes with its folder.
        let goes_here = |d: &Desk| match c.records.iter().find(|r| r.desktop == d.path) {
            Some(r) => under(&r.card),
            None => desk::folder_of(&c.folders, &d.path) == Some(f),
        };
        let mine: Vec<Desk> = desk.iter().filter(|d| goes_here(d)).cloned().collect();
        let records: Vec<Record> = c.records.iter().filter(|r| under(&r.card)).cloned().collect();
        let left: Vec<(String, Stamp)> = c.left.iter().filter(|(l, _)| under(l)).cloned().collect();
        let home = f.path.join("Projects");
        let p = plan::projects(&Inputs {
            records: &records,
            left: &left,
            desk: &mine,
            card: &listing,
            open,
            home: &home,
            card_dir: &card_dir,
            exists: &exists,
        });
        all.steps.extend(p.steps);
        all.keep.extend(p.keep);
    }
    // Records under no user folder's Projects (none expected) are kept as they were.
    all.keep.extend(c.records.iter().filter(|r| !c.folders.iter().any(|f| r.card.starts_with(&format!("{}/Projects/", f.card)))).cloned());
    Ok(all)
}

/// A Maschine file that names samples: a group or a sound.
fn names_samples(f: &Path) -> bool {
    f.extension().is_some_and(|x| x.eq_ignore_ascii_case("mxgrp") || x.eq_ignore_ascii_case("mxsnd"))
}
