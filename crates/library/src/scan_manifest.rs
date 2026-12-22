//! Filesystem observations from a completed scan. Used only to skip the next walk.
use deckard_ni_content::{Installation, PresetPathStyle, metadata};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::{
    fs::Metadata,
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

// Bump when scan rules change independently of the NI metadata reader.
// Version 4 invalidates records that may have omitted unreadable user presets.
const FORMAT: u32 = 4;
const MAX_BYTES: usize = 256 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
pub(super) struct ScanManifest {
    scope: String,
    entries: Vec<Observation>,
    pub warnings: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Observation {
    path: PathBuf,
    stamp: Option<Stamp>,
    canonical: Option<PathBuf>,
}

#[derive(PartialEq, Serialize, Deserialize)]
pub(super) struct Stamp {
    directory: bool,
    len: u64,
    modified: SystemTime,
    readonly: bool,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    pub(super) fn new(meta: &Metadata) -> io::Result<Self> {
        Ok(Self {
            directory: meta.is_dir(),
            len: meta.len(),
            modified: meta.modified()?,
            readonly: meta.permissions().readonly(),
            #[cfg(unix)]
            identity: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
            },
        })
    }

    fn read(path: &Path) -> io::Result<Option<Self>> {
        match path.metadata() {
            Ok(meta) => Ok(Some(Self::new(&meta)?)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl ScanManifest {
    pub fn scope(installations: &[Installation], manual: &[crate::user::Root], reads_user_presets: bool) -> String {
        let mut native: Vec<_> = installations
            .iter()
            .map(|i| (&i.id, &i.product_id, &i.name, &i.root, &i.version, &i.availability, &i.preset_databases))
            .collect();
        native.sort_unstable_by_key(|i| i.0);
        format!("{FORMAT}:{}:{reads_user_presets}:{native:?}:{manual:?}", metadata::READER_VERSION)
    }

    pub fn new(scope: String, installations: &[Installation], owned_roots: &[PathBuf]) -> io::Result<Self> {
        let mut manifest = Self { scope, entries: Vec::new(), warnings: Vec::new() };
        for path in owned_roots {
            manifest.watch(path.clone())?;
        }
        for source in installations.iter().flat_map(|i| &i.preset_databases) {
            manifest.watch(source.file.clone())?;
            for suffix in ["-wal", "-journal"] {
                let mut sidecar = source.file.as_os_str().to_owned();
                sidecar.push(suffix);
                manifest.watch(sidecar.into())?;
            }
            if let PresetPathStyle::Wine(prefix) = &source.paths {
                manifest.watch(prefix.join("dosdevices"))?;
            }
        }
        Ok(manifest)
    }

    fn watch(&mut self, path: PathBuf) -> io::Result<()> {
        let stamp = Stamp::read(&path)?;
        let canonical = stamp.as_ref().map(|_| path.canonicalize()).transpose()?;
        self.entries.push(Observation { path, stamp, canonical });
        Ok(())
    }

    pub fn record(&mut self, path: &Path, meta: &Metadata, canonical: Option<PathBuf>) -> io::Result<()> {
        self.entries.push(Observation { path: path.into(), stamp: Some(Stamp::new(meta)?), canonical });
        Ok(())
    }

    pub fn matching_warnings(db: &Connection, revision: i64, scope: &str) -> Result<Option<Vec<String>>, String> {
        let cached: Option<Vec<u8>> = db
            .query_row(
                "SELECT payload FROM scan_manifest WHERE id=1 AND revision=?1 AND length(payload)<=?2",
                params![revision, MAX_BYTES as i64],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        let Some(payload) = cached else { return Ok(None) };
        let codec = bincode::config::standard().with_limit::<MAX_BYTES>();
        let Ok((manifest, _)) = bincode::serde::decode_from_slice::<Self, _>(&payload, codec) else { return Ok(None) };
        // Directory stamps detect changes to listings, including in nested folders.
        // File stamps catch in-place edits, which need not change the parent directory.
        let unchanged = manifest.scope == scope
            && manifest.entries.iter().all(|entry| {
                Stamp::read(&entry.path).is_ok_and(|stamp| stamp == entry.stamp)
                    && entry.canonical.as_ref().is_none_or(|target| entry.path.canonicalize().is_ok_and(|path| &path == target))
            });
        Ok(unchanged.then_some(manifest.warnings))
    }

    pub fn store(&self, db: &Connection, revision: i64) -> Result<(), String> {
        // Paths that can't be serialized are still scanned normally.
        if let Ok(payload) = bincode::serde::encode_to_vec(self, bincode::config::standard())
            && payload.len() <= MAX_BYTES
        {
            db.execute("INSERT OR REPLACE INTO scan_manifest VALUES (1, ?1, ?2)", params![revision, payload]).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
}
