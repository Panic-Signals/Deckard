//! The browser's library (docs/superpowers/specs/2026-10-22-browser-design.md): what
//! Maschine's LIBRARY tab lists — projects, groups, sounds, instrument and effect
//! presets, loops and one-shots — filtered by Type and Character, Factory or User, by
//! product, by text and by favourites.
//!
//! Two sources: NI's own index (`komplete.db3`), read and never written ([`ni`]), and
//! DECKARD's ([`user`]) of Maschine's user folders and what DECKARD saves.

mod browser_facets;
mod browser_index_store;
mod browser_rows;
mod catalog_index;
mod catalog_merge;
pub use browser_rows::{BrowserResults, BrowserRows};
mod manual_visibility;
mod native_alias_paths;
mod native_index;
mod native_scan;
mod native_tag_sources;
mod preset_tags;
mod scan_manifest;
pub use browser_facets::{BrowserCatalog, BrowserContext, BrowserProjection, EffectiveFilters, FacetChoice, FilterSelection, TypeFacet};
pub use native_scan::{ScanProgress, ScanRequest};
pub mod names;
pub mod ni;
pub mod products;
#[doc(hidden)]
pub mod testing;
pub mod user;

use std::path::PathBuf;

/// A section of the LIBRARY tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
pub enum Kind {
    Project,
    Group,
    Sound,
    Instrument,
    Effect,
    Loop,
    #[default]
    OneShot,
}

impl Kind {
    pub const ALL: [Kind; 7] = [Kind::Project, Kind::Group, Kind::Sound, Kind::Instrument, Kind::Effect, Kind::Loop, Kind::OneShot];

    /// The name NI's index gives the section (`p_sound_info_<name>_1`).
    pub fn table(self) -> &'static str {
        match self {
            Kind::Project => "Project",
            Kind::Group => "Group",
            Kind::Sound => "Sound",
            Kind::Instrument => "Instrument",
            Kind::Effect => "Effect",
            Kind::Loop => "Loop",
            Kind::OneShot => "Oneshot",
        }
    }

    /// The section of a Maschine file by its extension (samples are a Loop or a
    /// One-shot by their name: [`Kind::of_file`]).
    pub fn of_extension(ext: &str) -> Option<Kind> {
        match ext.to_ascii_lowercase().as_str() {
            "mxprj" => Some(Kind::Project),
            "mxgrp" => Some(Kind::Group),
            "mxsnd" => Some(Kind::Sound),
            "mxinst" => Some(Kind::Instrument),
            "mxfx" => Some(Kind::Effect),
            _ => None,
        }
    }

    /// The section of any file the browser lists: Maschine files by extension, samples
    /// a Loop when their name gives a tempo, else a One-shot.
    pub fn of_file(path: &std::path::Path) -> Option<Kind> {
        let ext = path.extension()?.to_str()?;
        if let Some(k) = Kind::of_extension(ext) {
            return Some(k);
        }
        let sample = ["wav", "aif", "aiff", "aifc", "mp3"].iter().any(|e| ext.eq_ignore_ascii_case(e));
        let name = path.file_stem()?.to_string_lossy();
        sample.then(|| if names::tempo_in_name(&name).is_some() { Kind::Loop } else { Kind::OneShot })
    }
}

/// One thing the library lists.
#[derive(Debug, Clone, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Item {
    #[serde(default)]
    pub native_key: Option<String>,
    pub vendor: String,
    pub kind: Kind,
    pub user: bool,
    pub name: String,
    pub path: PathBuf,
    /// The product displayed in the browser. Native installation ownership is separate.
    pub product: Option<String>,
    /// Library, Bank, Sub-bank.
    pub bank: Vec<String>,
    /// Each type's levels, the deepest of each only.
    pub types: Vec<Vec<String>>,
    pub characters: Vec<String>,
    pub tempo: Option<f64>,
    pub author: String,
    pub favorite: bool,
    /// Exact source-relative reference for a native factory Reaktor snapshot.
    #[serde(default)]
    pub reaktor_snapshot: Option<deckard_ni_content::metadata::ReaktorSnapshotRef>,
    /// NI `k_sound_info.uuid` (e.g. to distinguish Reaktor ensemble snapshots sharing one `.ens`/`.rkplr` file).
    pub uuid: Option<String>,
    /// `<upid>/<rel_dir>` for locating previews under Native Browser Preview Library's `Samples/` folder.
    pub preview_subpath: Option<PathBuf>,
}

impl Item {
    /// The two selectable levels beneath the embedded Library label.
    pub fn browser_bank(&self) -> impl Iterator<Item = &str> {
        self.bank.iter().skip(1).take(2).map(|s| s.trim()).take_while(|s| !s.is_empty())
    }

    /// Whether `path` is a multi-snapshot Reaktor ensemble container (`.ens` / `.rkplr`).
    pub fn is_ensemble_container(path: &std::path::Path) -> bool {
        path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("ens") || e.eq_ignore_ascii_case("rkplr"))
    }

    /// Key used in DECKARD's `favorites` / `not_favorites` tables: `<path>#<uuid>` for
    /// ensemble containers so siblings don't collide, and bare `<path>` for single-file presets.
    pub fn favorite_key(&self) -> String {
        if let Some(key) = &self.native_key {
            return key.clone();
        }
        match &self.uuid {
            Some(u) if !u.is_empty() && Self::is_ensemble_container(&self.path) => {
                format!("{}#{u}", self.path.to_string_lossy())
            }
            _ => self.path.to_string_lossy().into_owned(),
        }
    }
}

/// What the browser asks for.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Query {
    /// Optional product set (for product-category facets). Empty admits all.
    pub products: Vec<String>,
    pub vendor: Option<String>,
    pub kind: Kind,
    /// User content (true) or the factory's.
    pub user: bool,
    pub product: Option<String>,
    /// Raw bank-chain prefix used by searches saved before the browser exposed banks.
    pub bank: Vec<String>,
    /// Bank and optionally Sub-bank, relative to the selected product.
    pub browser_bank: Vec<String>,
    /// The chosen type's levels (none: all).
    pub types: Vec<String>,
    /// All of these (AND).
    pub characters: Vec<String>,
    pub text: String,
    pub favorites: bool,
}

/// What a query found, and what to narrow it by.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Results<Rows = Vec<Item>> {
    /// By name, ignoring case.
    pub items: Rows,
    /// The chosen type's next level (the top level when none is chosen), with how many
    /// of the items have each.
    pub types: Vec<(String, usize)>,
    pub characters: Vec<(String, usize)>,
    /// The products this section has (whatever product is chosen).
    pub products: Vec<String>,
    /// Bank choices for the selected product, then Sub-banks for the selected bank.
    pub bank_choices: [Vec<String>; 2],
}

impl Query {
    /// Whether `item` passes the bank, type, character, text and favourite filters
    /// (the section, user and product are the source's to apply).
    pub fn admits(&self, item: &Item) -> bool {
        let mut path = item.browser_bank();
        let mut legacy_path = item.bank.iter().filter(|part| !part.is_empty());
        let raw_match = item.bank.starts_with(&self.bank) || self.bank.iter().all(|part| legacy_path.next() == Some(part));
        let bank = raw_match && self.browser_bank.iter().all(|s| path.next().is_some_and(|v| v.eq_ignore_ascii_case(s)));
        let typed = self.types.is_empty() || item.types.iter().any(|t| t.starts_with(&self.types));
        let characters = self.characters.iter().all(|c| item.characters.contains(c));
        let text = self.text.is_empty() || item.name.to_lowercase().contains(&self.text.to_lowercase());
        bank && typed && characters && text && self.admits_product_facets(item) && (!self.favorites || item.favorite)
    }

    fn admits_product_facets(&self, item: &Item) -> bool {
        let product = self.products.is_empty()
            || item.product.as_ref().is_some_and(|p| self.products.iter().any(|want| want.eq_ignore_ascii_case(p)))
            || item.bank.first().is_some_and(|p| self.products.iter().any(|want| want.eq_ignore_ascii_case(p)));
        product && self.admits_vendor(&item.vendor)
    }

    fn admits_vendor(&self, vendor: &str) -> bool {
        self.vendor.as_deref().is_none_or(|scope| {
            browser_facets::vendor_key(scope).is_some_and(|key| browser_facets::vendor_key(vendor).as_ref() == Some(&key))
        })
    }
}

impl Results {
    /// Results of `items` (already filtered): sorted, with the facets counted.
    pub fn of(mut items: Vec<Item>, q: &Query, products: Vec<String>) -> Results {
        items.sort_by_key(|i| i.name.to_lowercase());
        let depth = q.types.len();
        let mut types = std::collections::BTreeMap::<String, usize>::new();
        let mut characters = std::collections::BTreeMap::<String, usize>::new();
        for i in &items {
            let next: std::collections::BTreeSet<&String> =
                i.types.iter().filter(|t| t.starts_with(&q.types)).filter_map(|t| t.get(depth)).collect();
            for n in next {
                *types.entry(n.clone()).or_default() += 1;
            }
            for c in &i.characters {
                *characters.entry(c.clone()).or_default() += 1;
            }
        }
        Results {
            items,
            types: types.into_iter().collect(),
            characters: characters.into_iter().collect(),
            products,
            bank_choices: Default::default(),
        }
    }
}

fn bank_choices(q: &Query, items: &[Item]) -> [Vec<String>; 2] {
    let mut choices = [std::collections::BTreeMap::new(), std::collections::BTreeMap::new()];
    if q.product.is_some() {
        for item in items.iter().filter(|i| q.admits_product_facets(i)) {
            let mut path = item.browser_bank();
            let Some(bank) = path.next() else { continue };
            choices[0].entry(bank.to_lowercase()).or_insert(bank);
            if q.browser_bank.first().is_some_and(|selected| selected.eq_ignore_ascii_case(bank))
                && let Some(sub_bank) = path.next()
            {
                choices[1].entry(sub_bank.to_lowercase()).or_insert(sub_bank);
            }
        }
    }
    choices.map(|values| values.into_values().map(str::to_owned).collect())
}

/// The library the browser shows: NI's index (when there) and DECKARD's, merged.
pub struct Library {
    browser_snapshots: std::collections::HashMap<BrowserContext, BrowserCatalog>,
    browser_generation: u64,
    browser_visibility_generation: u64,
    own_data_version: i64,
    own_source_revision: i64,
    own_schema_version: i64,
    ni_stamp: Option<ni::SourceStamp>,
    ni_path: Option<PathBuf>,
    ni: Option<ni::NiIndex>,
    own: user::UserIndex,
    scan: Option<native_scan::Scanner>,
    canonical_paths: std::collections::HashMap<PathBuf, PathBuf>,
    /// Why NI's index isn't there, if it should be.
    pub ni_error: Option<String>,
}

impl Library {
    /// NI's index at `ni` (read-only), DECKARD's at `own` (created if new).
    pub fn new(ni: Option<PathBuf>, own: &std::path::Path) -> Result<Library, String> {
        Self::new_with_busy_timeout(ni, own, None)
    }

    /// Open with an optional SQLite busy timeout on the writable index connection.
    pub fn new_with_busy_timeout(
        ni: Option<PathBuf>,
        own: &std::path::Path,
        busy_timeout: Option<std::time::Duration>,
    ) -> Result<Self, String> {
        let own = user::UserIndex::open_with_busy_timeout(own, busy_timeout)?;
        // The scanner and both Browser readers use independent connections.
        // Keep readers on the last commit while the scanner publishes updates.
        let _ = own.db.query_row("PRAGMA journal_mode = WAL", [], |row| row.get::<_, String>(0));
        native_index::initialize(&own.db)?;
        browser_index_store::initialize(&own.db)?;
        native_index::hide_offline_roots(&own.db)?;
        Self::from_indexes(ni, own)
    }

    fn from_indexes(ni_path: Option<PathBuf>, own: user::UserIndex) -> Result<Self, String> {
        let ni_stamp = ni_path.as_deref().map(ni::SourceStamp::read);
        let source = ni_path.as_deref().zip(ni_stamp.as_ref()).map(|(path, stamp)| {
            let ni = ni::NiIndex::open(path)?;
            ni.sync_pending_folders(&own.db, stamp)?;
            Ok(ni)
        });
        let (ni, ni_error) = match source.transpose() {
            Ok(ni) => (ni, None),
            Err(error) => (None, Some(error)),
        };
        Ok(Library {
            browser_snapshots: Default::default(),
            browser_generation: 0,
            browser_visibility_generation: 0,
            own_data_version: own.db.pragma_query_value(None, "data_version", |row| row.get(0)).map_err(|e| e.to_string())?,
            own_source_revision: browser_index_store::source_revision(&own.db).map_err(|e| e.to_string())?,
            own_schema_version: own.db.pragma_query_value(None, "schema_version", |row| row.get(0)).map_err(|e| e.to_string())?,
            ni_stamp,
            ni_path,
            ni,
            own,
            ni_error,
            scan: None,
            canonical_paths: Default::default(),
        })
    }

    /// Both sources' results, one entry per file (DECKARD's when both list it), the
    /// favourites marked. A source that fails (NI's busy) is left out and its error
    /// kept in `ni_error`.
    pub fn query(&mut self, q: &Query) -> Results {
        let open = Query { favorites: false, ..q.clone() };
        let native = native_index::items(&self.own, q).unwrap_or_default();
        let native_products = native_index::products(&self.own, q).unwrap_or_default();
        let mut items = self.merged_items(q, native);
        let products: std::collections::BTreeSet<String> = items
            .iter()
            .filter(|i| {
                open.products.is_empty() || i.product.as_ref().is_some_and(|p| open.products.iter().any(|v| v.eq_ignore_ascii_case(p)))
            })
            .filter(|i| open.admits_vendor(&i.vendor))
            .filter_map(|i| i.product.clone())
            .chain(
                native_products.into_iter().filter(|p| q.products.is_empty() || q.products.iter().any(|want| want.eq_ignore_ascii_case(p))),
            )
            .collect();
        items.retain(|i| q.product.is_none() || q.product == i.product);
        let bank_choices = bank_choices(q, &items);
        items.retain(|i| q.admits(i));
        let mut results = Results::of(items, q, products.into_iter().collect());
        results.bank_choices = bank_choices;
        results
    }

    /// Re-read DECKARD's folders: Maschine's user folders and `extra` (library folders).
    pub fn rescan(&mut self, extra: &[user::Root]) -> Result<usize, String> {
        let mut roots = user::default_roots();
        roots.extend(extra.iter().cloned());
        self.scan(&roots)
    }

    /// Bring DECKARD's index up to date with `roots`.
    pub fn scan(&mut self, roots: &[user::Root]) -> Result<usize, String> {
        self.refresh_external_sources()?;
        let before = self.own.db.total_changes();
        let result = self.own.scan(roots);
        if result.is_ok() && self.own.db.total_changes() != before {
            self.invalidate_browser(true);
        }
        result
    }

    /// Drop what DECKARD's index has under `dir`.
    pub fn forget(&mut self, dir: &std::path::Path) {
        let _ = self.cancel_scan();
        let before = self.own.db.total_changes();
        let _ = self.own.forget(dir);
        if self.own.db.total_changes() != before {
            self.invalidate_browser(true);
        }
    }

    /// A file DECKARD just saved, listed under User at once.
    pub fn add_saved(&mut self, path: &std::path::Path) {
        let root = user::Root { path: path.parent().map(|p| p.to_path_buf()).unwrap_or_default(), factory: false, product: None };
        if let Some(scan) = &mut self.scan {
            scan.note_saved(path);
        }
        let before = self.own.db.total_changes();
        if self.own.add_file(path, &root).is_ok() && self.own.db.total_changes() != before {
            self.invalidate_browser(true);
        }
    }

    /// List the projects under `dirs` that came there since (or changed): copied in while
    /// DECKARD runs. Those listed as they are aren't read again.
    pub fn look_for_projects(&mut self, dirs: &[std::path::PathBuf]) {
        let mut files = Vec::new();
        dirs.iter().for_each(|d| user::walk(d, &mut files, 0, false));
        for path in files {
            if Kind::of_file(&path) == Some(Kind::Project) && !self.own.is_current(&path) {
                self.add_saved(&path);
            }
        }
    }

    /// Put `item` in DECKARD's index as it is.
    pub fn add_entry(&mut self, item: Item) {
        if self.own.add_entry(&item, 0).is_ok() {
            self.invalidate_browser(true);
        }
    }

    /// Read NKS presets in user folders with `reader` ([`user::UserIndex::set_reader`]).
    pub fn set_reader(&mut self, reader: user::Reader) {
        self.own.set_reader(reader);
    }

    pub fn set_favorite(&mut self, path: &std::path::Path, on: bool) {
        self.set_favorite_key(&path.to_string_lossy(), on);
    }

    pub fn set_favorite_item(&mut self, item: &Item, on: bool) {
        self.set_favorite_key(&item.favorite_key(), on);
    }

    pub fn set_favorite_key(&mut self, key: &str, on: bool) {
        let before = self.own.db.total_changes();
        if self.own.set_favorite_key(key, on).is_ok() && self.own.db.total_changes() != before {
            self.publish_favorite(key, on);
        }
    }
}

#[cfg(test)]
mod browser_facets_tests;
#[cfg(test)]
mod native_query_tests;
