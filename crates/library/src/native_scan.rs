use crate::{
    browser_index_store::scan_revision, manual_visibility, native_alias_paths::AliasPaths, native_index as index,
    native_tag_sources::NativeTagSources, scan_manifest::ScanManifest, *,
};
use deckard_ni_content::{
    Availability, DiscoveryReport, Installation,
    metadata::{self, ContentKind, ContentMetadata},
};
use std::{
    collections::{HashSet, VecDeque},
    fs::ReadDir,
    path::{Path, PathBuf},
};
#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub generation: u64,
    pub discovery: DiscoveryReport,
    pub manual: Vec<user::Root>,
}
#[derive(Debug, Clone, Default)]
pub struct ScanProgress {
    pub generation: u64,
    pub processed: usize,
    pub finished: bool,
    pub unchanged: bool,
    pub issues: Vec<String>,
    pub product_status: std::collections::BTreeMap<String, String>,
}
enum Root {
    Native(Installation),
    Manual(user::Root),
}
impl Root {
    fn path(&self) -> &Path {
        match self {
            Self::Native(i) => i.root.as_deref().unwrap(),
            Self::Manual(r) => &r.path,
        }
    }
}
struct Walk {
    root: Root,
    resolved: Option<PathBuf>,
    stack: Vec<(PathBuf, ReadDir)>,
    visited: HashSet<PathBuf>,
    seen: HashSet<String>,
    /// Files and folders that couldn't be read. What was indexed there before is kept.
    unread: Vec<PathBuf>,
    started_count: usize,
}
pub(crate) struct Scanner {
    roots: VecDeque<Root>,
    walk: Option<Walk>,
    progress: ScanProgress,
    owned: Vec<PathBuf>,
    known: std::collections::HashMap<String, i64>,
    alias_paths: AliasPaths,
    maschine_paths: Option<manual_visibility::IndexedPaths>,
    tags: NativeTagSources,
    /// Files saved since the scan began, which its walk may have passed already.
    saved: HashSet<String>,
    changed: bool,
    revoked: bool,
    manifest: Option<ScanManifest>,
    revision: i64,
    discovery_issues: usize,
}
impl Library {
    pub fn begin_scan(&mut self, request: ScanRequest) -> Result<(), String> {
        self.start_scan(request, true).map(|_| ())
    }

    /// Check the last completed scan, or start a new one if its inputs changed.
    pub fn begin_scan_if_changed(&mut self, request: ScanRequest) -> Result<Option<ScanProgress>, String> {
        self.start_scan(request, false)
    }

    fn start_scan(&mut self, mut request: ScanRequest, force: bool) -> Result<Option<ScanProgress>, String> {
        request.manual.retain(|root| !root.path.as_os_str().is_empty());
        self.cancel_scan()?;
        self.refresh_external_sources()?;
        if manual_visibility::remove_unconfigured(&self.own.db, &request.manual)? {
            self.invalidate_browser(false);
        }
        let before = index::browser_installations(&self.own.db)?;
        let (installations, revision) = index::catalog(&self.own.db, &request.discovery)?;
        if index::browser_installations(&self.own.db)? != before {
            self.invalidate_browser(true);
        }
        let mut issues: Vec<_> = request.discovery.issues.iter().map(|e| format!("{}: {}", e.source, e.message)).collect();
        let scope = ScanManifest::scope(&installations, &request.manual, self.own.has_reader());
        if !force
            && let Some(warnings) = ScanManifest::matching_warnings(&self.own.db, revision, &scope)?
            && scan_revision(&self.own.db).map_err(|e| e.to_string())? == revision
        {
            issues.extend(warnings);
            return Ok(Some(ScanProgress {
                generation: request.generation,
                finished: true,
                unchanged: true,
                issues,
                product_status: index::scan_status(&self.own.db)?,
                ..Default::default()
            }));
        }

        // A stopped walk can already have published some roots. Only its last
        // successful batch may install a new record for the whole library.
        self.own.db.execute("DELETE FROM scan_manifest", []).map_err(|e| e.to_string())?;
        let owned_roots = index::owned_roots(&self.own.db);
        let mut manifest = ScanManifest::new(scope, &installations, &owned_roots).ok();
        let maschine_paths = if request.manual.is_empty() {
            None
        } else {
            match self.ni.as_ref().map(ni::NiIndex::indexed_paths).transpose() {
                Ok(paths) => paths.map(manual_visibility::IndexedPaths::new),
                Err(error) => {
                    issues.push(format!("Maschine indexed paths: {error}"));
                    manifest = None;
                    None
                }
            }
        };
        let owned = owned_roots.into_iter().map(|p| p.canonicalize().unwrap_or(p)).collect();
        let mut roots: VecDeque<_> =
            installations.into_iter().filter(|i| i.availability == Availability::Available && i.root.is_some()).map(Root::Native).collect();
        let known = if request.manual.is_empty() { Default::default() } else { self.own.known_mtimes()? };
        roots.extend(request.manual.into_iter().map(Root::Manual));
        self.canonical_paths.clear();
        self.scan = Some(Scanner {
            roots,
            changed: false,
            revoked: false,
            walk: None,
            owned,
            known,
            alias_paths: Default::default(),
            maschine_paths,
            tags: NativeTagSources::default(),
            saved: HashSet::new(),
            manifest,
            revision,
            discovery_issues: issues.len(),
            progress: ScanProgress { generation: request.generation, issues, ..Default::default() },
        });
        Ok(None)
    }

    pub fn cancel_scan(&mut self) -> Result<(), String> {
        self.scan = None;
        self.own.db.execute("DELETE FROM native_staging", []).map(|_| ()).map_err(|e| e.to_string())
    }
    pub fn scan_step(&mut self, max_files: usize) -> Result<ScanProgress, String> {
        let Some(mut scan) = self.scan.take() else { return Ok(ScanProgress { finished: true, ..Default::default() }) };
        self.own.db.execute_batch("BEGIN IMMEDIATE").map_err(|e| e.to_string())?;
        let result = scan.step_and_record(self, max_files.max(1));
        match &result {
            Ok(()) => {
                if let Err(error) = self.own.db.execute_batch("COMMIT") {
                    let _ = self.own.db.execute_batch("ROLLBACK");
                    return Err(error.to_string());
                }
                if scan.changed {
                    self.invalidate_browser(scan.revoked);
                }
                scan.changed = false;
                scan.revoked = false;
            }
            Err(_) => {
                let _ = self.own.db.execute_batch("ROLLBACK");
            }
        }
        let progress = scan.progress.clone();
        if result.is_ok() && !progress.finished {
            self.scan = Some(scan);
        }
        result.map(|_| progress)
    }
}

impl Scanner {
    /// `path` was saved and indexed while the scan runs.
    pub(crate) fn note_saved(&mut self, path: &Path) {
        self.saved.insert(path.to_string_lossy().into_owned());
    }

    fn step_and_record(&mut self, lib: &mut Library, budget: usize) -> Result<(), String> {
        if self.manifest.is_some() && self.revision != scan_revision(&lib.own.db).map_err(|e| e.to_string())? {
            // Another writer may have replaced already indexed rows between batches.
            self.manifest = None;
        }
        self.step(lib, budget)?;
        if let Some(manifest) = &self.manifest {
            self.revision = scan_revision(&lib.own.db).map_err(|e| e.to_string())?;
            // Only observations from a completed walk without scan failures are reusable.
            if self.progress.finished && self.progress.issues.len() == self.discovery_issues + manifest.warnings.len() {
                manifest.store(&lib.own.db, self.revision)?;
            }
        }
        Ok(())
    }

    fn observe(observations: &mut Option<ScanManifest>, path: &Path, meta: &std::fs::Metadata, canonical: Option<PathBuf>) {
        if let Some(manifest) = observations
            && manifest.record(path, meta, canonical).is_err()
        {
            *observations = None;
        }
    }

    fn prune_manual(&mut self, lib: &Library, root: &Path, seen: &HashSet<String>, unread: &[PathBuf]) -> Result<(), String> {
        let mut st = lib.own.db.prepare("SELECT path FROM items").map_err(|e| e.to_string())?;
        let gone: Vec<String> = st
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| e.to_string())?
            .flatten()
            .filter(|p| {
                let path = Path::new(p);
                path.starts_with(root)
                    && !seen.contains(p)
                    && !self.saved.contains(p)
                    && !unread.iter().any(|dir| path.starts_with(dir))
                    && !self.owned.iter().any(|r| path.canonicalize().unwrap_or_else(|_| path.to_path_buf()).starts_with(r))
            })
            .collect();
        drop(st);
        for path in &gone {
            lib.own.db.execute("DELETE FROM items WHERE path=?1", [path]).map_err(|e| e.to_string())?;
        }
        self.changed |= !gone.is_empty();
        self.revoked |= !gone.is_empty();
        Ok(())
    }

    fn hide_missing_manual_root(&mut self, lib: &Library, path: &Path) -> Result<(), String> {
        let (changed, revoked) = manual_visibility::missing(&lib.own.db, path, self.maschine_paths.as_ref())?;
        self.changed |= changed;
        self.revoked |= revoked;
        self.prune_manual(lib, path, &HashSet::new(), &[])
    }

    fn step(&mut self, lib: &mut Library, budget: usize) -> Result<(), String> {
        // Budget includes directory entries, not only supported files; empty trees yield too.
        let started = std::time::Instant::now();
        for step in 0..budget {
            if step > 0 && started.elapsed() > std::time::Duration::from_millis(20) {
                break;
            }
            if self.walk.is_none() {
                let Some(root) = self.roots.pop_front() else {
                    self.progress.finished = true;
                    return Ok(());
                };
                let metadata = root.path().metadata();
                match std::fs::read_dir(root.path()) {
                    Ok(rd) => {
                        let resolved = root.path().canonicalize().ok();
                        let canonical = resolved.clone().unwrap_or_else(|| root.path().to_path_buf());
                        match metadata {
                            Ok(meta) => Self::observe(&mut self.manifest, root.path(), &meta, Some(canonical.clone())),
                            Err(_) => self.manifest = None,
                        }
                        if let Root::Native(i) = &root {
                            self.progress.product_status.insert(i.id.clone(), "Indexing…".into());
                        }
                        self.walk = Some(Walk {
                            stack: vec![(root.path().to_path_buf(), rd)],
                            root,
                            resolved,
                            visited: HashSet::from([canonical]),
                            seen: HashSet::new(),
                            unread: Vec::new(),
                            started_count: self.progress.processed,
                        });
                    }
                    Err(e) => {
                        self.progress.issues.push(format!("{}: {e}", root.path().display()));
                        match &root {
                            Root::Native(i) => {
                                lib.own
                                    .db
                                    .execute("UPDATE native_installations SET available=0 WHERE id=?1", [&i.id])
                                    .map_err(|e| e.to_string())?;
                                self.changed = true;
                                self.revoked = true;
                                self.progress.product_status.insert(i.id.clone(), "Unreadable — cached index retained".into());
                            }
                            Root::Manual(root) if manual_visibility::missing_kind(e.kind()) => {
                                // The configured path is gone. A later scan can index it again when it returns.
                                self.hide_missing_manual_root(lib, &root.path)?;
                            }
                            Root::Manual(_) => {}
                        }
                        continue;
                    }
                }
            }
            let walk = self.walk.as_mut().unwrap();
            let Some((dir, rd)) = walk.stack.last_mut() else {
                let walk = self.walk.take().unwrap();
                // Files that couldn't be read don't count against the rest, unless the
                // whole folder went away under the walk (an unplugged disk).
                let root_error = if walk.unread.is_empty() { None } else { std::fs::read_dir(walk.root.path()).err() };
                let failed = root_error.is_some();
                if let Root::Native(i) = &walk.root {
                    let status = if failed {
                        "Scan failed — cached index retained".into()
                    } else {
                        let n = self.progress.processed - walk.started_count;
                        match (n, walk.unread.len()) {
                            (0, 0) => "No supported content".into(),
                            (n, 0) => format!("Indexed ({n} files)"),
                            (n, unread) => format!("Indexed ({n} files, {unread} unreadable)"),
                        }
                    };
                    self.progress.product_status.insert(i.id.clone(), status.clone());
                    lib.own
                        .db
                        .execute(
                            "INSERT OR REPLACE INTO native_scan_status VALUES(?1,?2,?3)",
                            rusqlite::params![i.product_id, status, (self.progress.processed - walk.started_count) as i64],
                        )
                        .map_err(|e| e.to_string())?;
                    if failed {
                        self.changed = true;
                        self.revoked = true;
                        lib.own
                            .db
                            .execute("UPDATE native_installations SET available=0 WHERE id=?1", [&i.id])
                            .map_err(|e| e.to_string())?;
                    }
                }
                if !failed {
                    match walk.root {
                        Root::Native(i) => {
                            index::stage_unread(&lib.own.db, &i.product_id, &walk.unread)?;
                            let (changed, revoked) = index::publish(&lib.own.db, &i.product_id, &mut self.alias_paths)?;
                            self.changed |= changed;
                            self.revoked |= revoked;
                        }
                        Root::Manual(root) => {
                            let (changed, revoked) = manual_visibility::scanned(
                                &lib.own.db,
                                &root.path,
                                walk.resolved.as_deref(),
                                self.maschine_paths.as_ref(),
                                &walk.seen,
                                &walk.unread,
                            )?;
                            self.changed |= changed;
                            self.revoked |= revoked;
                            self.prune_manual(lib, &root.path, &walk.seen, &walk.unread)?;
                        }
                    }
                } else if let Root::Manual(root) = &walk.root
                    && root_error.is_some_and(|e| manual_visibility::missing_kind(e.kind()))
                {
                    self.hide_missing_manual_root(lib, &root.path)?;
                }
                continue;
            };
            let Some(entry) = rd.next() else {
                walk.stack.pop();
                continue;
            };
            let entry = match entry {
                Ok(e) => e,
                Err(e) => {
                    walk.unread.push(dir.clone());
                    self.progress.issues.push(e.to_string());
                    continue;
                }
            };
            if entry.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            let path = entry.path();
            let entry_type = entry.file_type().ok();
            if entry_type.is_some_and(|t| t.is_file()) && kind(&path).is_none() {
                continue;
            }
            let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
            let track_target = entry_type.is_none_or(|t| t.is_symlink());
            let owned = matches!(walk.root, Root::Manual(_)) && self.owned.iter().any(|r| canonical.starts_with(r));
            if owned && !track_target {
                continue;
            }
            let meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) if owned => {
                    self.manifest = None;
                    continue;
                }
                Err(e) => {
                    self.progress.issues.push(format!("{}: {e}", path.display()));
                    // A dangling manual link can be pruned. Keep cached visibility
                    // when the link target cannot be checked, or for native scans.
                    let missing_manual_target = matches!(walk.root, Root::Manual(_))
                        && entry_type.is_some_and(|t| t.is_symlink())
                        && manual_visibility::missing_kind(e.kind());
                    if !missing_manual_target {
                        walk.unread.push(path);
                    }
                    continue;
                }
            };
            Self::observe(&mut self.manifest, &path, &meta, track_target.then(|| canonical.clone()));
            if owned {
                continue;
            }
            if meta.is_dir() {
                let canonical = match path.canonicalize() {
                    Ok(p) => p,
                    Err(e) => {
                        walk.unread.push(path);
                        self.progress.issues.push(e.to_string());
                        continue;
                    }
                };
                if walk.visited.insert(canonical) {
                    match std::fs::read_dir(&path) {
                        Ok(rd) => walk.stack.push((path, rd)),
                        Err(e) => {
                            self.progress.issues.push(format!("{}: {e}", path.display()));
                            walk.unread.push(path);
                        }
                    }
                }
                continue;
            }
            if !meta.is_file() {
                continue;
            }
            match &walk.root {
                Root::Manual(root) => {
                    if Kind::of_file(&path).is_some()
                        || path
                            .extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| ["nksf", "nksfx"].iter().any(|e| s.eq_ignore_ascii_case(e)))
                    {
                        let key = path.to_string_lossy();
                        let known = self.known.get(key.as_ref());
                        if known != Some(&user::mtime(&path)) {
                            match lib.own.read_item(&path, root) {
                                Ok(Some(item)) => {
                                    lib.own.add_entry(&item, user::mtime(&path))?;
                                    self.changed = true;
                                    self.revoked |= known.is_some();
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    self.progress.issues.push(format!("{}: {e}", path.display()));
                                    walk.unread.push(path);
                                    continue;
                                }
                            }
                        }
                        walk.seen.insert(key.into_owned());
                        self.progress.processed += 1;
                    }
                }
                Root::Native(i) => {
                    let Some(kind) = kind(&path) else { continue };
                    let audio = matches!(kind, Kind::Loop | Kind::OneShot);
                    let relative =
                        path.strip_prefix(i.root.as_ref().unwrap()).map_err(|e| e.to_string())?.to_string_lossy().replace('\\', "/");
                    let key = index::key(&i.product_id, &relative);
                    if Item::is_ensemble_container(&path) {
                        let fingerprint = format!(
                            "reaktor-v5:{}:{}:{:?}:{}",
                            metadata::READER_VERSION,
                            meta.len(),
                            meta.modified().ok(),
                            i.version.as_deref().unwrap_or("")
                        );
                        if !index::stage_cached_ensemble(&lib.own.db, &i.product_id, &path, &key, &fingerprint)? {
                            let snapshots = match metadata::inspect_reaktor_ensemble(&path) {
                                Ok(snapshots) => snapshots,
                                Err(e) => {
                                    let issue = format!("{}: {e}", path.display());
                                    if matches!(e, metadata::ReaktorEnsembleError::NoSupportedSnapshotBank)
                                        && let Some(manifest) = &mut self.manifest
                                    {
                                        // The file was read and its stamp will detect later edits.
                                        manifest.warnings.push(issue.clone());
                                    }
                                    self.progress.issues.push(issue);
                                    continue;
                                }
                            };
                            for snapshot in snapshots {
                                let m = snapshot.metadata;
                                let uuid = snapshot.reference.uuid();
                                let item = Item {
                                    native_key: Some(format!("{key}#{uuid}")),
                                    reaktor_snapshot: Some(snapshot.reference),
                                    kind: if m.kind == Some(ContentKind::Effect) { Kind::Effect } else { Kind::Instrument },
                                    path: path.clone(),
                                    name: m.name.unwrap_or_default(),
                                    product: m.bank.first().filter(|p| !p.trim().is_empty()).cloned(),
                                    bank: m.bank,
                                    uuid: Some(uuid),
                                    vendor: m.vendor.unwrap_or_default(),
                                    author: m.author.unwrap_or_default(),
                                    tempo: m.tempo,
                                    types: m.types,
                                    characters: m.characters,
                                    ..Default::default()
                                };
                                index::stage(&lib.own.db, &i.product_id, &fingerprint, &item)?;
                            }
                        }
                        self.progress.processed += 1;
                        continue;
                    }
                    let fallback = self.tags.for_file(&i.preset_databases, &canonical, &mut self.progress.issues);
                    // Include the matched metadata, so edits to the optional cache and its
                    // disappearance invalidate enrichment even when the preset is unchanged.
                    // Version 2 preserves Product, Bank and Sub-bank slot positions.
                    let sample_policy = if audio { ":browser-sample-v2" } else { "" };
                    let preset_policy = if matches!(kind, Kind::Instrument | Kind::Effect) { ":browser-preset-v2" } else { "" };
                    let ext = path.extension().and_then(|value| value.to_str()).unwrap_or_default().to_ascii_lowercase();
                    let browser_metadata_policy = ":browser-metadata-v1";
                    let mut fingerprint = format!(
                        "{}:{}:{:?}:{}:{}:{fallback:?}{sample_policy}{preset_policy}{browser_metadata_policy}",
                        metadata::READER_VERSION,
                        meta.len(),
                        meta.modified().ok(),
                        i.root.as_ref().unwrap().display(),
                        i.version.as_deref().unwrap_or("")
                    );
                    let mut item = if let Some(item) = index::cached(&lib.own.db, &key, &fingerprint)? {
                        item
                    } else {
                        let mut item = Item {
                            kind,
                            path: path.clone(),
                            name: path.file_stem().unwrap_or_default().to_string_lossy().into_owned(),
                            product: Some(i.name.clone()),
                            native_key: Some(key),
                            ..Default::default()
                        };
                        match metadata::read_content(&path) {
                            Ok(read) => {
                                if !read.warnings.is_empty() {
                                    // A full walk must reproduce these warnings even when the item was indexed before.
                                    fingerprint.push_str(":metadata-warning");
                                }
                                for warning in read.warnings {
                                    let issue = format!("{}: {warning}", path.display());
                                    if let Some(manifest) = &mut self.manifest {
                                        manifest.warnings.push(issue.clone());
                                    }
                                    self.progress.issues.push(issue);
                                }
                                let mut m = read.metadata;
                                if matches!(ext.as_str(), "nifx" | "nksr") {
                                    if m.bank.first().is_none_or(|p| p.trim().is_empty())
                                        || !matches!(m.kind, Some(ContentKind::Instrument | ContentKind::Effect))
                                    {
                                        continue;
                                    }
                                }
                                if audio {
                                    // Use the tagged browser product but keep the installation's
                                    // identity for availability, refreshes and favorites.
                                    while m.bank.last().is_some_and(|b| b.trim().is_empty()) {
                                        m.bank.pop();
                                    }
                                    if let Some(product) = m.bank.first().map(|p| p.trim()).filter(|p| !p.is_empty()) {
                                        item.product = Some(product.into());
                                    }
                                    m.types.retain(|levels| !levels.is_empty() && levels.iter().all(|t| !t.trim().is_empty()));
                                    m.characters.retain(|tag| !tag.trim().is_empty());
                                }
                                if !matches!(kind, Kind::Instrument | Kind::Effect) {
                                    m.fill_known_legacy_tags();
                                }
                                let Some(browser_kind) = browser_kind(kind, &m) else { continue };
                                item.kind = browser_kind;
                                m.include_fallback_nks_modes();
                                if matches!(browser_kind, Kind::Instrument | Kind::Effect)
                                    || matches!(ext.as_str(), "mxprj" | "mxgrp" | "mxsnd")
                                {
                                    item.product = Some(preset_product(&ext, &i.name, &m).into());
                                }
                                if ext == "ngrr"
                                    && m.preset_product.as_deref() == Some("Guitar Rig 6")
                                    && relative.starts_with("Sounds/Guitar Rig Presets/")
                                {
                                    m.bank = vec!["Guitar Rig 6".into(), i.name.clone()];
                                }
                                match browser_kind {
                                    Kind::Instrument => preset_tags(&mut m, ContentKind::Instrument, fallback),
                                    Kind::Effect => preset_tags(&mut m, ContentKind::Effect, fallback),
                                    Kind::Loop => m.normalize_factory_sample_tags(ContentKind::Loop),
                                    Kind::OneShot => m.normalize_factory_sample_tags(ContentKind::OneShot),
                                    Kind::Group => m.normalize_factory_sample_tags(ContentKind::Group),
                                    Kind::Project => m.normalize_factory_sample_tags(ContentKind::Project),
                                    Kind::Sound => {}
                                }
                                if factory_uses_filename(&ext, &i.name) {
                                    item.name = item.name.trim().into();
                                } else if let Some(name) = m.name {
                                    item.name = name;
                                }
                                if let Some(v) = m.vendor {
                                    item.vendor = v;
                                }
                                if let Some(v) = m.author {
                                    item.author = v;
                                }
                                item.bank = m.bank;
                                item.types = m.types;
                                item.characters = m.characters;
                                item.uuid = m.uuid;
                                item.tempo = m.tempo.or_else(|| names::tempo_in_name(&item.name));
                            }
                            Err(e) => {
                                walk.unread.push(path);
                                self.progress.issues.push(e);
                                continue;
                            }
                        }
                        item
                    };
                    item.path = path;
                    index::stage(&lib.own.db, &i.product_id, &fingerprint, &item)?;
                    self.progress.processed += 1;
                }
            }
        }
        Ok(())
    }
}
fn kind(path: &Path) -> Option<Kind> {
    Kind::of_file(path).or_else(|| match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "nksr" | "nksf" | "nki" | "nksn" | "nmsv" | "nfm8" | "nbkt" | "nrkt" | "ens" | "rkplr" => Some(Kind::Instrument),
        "nksfx" | "ngrr" | "nifx" => Some(Kind::Effect),
        _ => None,
    })
}

fn preset_tags(metadata: &mut ContentMetadata, kind: ContentKind, fallback: Option<&crate::preset_tags::PresetTags>) {
    metadata.normalize_preset_tags(kind);
    if let Some(tags) = fallback.filter(|_| metadata.types.is_empty() || metadata.characters.is_empty()) {
        // Product caches can also use legacy names. Resolve their two facets
        // together before filling the fields absent from the embedded description.
        let mut cached = ContentMetadata { types: tags.types.clone(), characters: tags.characters.clone(), ..Default::default() };
        cached.normalize_preset_tags(kind);
        if metadata.types.is_empty() {
            metadata.types = cached.types;
        }
        if metadata.characters.is_empty() {
            metadata.characters = cached.characters;
        }
    }
}

fn factory_uses_filename(extension: &str, installation: &str) -> bool {
    match extension {
        // These packages contain legitimate differences between the embedded sample name
        // and its filename, as well as some older labels that Maschine replaces.
        "wav" => !matches!(
            installation,
            "Burnt Hues" | "Higher Place" | "Mother Board" | "Rhythm Source" | "Satin Looks" | "Community Drive 2021"
        ),
        "mxprj" | "mxgrp" | "mxsnd" | "mxinst" | "mxfx" | "nmsv" | "nfm8" | "nksn" | "nki" | "nrkt" | "nbkt" | "nifx" => true,
        _ => false,
    }
}

fn preset_product<'a>(ext: &str, registered: &'a str, metadata: &'a ContentMetadata) -> &'a str {
    let library = metadata.bank.first().map(|p| p.trim()).filter(|p| !p.is_empty());
    let product = match ext {
        "nmsv" => Some("Massive"),
        "nfm8" => Some("FM8"),
        "nbkt" => Some("Battery"),
        "mxprj" | "mxgrp" | "mxsnd" | "mxinst" | "mxfx" | "nifx" | "nksr" => library,
        "ngrr" if metadata.preset_product.as_deref() == Some("Guitar Rig 6") => metadata.preset_product.as_deref(),
        // The Guitar Rig 7 rack description still uses a Guitar Rig 4 library label.
        "ngrr" if metadata.kind == Some(ContentKind::Effect) => Some("Guitar Rig 7"),
        "nksf" | "nksfx" | "nksn" | "nki" => {
            library.filter(|l| l.eq_ignore_ascii_case(registered)).or(metadata.preset_product.as_deref()).or(library)
        }
        _ => metadata.preset_product.as_deref(),
    };
    let Some(product) = product.map(str::trim).filter(|p| !p.is_empty()) else { return registered };
    if registered.eq_ignore_ascii_case(product)
        || metadata.plugin_vendor.as_deref().is_some_and(|vendor| {
            [' ', '-'].iter().any(|separator| registered.eq_ignore_ascii_case(&format!("{vendor}{separator}{product}")))
        })
    {
        registered
    } else if let Some(library) = library.filter(|l| l.eq_ignore_ascii_case(product)) {
        library
    } else {
        product
    }
}

/// Installed products also ship audio resources for their own playback engines.
/// A supported audio extension or a tempo in its filename does not make a WAV
/// factory content. Its sound description must supply a bank chain.
fn browser_kind(file_kind: Kind, metadata: &ContentMetadata) -> Option<Kind> {
    if metadata.hidden {
        return None;
    }
    if matches!(file_kind, Kind::Loop | Kind::OneShot) {
        if metadata.bank.is_empty() {
            return None;
        }
        let tagged_kind = match metadata.kind {
            Some(ContentKind::Loop) => Kind::Loop,
            Some(ContentKind::OneShot) => Kind::OneShot,
            None => Kind::OneShot,
            _ => return None,
        };
        // Old sample taxonomies encode the browser kind in their type paths.
        // Some dual-tagged files still carry those paths beside a conflicting device flag.
        return Some(match metadata.legacy_sample_kind() {
            Some(ContentKind::Loop) => Kind::Loop,
            Some(ContentKind::OneShot) => Kind::OneShot,
            _ => tagged_kind,
        });
    }
    if matches!(file_kind, Kind::Instrument | Kind::Effect) && metadata.device_flags.is_some_and(|flags| !matches!(flags, 1 | 2)) {
        return None;
    }
    Some(match metadata.kind {
        Some(ContentKind::Project) => Kind::Project,
        Some(ContentKind::Group) => Kind::Group,
        Some(ContentKind::Sound) => Kind::Sound,
        Some(ContentKind::Instrument) => Kind::Instrument,
        Some(ContentKind::Effect) => Kind::Effect,
        Some(ContentKind::Loop) => Kind::Loop,
        Some(ContentKind::OneShot) => Kind::OneShot,
        None => file_kind,
    })
}
