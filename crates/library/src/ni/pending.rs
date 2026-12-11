//! The fallback for pending Maschine registrations derives rows from filenames.
//! Keep the directories consulted by the walk, including missing roots. Directories
//! change on entry creation, deletion and rename, even deep inside a product.
use super::{NiIndex, SourceStamp, is_fx_product, normalize_content_alias};
use crate::Item;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::SystemTime,
};

#[derive(PartialEq, Serialize, Deserialize)]
pub(super) struct DirectoryStamp {
    modified: SystemTime,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    change_time: (i64, i64),
}

pub(super) type Directories = Vec<(OsString, Option<DirectoryStamp>)>;

fn directory_stamp(path: &Path) -> Option<DirectoryStamp> {
    let m = path.metadata().ok()?;
    #[cfg(unix)]
    use std::os::unix::fs::MetadataExt;
    Some(DirectoryStamp {
        modified: m.modified().ok()?,
        #[cfg(unix)]
        inode: m.ino(),
        #[cfg(unix)]
        change_time: (m.ctime(), m.ctime_nsec()),
    })
}

impl NiIndex {
    pub(crate) fn sync_pending_folders(&self, own: &Connection, stamp: &SourceStamp) -> Result<bool, String> {
        let source = self.path.to_string_lossy();
        // Favorites do not affect which directories Maschine marks pending.
        let stamp = format!("{:?}", &stamp.0[..2]);
        let saved = own
            .query_row("SELECT stamp, directories, revision FROM browser_pending_folders WHERE source=?1", [&*source], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
            })
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((stored_stamp, encoded, revision)) = &saved
            && *stored_stamp == stamp
            && serde_json::from_str::<Directories>(encoded)
                .is_ok_and(|dirs| dirs.into_iter().all(|(path, old)| directory_stamp(Path::new(&path)) == old))
        {
            let changed = self.pending_revision.replace(*revision) != *revision;
            if changed {
                self.unindexed.borrow_mut().take();
            }
            return Ok(changed);
        }
        let (items, directories) = scan_unindexed_content_paths(&self.db.borrow().0)?;
        let encoded = serde_json::to_string(&directories).map_err(|e| e.to_string())?;
        let revision = own
            .query_row(
                "INSERT INTO browser_pending_folders VALUES (?1, ?2, ?3, 1)
             ON CONFLICT(source) DO UPDATE SET stamp=excluded.stamp, directories=excluded.directories, revision=revision+1
             WHERE revision=?4 AND (stamp IS NOT excluded.stamp OR directories IS NOT excluded.directories)
             RETURNING revision",
                params![source, stamp, encoded, saved.as_ref().map_or(0, |row| row.2)],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(revision) = revision else {
            // A concurrent refresh already published its walk. Discard these rows.
            self.unindexed.borrow_mut().take();
            self.pending_revision.set(0);
            return Ok(true);
        };
        *self.unindexed.borrow_mut() = Some(items);
        Ok(self.pending_revision.replace(revision) != revision)
    }
}

pub(super) fn scan_unindexed_content_paths(db: &Connection) -> Result<(Vec<Item>, Directories), String> {
    let sql = "SELECT c.alias, c.path FROM k_content_path c \
               WHERE c.content_type = 2 AND c.state = 2 AND coalesce(c.alias, '') <> '' \
               AND NOT EXISTS (SELECT 1 FROM k_sound_info k WHERE k.content_path_id = c.id AND k.hidden_for = 0)";
    let mut directories = Directories::new();
    let has_state: bool = db
        .query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('k_content_path') WHERE name='state')", [], |r| r.get(0))
        .map_err(|e| e.to_string())?;
    if !has_state {
        return Ok((Vec::new(), directories));
    }
    let mut st = db.prepare(sql).map_err(|e| e.to_string())?;
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        let (alias, dir) = row.map_err(|e| e.to_string())?;
        if alias.eq_ignore_ascii_case("Freelance Soundlabs") {
            continue;
        }
        let root = PathBuf::from(&dir);
        let product = normalize_content_alias(&alias);
        let fx_default = is_fx_product(&product);
        walk_unindexed_dir(&root, &product, fx_default, &mut out, &mut directories);
    }
    directories.sort_by(|a, b| a.0.cmp(&b.0));
    directories.dedup_by(|a, b| a.0 == b.0);
    Ok((out, directories))
}

fn walk_unindexed_dir(dir: &Path, product: &str, fx_default: bool, out: &mut Vec<Item>, directories: &mut Directories) {
    directories.push((dir.as_os_str().into(), directory_stamp(dir)));
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else { continue };
        if ft.is_dir() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.eq_ignore_ascii_case("Snapshots2")
                || name.eq_ignore_ascii_case("Samples")
                || name.eq_ignore_ascii_case("Documentation")
                || name.eq_ignore_ascii_case("Pictures")
                || name.eq_ignore_ascii_case("Resources")
            {
                continue;
            }
            walk_unindexed_dir(&path, product, fx_default, out, directories);
        } else if ft.is_file() {
            let Some(ext) = path.extension().and_then(|s| s.to_str()).map(|s| s.to_ascii_lowercase()) else { continue };
            let kind = match ext.as_str() {
                "mxprj" => crate::Kind::Project,
                "mxgrp" => crate::Kind::Group,
                "mxsnd" => crate::Kind::Sound,
                "mxfx" | "nksfx" => crate::Kind::Effect,
                "mxinst" | "nksn" | "nki" | "nmsv" | "nfm8" | "nrkt" => crate::Kind::Instrument,
                "nksf" => {
                    if fx_default {
                        crate::Kind::Effect
                    } else {
                        crate::Kind::Instrument
                    }
                }
                _ => continue,
            };
            let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else { continue };
            let tempo = crate::names::tempo_in_name(&stem);
            out.push(Item {
                native_key: None,
                reaktor_snapshot: None,
                vendor: "Native Instruments".into(),
                kind,
                user: false,
                name: stem,
                path,
                product: Some(product.to_string()),
                bank: vec![product.to_string()],
                types: Vec::new(),
                characters: Vec::new(),
                tempo,
                author: String::new(),
                favorite: false,
                uuid: None,
                preview_subpath: None,
            });
        }
    }
}
