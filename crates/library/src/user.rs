//! DECKARD's own index, `library.db3` in its settings folder: Maschine's user folders
//! (and library folders added in Preferences), scanned, and every file DECKARD saves,
//! added as it's saved. Maschine files carry their tags ([`mxprj::sound_info`]);
//! samples are listed untagged, a Loop when their name gives a tempo.

use crate::{Item, Kind, Query, Results};
use rusqlite::{Connection, params};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// A folder to index.
#[derive(Debug, Clone, PartialEq)]
pub struct Root {
    pub path: PathBuf,
    /// Listed under Factory (a library folder) rather than User.
    pub factory: bool,
    /// The product its items show (a library folder's).
    pub product: Option<String>,
}

/// Maschine's user folders on this machine: Maschine 3's, and Maschine 2's when there.
pub fn default_roots() -> Vec<Root> {
    let Some(docs) = documents() else { return Vec::new() };
    ["Maschine 3", "Maschine 2"]
        .iter()
        .map(|m| docs.join("Native Instruments").join(m))
        .filter(|p| p.is_dir())
        .map(|path| Root { path, factory: false, product: None })
        .collect()
}

/// The user's Documents folder.
pub fn documents() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
    Some(PathBuf::from(home).join("Documents"))
}

/// Reads a file the index can't read itself (an NKS preset) as the item it lists.
/// A readable but unsupported preset returns `Ok(None)`; a failed read returns an error.
pub type Reader = fn(&Path) -> std::io::Result<Option<Item>>;

pub struct UserIndex {
    pub(crate) db: Connection,
    reader: Option<Reader>,
}

/// Levels of a type are joined by US, types by RS.
const LEVEL: char = '\u{1f}';
const TYPE: char = '\u{1e}';

/// Commits that don't wait for the drive (in WAL, a power cut can lose the last few, never the
/// index): it's rebuilt from the files, and on a slow USB stick (the Maschine+) each commit
/// waiting held up everything else written to it.
fn unhurried(db: &Connection) -> rusqlite::Result<()> {
    db.pragma_update(None, "synchronous", "NORMAL")
}

impl UserIndex {
    pub(super) fn reopen(db: &Path) -> Result<Self, String> {
        let db = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE).map_err(|e| e.to_string())?;
        unhurried(&db).map_err(|e| e.to_string())?;
        Ok(Self { db, reader: None })
    }

    pub fn open(db: &Path) -> Result<UserIndex, String> {
        Self::open_with_busy_timeout(db, None)
    }

    pub(super) fn open_with_busy_timeout(db: &Path, busy_timeout: Option<std::time::Duration>) -> Result<Self, String> {
        let err = |e: rusqlite::Error| format!("{}: {e}", db.display());
        let db = Connection::open(db).map_err(err)?;
        if let Some(timeout) = busy_timeout {
            db.busy_timeout(timeout).map_err(err)?;
        }
        unhurried(&db).map_err(err)?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS items (path TEXT PRIMARY KEY, kind INTEGER NOT NULL, user INTEGER NOT NULL,
                name TEXT NOT NULL, product TEXT, bank TEXT NOT NULL, types TEXT NOT NULL, characters TEXT NOT NULL,
                tempo REAL, author TEXT NOT NULL, mtime INTEGER NOT NULL);
             CREATE TABLE IF NOT EXISTS favorites (path TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS not_favorites (path TEXT PRIMARY KEY);
             CREATE TABLE IF NOT EXISTS item_vendors (path TEXT PRIMARY KEY, vendor TEXT NOT NULL);
             CREATE TRIGGER IF NOT EXISTS reset_item_vendor AFTER INSERT ON items
                 BEGIN DELETE FROM item_vendors WHERE path=NEW.path; END;
             CREATE TRIGGER IF NOT EXISTS delete_item_vendor AFTER DELETE ON items
                 BEGIN DELETE FROM item_vendors WHERE path=OLD.path; END;",
        )
        .map_err(|e| e.to_string())?;
        let version: i64 = db.pragma_query_value(None, "user_version", |r| r.get(0)).map_err(err)?;
        if version == 0 {
            // Older NKS rows compacted the bank chain. Re-read them on the next scan.
            db.execute_batch(
                "BEGIN;
                 UPDATE items SET mtime = -1 WHERE path LIKE '%.nksf' OR path LIKE '%.nksfx';
                 PRAGMA user_version = 1;
                 COMMIT;",
            )
            .map_err(err)?;
        }
        Ok(UserIndex { db, reader: None })
    }

    /// Read NKS presets (`.nksf`, `.nksfx`) in user folders with `reader`. Under a
    /// library folder they're left to NI's index, which lists them with its tags.
    pub fn set_reader(&mut self, reader: Reader) {
        self.reader = Some(reader);
    }

    pub(crate) fn has_reader(&self) -> bool {
        self.reader.is_some()
    }

    /// Bring the index up to date with `roots`: new and changed files read, files no
    /// longer there dropped. Returns how many items the roots hold.
    pub fn scan(&mut self, roots: &[Root]) -> Result<usize, String> {
        let known = self.known_mtimes()?;
        let mut seen = HashSet::new();
        self.db.execute_batch("BEGIN").map_err(|e| e.to_string())?;
        let result = (|| {
            for root in roots.iter().filter(|root| !root.path.as_os_str().is_empty()) {
                let mut files = Vec::new();
                walk(&root.path, &mut files, 0, self.reader.is_some() && !root.factory);
                for f in files {
                    let key = path_text(&f);
                    if known.get(&key) != Some(&mtime(&f)) {
                        self.add_file(&f, root)?;
                    }
                    seen.insert(key);
                }
            }
            // Drop what's gone from under the roots.
            let mut gone = Vec::new();
            {
                let mut st = self.db.prepare("SELECT path FROM items").map_err(|e| e.to_string())?;
                let paths = st.query_map([], |r| r.get::<_, String>(0)).map_err(|e| e.to_string())?;
                for p in paths.flatten() {
                    let under = roots.iter().any(|r| !r.path.as_os_str().is_empty() && Path::new(&p).starts_with(&r.path));
                    if under && !seen.contains(&p) {
                        gone.push(p);
                    }
                }
            }
            for p in gone {
                self.db.execute("DELETE FROM items WHERE path = ?1", [p]).map_err(|e| e.to_string())?;
            }
            Ok(seen.len())
        })();
        match result {
            Ok(n) => {
                self.db.execute_batch("COMMIT").map_err(|e| e.to_string())?;
                Ok(n)
            }
            Err(e) => {
                let _ = self.db.execute_batch("ROLLBACK");
                Err(e)
            }
        }
    }

    /// Every indexed file's modification time, read once per scan.
    pub(crate) fn known_mtimes(&self) -> Result<HashMap<String, i64>, String> {
        let mut st = self
            .db
            .prepare(
                "SELECT path, mtime FROM items i WHERE NOT (
                i.user=1 AND (i.path LIKE '%.nksf' OR i.path LIKE '%.nksfx')
                AND NOT EXISTS (SELECT 1 FROM item_vendors v WHERE v.path=i.path))",
            )
            .map_err(|e| e.to_string())?;
        let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).map_err(|e| e.to_string())?;
        rows.collect::<Result<_, _>>().map_err(|e| e.to_string())
    }

    /// Drop everything under `dir` (a library folder no longer listed).
    pub fn forget(&mut self, dir: &Path) -> Result<(), String> {
        if dir.as_os_str().is_empty() {
            return Ok(());
        }
        let mut st = self.db.prepare("SELECT path FROM items").map_err(|e| e.to_string())?;
        let gone: Vec<String> = st
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .flatten()
            .filter(|p| Path::new(p).starts_with(dir))
            .collect();
        drop(st);
        for p in gone {
            self.db.execute("DELETE FROM items WHERE path = ?1", [p]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Read one file into the index (one DECKARD just saved, or a scan's).
    pub fn add_file(&mut self, path: &Path, root: &Root) -> Result<(), String> {
        if let Some(item) = self.read_item(path, root).map_err(|e| format!("{}: {e}", path.display()))? {
            self.add_entry(&item, mtime(path))?;
        }
        Ok(())
    }

    pub(crate) fn read_item(&self, path: &Path, root: &Root) -> std::io::Result<Option<Item>> {
        let Some(kind) = Kind::of_file(path) else {
            let Some(read) = self.reader.filter(|_| !root.factory && is_preset(path)) else { return Ok(None) };
            return Ok(read(path)?.map(|item| Item { user: true, path: path.to_path_buf(), ..item }));
        };
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut item =
            Item { kind, user: !root.factory, name: stem, path: path.to_path_buf(), product: root.product.clone(), ..Item::default() };
        if Kind::of_extension(path.extension().and_then(|e| e.to_str()).unwrap_or("")).is_some() {
            if let Some(info) = std::fs::read(path).ok().and_then(|b| mxprj::Project::parse(&b).ok().and_then(|p| p.sound_info())) {
                if !info.name.is_empty() {
                    item.name = info.name.clone();
                }
                item.types = info.types();
                item.characters = info.characters();
                item.bank = info.bank.clone();
                item.author = info.author.clone();
                item.tempo = info.prop("\\@tempo").and_then(|t| t.parse().ok()).filter(|t: &f64| *t > 0.0);
            }
        } else {
            item.tempo = crate::names::tempo_in_name(&item.name);
            item.types = sample_types(path, &root.path);
        }
        Ok(Some(item))
    }

    /// Whether `path` is listed as the file is now.
    pub(crate) fn is_current(&self, path: &Path) -> bool {
        self.db
            .query_row("SELECT mtime FROM items WHERE path = ?1", [path_text(path)], |r| r.get::<_, i64>(0))
            .is_ok_and(|at| at == mtime(path))
    }

    /// Put `item` in the index as it is.
    pub fn add_entry(&mut self, item: &Item, mtime: i64) -> Result<(), String> {
        if item.vendor.is_empty() && (!item.user || !is_preset(&item.path)) {
            return Self::write_entry(&self.db, item, mtime);
        }
        // Keep the original table layout readable and writable by older builds.
        // A savepoint also works when called inside a library scan transaction.
        let err = |e: rusqlite::Error| e.to_string();
        let update = self.db.savepoint().map_err(err)?;
        Self::write_entry(&update, item, mtime)?;
        update.execute("INSERT INTO item_vendors VALUES (?1, ?2)", params![path_text(&item.path), item.vendor]).map_err(err)?;
        update.commit().map_err(err)
    }

    fn write_entry(db: &Connection, item: &Item, mtime: i64) -> Result<(), String> {
        let types: Vec<String> = item.types.iter().map(|t| t.join(&LEVEL.to_string())).collect();
        db.execute(
            "INSERT OR REPLACE INTO items VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            params![
                path_text(&item.path),
                kind_index(item.kind),
                item.user,
                item.name,
                item.product,
                item.bank.join(&LEVEL.to_string()),
                types.join(&TYPE.to_string()),
                item.characters.join(&LEVEL.to_string()),
                item.tempo,
                item.author,
                mtime,
            ],
        )
        .map(|_| ())
        .map_err(|e| e.to_string())
    }

    pub fn query(&self, q: &Query) -> Result<Results, String> {
        let favorites = self.favorites();
        let mut st = self
            .db
            .prepare(
                "SELECT path, name, product, bank, types, characters, tempo, author, coalesce(v.vendor, '')
                 FROM items LEFT JOIN item_vendors v USING(path) WHERE kind = ?1 AND user = ?2",
            )
            .map_err(|e| e.to_string())?;
        let rows = st
            .query_map(params![kind_index(q.kind), q.user], |r| {
                let split = |s: String| s.split(LEVEL).filter(|x| !x.is_empty()).map(str::to_string).collect::<Vec<_>>();
                let path = PathBuf::from(r.get::<_, String>(0)?);
                Ok(Item {
                    native_key: None,
                    reaktor_snapshot: None,
                    vendor: r.get(8)?,
                    kind: q.kind,
                    user: q.user,
                    favorite: favorites.contains(&path),
                    path,
                    name: r.get(1)?,
                    product: r.get(2)?,
                    bank: deckard_ni_content::metadata::trim_bank_chain(r.get::<_, String>(3)?.split(LEVEL).map(str::to_owned).collect()),
                    types: r.get::<_, String>(4)?.split(TYPE).map(|t| split(t.to_string())).filter(|t| !t.is_empty()).collect(),
                    characters: split(r.get(5)?),
                    tempo: r.get(6)?,
                    author: r.get(7)?,
                    uuid: None,
                    preview_subpath: None,
                })
            })
            .map_err(|e| e.to_string())?;
        let mut products = std::collections::BTreeSet::new();
        let mut items = Vec::new();
        for row in rows {
            let item = match row {
                Ok(item) => item,
                Err(error @ rusqlite::Error::SqliteFailure(..)) => return Err(error.to_string()),
                Err(_) => continue,
            };
            let matches_facet = (q.products.is_empty()
                || item.product.as_ref().is_some_and(|p| q.products.iter().any(|want| want.eq_ignore_ascii_case(p)))
                || item.bank.first().is_some_and(|p| q.products.iter().any(|want| want.eq_ignore_ascii_case(p))))
                && q.admits_vendor(&item.vendor);
            if matches_facet && let Some(p) = &item.product {
                products.insert(p.clone());
            }
            if (q.product.is_none() || q.product == item.product) && q.admits(&item) {
                items.push(item);
            }
        }
        Ok(Results::of(items, q, products.into_iter().collect()))
    }

    /// Keep a known collision distinct when one vendor is absent from a section.
    pub(crate) fn browser_vendors(&self) -> Vec<(String, String)> {
        let Ok(mut statement) = self
            .db
            .prepare("SELECT DISTINCT product,vendor FROM items JOIN item_vendors USING(path) WHERE product IS NOT NULL AND vendor<>''")
        else {
            return Vec::new();
        };
        statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?))).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }

    pub fn set_favorite(&mut self, path: &Path, on: bool) -> Result<(), String> {
        self.set_favorite_key(&path_text(path), on)
    }

    pub fn set_favorite_key(&mut self, key: &str, on: bool) -> Result<(), String> {
        let (add, remove) = if on { ("favorites", "not_favorites") } else { ("not_favorites", "favorites") };
        let tx = self.db.savepoint().map_err(|e| e.to_string())?;
        tx.execute(&format!("INSERT OR IGNORE INTO {add} VALUES (?1)"), [key]).map_err(|e| e.to_string())?;
        tx.execute(&format!("DELETE FROM {remove} WHERE path = ?1"), [key]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())
    }

    pub fn favorites(&self) -> HashSet<PathBuf> {
        self.paths_in("favorites")
    }

    /// What was taken off the favourites here, which Maschine's may still list.
    pub fn not_favorites(&self) -> HashSet<PathBuf> {
        self.paths_in("not_favorites")
    }

    pub fn favorite_keys(&self) -> HashSet<String> {
        self.keys_in("favorites")
    }

    /// Keys (`<path>`, or `<path>#<uuid>` for ensemble snapshots) taken off the
    /// favourites here, which Maschine's may still list.
    pub fn not_favorite_keys(&self) -> HashSet<String> {
        self.keys_in("not_favorites")
    }

    fn paths_in(&self, table: &str) -> HashSet<PathBuf> {
        self.keys_in(table).into_iter().map(PathBuf::from).collect()
    }

    fn keys_in(&self, table: &str) -> HashSet<String> {
        let Ok(mut st) = self.db.prepare(&format!("SELECT path FROM {table}")) else { return HashSet::new() };
        st.query_map([], |r| r.get::<_, String>(0)).map(|rows| rows.flatten().collect()).unwrap_or_default()
    }
}

fn kind_index(k: Kind) -> i64 {
    Kind::ALL.iter().position(|x| *x == k).unwrap_or(0) as i64
}

fn path_text(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

pub(crate) fn mtime(p: &Path) -> i64 {
    std::fs::metadata(p)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64)
}

/// The files under `dir` the library lists (hidden folders and Maschine's `.previews`
/// skipped).
/// An NKS preset, which the index lists through its reader.
fn is_preset(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("nksf") || e.eq_ignore_ascii_case("nksfx"))
}

fn is_sample_wrapper(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "samples" | "sample" | "one shots" | "one-shots" | "oneshots" | "one_shots" | "loops" | "loop"
    )
}

/// Derive sample category hierarchy from the relative folder path under `root`,
/// stripping leading container folders like `Samples/` or `One Shots/`.
fn sample_types(path: &Path, root: &Path) -> Vec<Vec<String>> {
    let Some(dir) = path.parent() else { return Vec::new() };
    let Ok(rel) = dir.strip_prefix(root) else { return Vec::new() };
    let mut parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(s) => s.to_str().map(str::trim).filter(|s| !s.is_empty()).map(str::to_string),
            _ => None,
        })
        .collect();
    while parts.first().is_some_and(|s| is_sample_wrapper(s)) {
        parts.remove(0);
    }
    if parts.is_empty() { Vec::new() } else { vec![parts] }
}

/// The files under `dir` the index lists; NKS presets too when `presets`.
pub(crate) fn walk(dir: &Path, out: &mut Vec<PathBuf>, depth: usize, presets: bool) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() && depth < 8 => walk(&p, out, depth + 1, presets),
            Ok(t) if t.is_file() && (Kind::of_file(&p).is_some() || presets && is_preset(&p)) => out.push(p),
            _ => {}
        }
    }
}
