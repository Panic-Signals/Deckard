//! Scan results used to hide stale Maschine rows without modifying Maschine's index.
use rusqlite::{Connection, OptionalExtension, params};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    io::ErrorKind,
    path::{Path, PathBuf},
};

/// Raw Maschine spellings and the additional paths reached through directory aliases.
pub(super) struct IndexedPaths {
    raw: Vec<PathBuf>,
    aliases: Vec<(PathBuf, usize)>,
}

impl IndexedPaths {
    pub fn new(raw: Vec<PathBuf>) -> Self {
        let mut directories = HashMap::new();
        let mut aliases = Vec::new();
        for (index, path) in raw.iter().enumerate() {
            let Some((parent, name)) = path.parent().zip(path.file_name()) else { continue };
            let resolved = directories.entry(parent).or_insert_with(|| resolve_path(parent));
            if let Some(resolved) = resolved {
                let target = resolved.join(name);
                if target != *path {
                    aliases.push((target, index));
                }
            }
        }
        aliases.sort_unstable();
        Self { raw, aliases }
    }

    /// The first path is the spelling in Maschine's database. The second matches the prefix.
    fn under<'a>(&'a self, root: &'a Path) -> impl Iterator<Item = (&'a Path, &'a Path)> {
        let raw_start = self.raw.partition_point(|path| path.as_path() < root);
        let alias_start = self.aliases.partition_point(|(path, _)| path.as_path() < root);
        self.raw[raw_start..].iter().take_while(move |path| path.starts_with(root)).map(|path| (path.as_path(), path.as_path())).chain(
            self.aliases[alias_start..]
                .iter()
                .take_while(move |(path, _)| path.starts_with(root))
                .map(|(path, index)| (self.raw[*index].as_path(), path.as_path())),
        )
    }
}

#[derive(Default, PartialEq)]
struct Hidden {
    missing: bool,
    alias: Option<String>,
    absent: Vec<String>,
}

impl Hidden {
    fn hid(&self, root: &Path, path: &Path, matched: &Path) -> bool {
        let path = path.to_string_lossy();
        self.absent.binary_search_by(|old| old.as_str().cmp(&path)).is_ok()
            || (self.missing && (matched.starts_with(root) || self.alias.as_deref().is_some_and(|alias| matched.starts_with(alias))))
    }

    fn any(&self) -> bool {
        self.missing || !self.absent.is_empty()
    }
}

#[derive(Default)]
pub(super) struct Visibility {
    roots: Vec<PathBuf>,
    paths: HashSet<PathBuf>,
}

impl Visibility {
    pub fn read(db: &Connection) -> Result<Self, String> {
        let mut query =
            db.prepare("SELECT path, alias, missing, absent FROM manual_root_visibility WHERE missing OR absent <> '[]'").map_err(error)?;
        let mut rows = query.query([]).map_err(error)?;
        let mut visibility = Self::default();
        while let Some(row) = rows.next().map_err(error)? {
            if row.get::<_, bool>(2).map_err(error)? {
                visibility.roots.push(PathBuf::from(row.get::<_, String>(0).map_err(error)?));
                visibility.roots.extend(row.get::<_, Option<String>>(1).map_err(error)?.map(PathBuf::from));
            }
            visibility.paths.extend(decode(&row.get::<_, String>(3).map_err(error)?)?.into_iter().map(PathBuf::from));
        }
        Ok(visibility)
    }

    pub fn hides(&self, path: &Path) -> bool {
        self.paths.contains(path) || self.roots.iter().any(|root| path.starts_with(root))
    }
}

pub(super) fn remove_unconfigured(db: &Connection, manual: &[crate::user::Root]) -> Result<bool, String> {
    let tx = db.unchecked_transaction().map_err(error)?;
    let paths = {
        let mut query = tx.prepare("SELECT path, missing OR absent <> '[]' FROM manual_root_visibility").map_err(error)?;
        let rows = query.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?))).map_err(error)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(error)?
    };
    let mut changed = false;
    for (path, hidden) in paths {
        if !manual.iter().any(|root| root.path.to_string_lossy() == path) {
            tx.execute("DELETE FROM manual_root_visibility WHERE path=?1", [path]).map_err(error)?;
            changed |= hidden;
        }
    }
    tx.commit().map_err(error)?;
    Ok(changed)
}

pub(super) fn missing(db: &Connection, root: &Path, indexed: Option<&IndexedPaths>) -> Result<(bool, bool), String> {
    let (resolved, previous) = stored(db, root)?;
    let resolved = resolved.map(PathBuf::from).or_else(|| resolve_path(root));
    // A vanished alias must not hide a target that Maschine can still load.
    let alias = resolved.as_deref().filter(|path| *path != root && is_missing_directory(path));
    let absent = if let Some(paths) = indexed {
        [Some(root), alias]
            .into_iter()
            .flatten()
            .flat_map(|prefix| paths.under(prefix))
            // The roots already cover the original spellings. Only record outside aliases.
            .filter(|(path, _)| !path.starts_with(root) && !alias.is_some_and(|alias| path.starts_with(alias)))
            .filter(|(path, matched)| match path.metadata() {
                Ok(_) => false,
                Err(error) if missing_kind(error.kind()) => true,
                Err(_) => previous.hid(root, path, matched),
            })
            .map(|(path, _)| path.to_string_lossy().into_owned())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    } else {
        previous.absent.clone()
    };
    let hidden = Hidden { missing: true, alias: alias.map(|path| path.to_string_lossy().into_owned()), absent };
    publish(db, root, resolved.as_deref(), &previous, &hidden)
}

pub(super) fn scanned(
    db: &Connection,
    root: &Path,
    resolved: Option<&Path>,
    indexed: Option<&IndexedPaths>,
    seen: &HashSet<String>,
    unread: &[PathBuf],
) -> Result<(bool, bool), String> {
    let (last_resolved, previous) = stored(db, root)?;
    let resolved = resolved.map(index_path);
    let remembered = resolved.as_deref().or_else(|| last_resolved.as_deref().map(Path::new));
    let Some(paths) = indexed else {
        // A missing file list cannot refine whole-root or per-file visibility.
        // Keep both forms until a scan can check the Maschine rows again.
        return publish(db, root, remembered, &previous, &previous);
    };

    let mut absent = BTreeSet::new();
    for prefix in [Some(root), resolved.as_deref().filter(|path| *path != root)].into_iter().flatten() {
        for (path, matched) in paths.under(prefix) {
            let relative = matched.strip_prefix(prefix).unwrap();
            let candidate = root.join(relative);
            if seen.contains(candidate.to_string_lossy().as_ref()) {
                continue;
            }
            // A scan can open the root while a child is still unavailable. Keep each
            // affected row's previous visibility, including a previous whole-root hide.
            let previously_absent = || previous.hid(root, path, matched);
            let confirmed_absent = if unread.iter().any(|path| candidate.starts_with(path)) {
                previously_absent()
            } else {
                match path.metadata() {
                    Ok(_) => false,
                    Err(e) if missing_kind(e.kind()) => true,
                    Err(_) => previously_absent(),
                }
            };
            if confirmed_absent {
                absent.insert(path.to_string_lossy().into_owned());
            }
        }
    }
    let hidden = Hidden { absent: absent.into_iter().collect(), ..Hidden::default() };
    publish(db, root, remembered, &previous, &hidden)
}

fn stored(db: &Connection, root: &Path) -> Result<(Option<String>, Hidden), String> {
    let state: Option<(Option<String>, bool, Option<String>, String)> = db
        .query_row("SELECT resolved, missing, alias, absent FROM manual_root_visibility WHERE path=?1", [root.to_string_lossy()], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .optional()
        .map_err(error)?;
    match state {
        Some((resolved, missing, alias, absent)) => Ok((resolved, Hidden { missing, alias, absent: decode(&absent)? })),
        None => Ok(Default::default()),
    }
}

fn publish(db: &Connection, root: &Path, resolved: Option<&Path>, previous: &Hidden, hidden: &Hidden) -> Result<(bool, bool), String> {
    let absent = serde_json::to_string(&hidden.absent).map_err(|e| e.to_string())?;
    db.execute(
        "INSERT INTO manual_root_visibility VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(path) DO UPDATE SET resolved=excluded.resolved, missing=excluded.missing, alias=excluded.alias, absent=excluded.absent
         WHERE resolved IS NOT excluded.resolved OR missing IS NOT excluded.missing OR alias IS NOT excluded.alias OR absent IS NOT excluded.absent",
        params![root.to_string_lossy(), resolved.map(Path::to_string_lossy), hidden.missing, hidden.alias, absent],
    )
    .map_err(error)?;
    let changed = previous != hidden;
    Ok((changed, changed && hidden.any()))
}

fn resolve_path(path: &Path) -> Option<PathBuf> {
    resolve_absolute(&std::path::absolute(path).ok()?, 40)
}

fn resolve_absolute(path: &Path, links_left: usize) -> Option<PathBuf> {
    match path.canonicalize() {
        Ok(real) => return Some(index_path(&real)),
        Err(error) if missing_kind(error.kind()) || error.kind() == ErrorKind::PermissionDenied => {}
        Err(_) => return None,
    }
    let parent = path.parent()?;
    // Follow dangling directory links too. The suffix stays attached to the target
    // of the current link, so a link retargeted to a healthy folder is released.
    if let Ok(target) = std::fs::read_link(path) {
        return resolve_absolute(&parent.join(target), links_left.checked_sub(1)?);
    }
    Some(resolve_absolute(parent, links_left)?.join(path.file_name()?))
}

fn is_missing_directory(path: &Path) -> bool {
    match path.metadata() {
        Ok(meta) => !meta.is_dir(),
        Err(e) => missing_kind(e.kind()),
    }
}

pub(super) fn missing_kind(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::NotFound | ErrorKind::NotADirectory)
}

fn index_path(path: &Path) -> PathBuf {
    // Windows canonical paths use a verbatim prefix while Maschine records ordinary paths.
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if let Some(unc) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{unc}"));
        }
        if let Some(disk) = s.strip_prefix(r"\\?\").filter(|p| p.as_bytes().get(1) == Some(&b':')) {
            return PathBuf::from(disk);
        }
    }
    path.to_path_buf()
}

fn decode(text: &str) -> Result<Vec<String>, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn error(e: rusqlite::Error) -> String {
    e.to_string()
}
