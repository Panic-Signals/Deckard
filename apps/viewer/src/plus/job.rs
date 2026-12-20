//! A sync, run off the UI thread: what's on both sides looked at, what to copy worked
//! out (src/plus/plan.rs), the free space checked, then projects brought back and
//! everything chosen sent. Progress and Cancel go through [`Progress`].

use super::batch::{self, Outgoing};
use super::card::{Card, STICK, Tally, named, stamp, walk};
use super::desk::{self, Kind, Library, ProjectFiles, Shelf, UserFolder};
use super::places::Places;
use super::plan::{self, Desk, Inputs, Listing, Move, Past, Record, Stamp};
use super::store::Store;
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
    /// New libraries, pictures and plug-ins to the SD card, not the stick.
    pub libraries_to_card: bool,
    /// Folders of the person's own samples to send.
    pub sample_folders: Vec<PathBuf>,
    pub projects: Vec<Desk>,
    /// Linux plug-in bundles to send.
    pub plugins: Vec<PathBuf>,
    /// The project open in DECKARD here.
    pub open_here: Option<PathBuf>,
    pub records: Vec<Record>,
    pub left: Vec<(String, Stamp)>,
}

impl Choice {
    /// With what the last sync with this card left, of `cards`.
    pub(crate) fn since(mut self, card: &dyn Card, cards: &BTreeMap<String, Past>) -> Result<Choice, String> {
        let past = Store::past(cards, card.id()?.as_deref());
        (self.records, self.left) = (past.records, past.left);
        Ok(self)
    }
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
    /// The card they're of; none: it wasn't got to, and what's remembered stays.
    pub card: Option<String>,
    pub records: Vec<Record>,
    pub left: Vec<(String, Stamp)>,
    pub copied: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

/// Where a path's listing comes from (its first two folders on the card or the stick), so each is
/// listed once.
fn listing_root(card: &str) -> String {
    let folders = if card.starts_with(STICK) { 3 } else { 2 };
    card.splitn(folders + 1, '/').take(folders).collect::<Vec<_>>().join("/")
}

/// A card's listings, each fetched once.
struct Listings<'a> {
    card: &'a dyn Card,
    got: HashMap<String, Listing>,
}

impl Listings<'_> {
    fn stamp(&mut self, path: &str) -> Result<Option<Stamp>, String> {
        let root = listing_root(path);
        if !self.got.contains_key(&root) {
            self.got.insert(root.clone(), self.card.list(&root)?);
        }
        Ok(self.got[&root].get(path).copied())
    }
}

/// What a sync copies, worked out with nothing copied yet ([`prepare`]).
pub(crate) struct Prepared {
    projects: plan::Projects,
    /// By where it goes: the file here, and its size and date.
    sends: BTreeMap<String, (PathBuf, Stamp)>,
    /// Free bytes on the stick (0: there's none) and on the card.
    free: (u64, u64),
}

/// What a sync would copy, for people.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Totals {
    /// Files sent, and projects brought back.
    pub send: usize,
    pub back: usize,
    pub bytes: u64,
    /// It's more than there's room for: what it says.
    pub refused: Option<String>,
}

impl Prepared {
    /// Bytes for the stick, for the card, and brought back.
    fn sizes(&self) -> (u64, u64, u64) {
        let (mut stick, mut to_card, mut back) = (0, 0, 0);
        for (to, (_, s)) in &self.sends {
            *(if to.starts_with(STICK) { &mut stick } else { &mut to_card }) += s.size;
        }
        for s in &self.projects.steps {
            *(if matches!(s.mv, Move::Fetch { .. }) { &mut back } else { &mut to_card }) += s.record.at.size;
        }
        (stick, to_card, back)
    }

    pub(crate) fn totals(&self) -> Totals {
        let (stick, to_card, bytes_back) = self.sizes();
        let full = if stick > self.free.0 {
            Some(("USB stick", stick, self.free.0, "send new ones to the SD card"))
        } else if to_card > self.free.1 {
            Some(("SD card", to_card, self.free.1, "use a larger card"))
        } else {
            None
        };
        let back = self.projects.steps.iter().filter(|s| matches!(s.mv, Move::Fetch { .. })).count();
        Totals {
            send: self.sends.len() + self.projects.steps.len() - back,
            back,
            bytes: stick + to_card + bytes_back,
            refused: full.map(|(place, needs, free, or)| {
                format!(
                    "what's ticked needs {} on the {place}, which has {} free. Untick some libraries, or {or}",
                    bytes(needs),
                    bytes(free)
                )
            }),
        }
    }
}

/// Work out what a sync copies: both sides looked at and compared.
pub(crate) fn prepare(card: &dyn Card, c: &Choice, files: &mut dyn ProjectFiles, p: &Progress) -> Result<Prepared, String> {
    p.say("Looking at the Maschine+…");
    let open = card.open();
    let projects = plan_projects(card, c, &c.projects, open.as_deref())?;
    let places = Places::look(card)?;

    // Everything else to send: the sent projects' samples, Maschine content, libraries, plug-ins.
    p.say("Comparing…");
    let mut sends: BTreeMap<String, (PathBuf, Stamp)> = BTreeMap::new();
    let mut add = |from: PathBuf, to: String, s: Stamp| {
        sends.entry(to).or_insert((from, s));
    };
    // (Those already there too: their samples may not be.)
    let sending: Vec<&PathBuf> = c.projects.iter().filter(|d| d.chosen).map(|d| &d.path).collect();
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
        for (f, to) in desk::needs(files, from, &c.folders, &c.libraries).send {
            if let Ok(m) = std::fs::metadata(&f) {
                add(f, places.sample(to, c.libraries_to_card), stamp(&m));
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
        for (f, to) in desk::needs(files, f, &c.folders, &c.libraries).send {
            if let Ok(m) = std::fs::metadata(&f) {
                add(f, places.sample(to, c.libraries_to_card), stamp(&m));
            }
        }
    }
    for (f, to, s, _) in chosen {
        add(f, to, s);
    }
    for folder in &c.sample_folders {
        for (f, to, s) in desk::sample_files(folder, &c.folders) {
            add(f, places.sample(to, c.libraries_to_card), s);
        }
    }
    if let Some(dir) = &c.pictures {
        for (f, to, s) in desk::pictures(dir) {
            add(f, places.path(&to, c.libraries_to_card), s);
        }
    }
    for l in c.libraries.iter().filter(|l| c.chosen_libraries.contains(&l.name) && !l.built_in() && l.shelf != Shelf::None) {
        let mut found = Listing::new();
        walk(&l.path, &l.path, &mut found);
        // (One the Maschine+ downloaded has the same files with other times.)
        let to = places.path(&l.card(), c.libraries_to_card);
        let there = card.list(&to)?;
        found.retain(|rel, s| there.get(&format!("{to}/{rel}")).is_none_or(|t| t.size != s.size));
        for (rel, s) in found {
            add(l.path.join(&rel), format!("{to}/{rel}"), s);
        }
    }
    for b in &c.plugins {
        for (f, to, s) in desk::plugin_files(b) {
            add(f, places.path(&to, c.libraries_to_card), s);
        }
    }
    p.say("Comparing with what's on the Maschine+…");
    let mut listings = Listings { card, got: HashMap::new() };
    let ours: Listing = sends.iter().map(|(to, (_, s))| (to.clone(), *s)).collect();
    let mut theirs = Listing::new();
    for to in ours.keys() {
        if let Some(s) = listings.stamp(to)? {
            theirs.insert(to.clone(), s);
        }
    }
    let changed = plan::differing(&ours, &theirs);
    sends.retain(|to, _| changed.binary_search(to).is_ok());

    let (card_free, _) = card.space()?;
    Ok(Prepared { projects, sends, free: (places.stick.map_or(0, |s| s.0), card_free) })
}

/// [`run`], with what the last sync with this card left taken from `cards`.
pub(crate) fn sync(card: &dyn Card, c: Choice, cards: &BTreeMap<String, Past>, files: &mut dyn ProjectFiles, p: &Progress) -> Outcome {
    match c.since(card, cards).and_then(|c| Ok((c, named(card)?))) {
        Ok((c, id)) => Outcome { card: Some(id), ..run(card, &c, files, p) },
        Err(e) => Outcome { errors: vec![e], ..Outcome::default() },
    }
}

pub(crate) fn run(card: &dyn Card, c: &Choice, files: &mut dyn ProjectFiles, p: &Progress) -> Outcome {
    let mut out = Outcome { left: c.left.clone(), ..Outcome::default() };
    let prepared = prepare(card, c, files, p).and_then(|x| match x.totals() {
        Totals { refused: Some(why), .. } => Err(format!("Nothing was copied: {why}")),
        t => Ok((x, t)),
    });
    let (Prepared { projects, sends, .. }, totals) = match prepared {
        Ok(x) => x,
        Err(e) => {
            out.records = c.records.clone();
            out.errors.push(e);
            return out;
        }
    };
    out.records = projects.keep;
    for p in &projects.waiting {
        let name = name(&p.to_string_lossy()).to_string();
        out.errors.push(format!("{name} changed on the Maschine+, and it's open here: save and close it, then sync again"));
    }
    let mut listings = Listings { card, got: HashMap::new() };
    p.files_total.store(totals.send + totals.back, Ordering::Relaxed);
    p.bytes_total.store(totals.bytes, Ordering::Relaxed);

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
    let outgoing = sends.into_iter().map(|(path, (from, s))| Outgoing { from, path, modified: s.modified, size: s.size });
    for group in batch::groups(outgoing.collect()) {
        if p.cancelled() {
            break;
        }
        let results = match &group[..] {
            [o] => {
                p.say(format!("Sending {}", name(&o.path)));
                vec![card.send(&o.from, &o.path, o.modified, &p.tally)]
            }
            _ => {
                p.say(format!("Sending {} and {} more", name(&group[0].path), group.len() - 1));
                card.send_many(&group, &p.tally)
            }
        };
        for ok in results {
            new |= done(ok, &mut out);
        }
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
        let modified = listings.stamp(&path).ok().flatten().map_or(0, |s| s.modified);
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
    /// Per desktop project, how many samples go with it, and those not on this computer.
    pub samples: BTreeMap<PathBuf, (usize, Vec<String>)>,
    /// The person's own sample folders: (folder, how many audio files, bytes).
    pub sample_folders: Vec<(PathBuf, usize, u64)>,
    /// The user folders' files by kind: (kind, how many, bytes).
    pub kinds: Vec<(Kind, usize, u64)>,
    /// NI's pictures folder's size.
    pub pictures: u64,
    /// Free and total bytes on the card.
    pub space: (u64, u64),
    /// The stick, and the library folders on it and on the card.
    pub places: Places,
    pub open: Option<String>,
}

pub(crate) fn survey(card: &dyn Card, c: &Choice, files: &mut dyn ProjectFiles) -> Result<Survey, String> {
    let space = card.space()?;
    let places = Places::look(card)?;
    let there = places.there();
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
    let (mut needs, mut samples) = (BTreeMap::new(), BTreeMap::new());
    for d in &c.projects {
        let n = desk::needs(files, &d.path, &c.folders, &c.libraries);
        let libs: Vec<String> = n
            .libraries
            .into_iter()
            .filter(|l| !c.chosen_libraries.contains(l) && !c.libraries.iter().any(|x| x.name == *l && x.is_there(&there)))
            .collect();
        if !libs.is_empty() {
            needs.insert(d.path.clone(), libs);
        }
        samples.insert(d.path.clone(), (n.send.len(), n.missing));
    }
    let sample_folders = c
        .sample_folders
        .iter()
        .map(|f| {
            let files = desk::sample_files(f, &c.folders);
            (f.clone(), files.len(), files.iter().map(|(_, _, s)| s.size).sum())
        })
        .collect();
    let mut kinds: Vec<(Kind, usize, u64)> = Kind::FILES.iter().map(|&k| (k, 0, 0)).collect();
    for (_, _, s, k) in desk::user_files(&c.folders) {
        if let Some(e) = kinds.iter_mut().find(|e| e.0 == k) {
            e.1 += 1;
            e.2 += s.size;
        }
    }
    let pictures = c.pictures.as_deref().map_or(0, desk::size);
    Ok(Survey { coming_back, needs, samples, sample_folders, kinds, pictures, space, places, open })
}

/// The projects' copies for every user folder that keeps projects: each planned against
/// its own Projects folder on both sides, with the records and left files under it.
fn plan_projects(card: &dyn Card, c: &Choice, desk: &[Desk], open: Option<&str>) -> Result<plan::Projects, String> {
    let mut all = plan::Projects::default();
    let exists = |p: &Path| p.exists();
    // (By the name the desktop's projects have it under.)
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let open_here = c.open_here.as_deref().map(|open| {
        let (open, known) = (real(open), c.records.iter().map(|r| &r.desktop).chain(desk.iter().map(|d| &d.path)));
        known.into_iter().find(|p| real(p) == open).cloned().unwrap_or(open)
    });
    for f in c.folders.iter().filter(|f| f.has_projects()) {
        let card_dir = format!("{}/Projects", f.card);
        let under = |p: &str| p.starts_with(&format!("{card_dir}/"));
        // (One that isn't there yet is empty. One that can't be listed isn't: what changed
        // in it would be sent over.)
        let listing = card.list(&card_dir)?;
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
            open_here: open_here.as_deref(),
            home: &home,
            card_dir: &card_dir,
            exists: &exists,
        });
        all.steps.extend(p.steps);
        all.keep.extend(p.keep);
        all.waiting.extend(p.waiting);
    }
    // Records under no user folder's Projects (none expected) are kept as they were.
    all.keep.extend(c.records.iter().filter(|r| !c.folders.iter().any(|f| r.card.starts_with(&format!("{}/Projects/", f.card)))).cloned());
    Ok(all)
}

/// A Maschine file that names samples: a group or a sound.
fn names_samples(f: &Path) -> bool {
    f.extension().is_some_and(|x| x.eq_ignore_ascii_case("mxgrp") || x.eq_ignore_ascii_case("mxsnd"))
}
