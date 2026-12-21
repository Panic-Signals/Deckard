//! Optional tags from the Massive/FM8 preset manager. The caller resolves each
//! raw DocPath in the same installation scope and fills only missing facets.
use rusqlite::{Connection, OpenFlags, Row, types::ValueRef};
use std::{
    collections::{HashMap, HashSet, hash_map::Entry},
    path::Path,
};

const MAX_DATABASE_BYTES: u64 = 64 * 1024 * 1024;
const MAX_ROWS: i64 = 20_000;
const MAX_ENUMS: i64 = 4096;
const MAX_PATH_BYTES: usize = 8192;
const MAX_FIELD_BYTES: usize = 4096;

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct PresetTags {
    pub(crate) types: Vec<Vec<String>>,
    pub(crate) characters: Vec<String>,
}

struct LegacyTags {
    types: Vec<String>,
    subtypes: Vec<String>,
    characters: Vec<String>,
}

pub(crate) fn read(path: &Path) -> Result<HashMap<String, Option<PresetTags>>, String> {
    let meta = path.metadata().map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > MAX_DATABASE_BYTES {
        return Err("preset tag database is not a regular file or exceeds the size limit".into());
    }
    let sql_err = |err: rusqlite::Error| err.to_string();
    ensure_checkpointed(path)?;
    // Opening an ordinary SQLite connection in read-only mode can still create
    // or update WAL shared memory. Immutable mode leaves the product directory alone.
    let target = format!("file:{}?immutable=1", crate::ni::uri_path(path));
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX | OpenFlags::SQLITE_OPEN_URI;
    let db = Connection::open_with_flags(target, flags).map_err(sql_err)?;
    db.pragma_update(None, "trusted_schema", false).map_err(sql_err)?;
    let snapshot = db.unchecked_transaction().map_err(sql_err)?;
    let types = enum_names(&snapshot, "SELECT EnumName FROM KP_Type LIMIT ?1")?;
    let subtypes = enum_names(&snapshot, "SELECT EnumName FROM KP_SubType LIMIT ?1")?;
    let modes = enum_names(&snapshot, "SELECT EnumName FROM KP_Mode LIMIT ?1")?;

    let mut stmt = snapshot.prepare("SELECT DocPath, KP_Type, KP_SubType, KP_Mode FROM NIPresetMgrTable LIMIT ?1").map_err(sql_err)?;
    let mut rows = stmt.query([MAX_ROWS + 1]).map_err(sql_err)?;
    let mut presets = HashMap::new();
    let mut count = 0;
    while let Some(row) = rows.next().map_err(sql_err)? {
        count += 1;
        if count > MAX_ROWS {
            return Err("preset tag database exceeds the row limit".into());
        }
        let Some(path) = text(row, 0, MAX_PATH_BYTES).filter(|path| !path.is_empty() && !path.contains('\0')) else { continue };
        match presets.entry(path.to_owned()) {
            Entry::Occupied(mut duplicate) => {
                duplicate.insert(None);
            }
            Entry::Vacant(new) => {
                new.insert(Some(LegacyTags {
                    types: labels(text(row, 1, MAX_FIELD_BYTES), &types),
                    subtypes: labels(text(row, 2, MAX_FIELD_BYTES), &subtypes),
                    characters: labels(text(row, 3, MAX_FIELD_BYTES), &modes),
                }));
            }
        }
    }
    let parents = known_subtype_parents(presets.values().filter_map(Option::as_ref));
    ensure_checkpointed(path)?;
    let after = path.metadata().map_err(|e| e.to_string())?;
    if meta.len() != after.len() || meta.modified().ok() != after.modified().ok() {
        return Err("preset tag database changed during refresh".into());
    }
    Ok(presets.iter().map(|(path, tags)| (path.clone(), tags.as_ref().map(|tags| tags.structured(&parents)))).collect())
}

/// An outstanding journal may contain a newer or unfinished transaction. The
/// cache is optional, so retry on a later refresh rather than reading stale tags.
fn ensure_checkpointed(path: &Path) -> Result<(), String> {
    for suffix in ["-wal", "-journal"] {
        let mut sidecar = path.as_os_str().to_owned();
        sidecar.push(suffix);
        match std::fs::metadata(sidecar) {
            Ok(m) if m.len() != 0 => return Err("preset tag database has an outstanding journal; refresh after it closes".into()),
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

fn text<'r>(row: &'r Row<'_>, idx: usize, max_bytes: usize) -> Option<&'r str> {
    match row.get_ref(idx).ok()? {
        ValueRef::Text(b) if b.len() <= max_bytes => std::str::from_utf8(b).ok(),
        _ => None,
    }
}

fn enum_names(db: &Connection, sql: &str) -> Result<HashSet<String>, String> {
    let sql_err = |err: rusqlite::Error| err.to_string();
    let mut stmt = db.prepare(sql).map_err(sql_err)?;
    let mut rows = stmt.query([MAX_ENUMS + 1]).map_err(sql_err)?;
    let mut names = HashSet::new();
    let mut count = 0;
    while let Some(row) = rows.next().map_err(sql_err)? {
        count += 1;
        if count > MAX_ENUMS {
            return Err("preset tag dictionary exceeds the row limit".into());
        }
        if let Some(name) = text(row, 0, MAX_FIELD_BYTES).filter(|name| !name.is_empty()) {
            names.insert(name.to_owned());
        }
    }
    Ok(names)
}

/// Product databases store each label as `{<one prefix byte><label>}`. The
/// prefix isn't part of the label. The dictionary confirms which names belong
/// to this field. Malformed syntax invalidates just this field.
fn labels(value: Option<&str>, known: &HashSet<String>) -> Vec<String> {
    let mut remaining = value.unwrap_or_default();
    let mut labels = Vec::new();
    let mut seen = HashSet::new();
    while !remaining.is_empty() {
        let Some((token, rest)) = remaining.strip_prefix('{').and_then(|tail| tail.split_once('}')) else { return Vec::new() };
        if token.contains('{') || !token.as_bytes().first().is_some_and(u8::is_ascii_graphic) {
            return Vec::new();
        }
        let label = &token[1..];
        if known.contains(label) && seen.insert(label) {
            labels.push(label.to_owned());
        }
        remaining = rest;
    }
    labels
}

/// Subtype fields are separate lists. Learn an association only from rows with
/// one possible parent, then discard it if any other valid row disagrees.
fn known_subtype_parents<'a>(presets: impl Iterator<Item = &'a LegacyTags> + Clone) -> HashMap<&'a str, Option<&'a str>> {
    let mut parents = HashMap::new();
    for tags in presets.clone() {
        if let [parent] = tags.types.as_slice() {
            for subtype in &tags.subtypes {
                let agreed = parents.entry(subtype.as_str()).or_insert(Some(parent.as_str()));
                if *agreed != Some(parent.as_str()) {
                    *agreed = None;
                }
            }
        }
    }
    for tags in presets.filter(|t| !t.types.is_empty()) {
        for subtype in &tags.subtypes {
            if let Some(parent) = parents.get_mut(subtype.as_str())
                && parent.is_some_and(|p| !tags.types.iter().any(|t| t == p))
            {
                *parent = None;
            }
        }
    }
    parents
}

impl LegacyTags {
    fn structured(&self, parents: &HashMap<&str, Option<&str>>) -> PresetTags {
        let mut types = Vec::new();
        for parent in &self.types {
            let before = types.len();
            for subtype in &self.subtypes {
                if self.types.len() == 1 || parents.get(subtype.as_str()).copied().flatten() == Some(parent.as_str()) {
                    types.push(vec![parent.clone(), subtype.clone()]);
                }
            }
            if types.len() == before {
                types.push(vec![parent.clone()]);
            }
        }
        PresetTags { types, characters: self.characters.clone() }
    }
}

#[cfg(test)]
#[path = "preset_tags_tests.rs"]
mod tests;
