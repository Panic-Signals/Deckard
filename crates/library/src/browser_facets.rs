//! Resolve the remembered Browser selection against the catalog in dependency order.

use crate::{Item, Kind, Library, Query};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BrowserContext {
    pub kind: Kind,
    pub user: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FilterSelection {
    pub vendor: Option<String>,
    pub product: Option<String>,
    /// Bank and Sub-bank choice keys, by Product key.
    pub banks: BTreeMap<String, Vec<String>>,
    /// Selected children by their parent path. An empty parent denotes the Type row.
    pub types: BTreeMap<Vec<String>, BTreeSet<String>>,
    pub characters: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EffectiveFilters {
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub bank: Vec<String>,
    /// Terminal paths of the eligible selected branches.
    pub types: Vec<Vec<String>>,
    pub characters: BTreeSet<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FacetChoice {
    pub key: String,
    pub label: String,
    pub count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TypeFacet {
    pub parent: Vec<String>,
    pub choices: Vec<FacetChoice>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BrowserProjection {
    pub effective: EffectiveFilters,
    pub vendors: Vec<FacetChoice>,
    pub products: Vec<FacetChoice>,
    pub banks: [Vec<FacetChoice>; 2],
    pub types: Vec<TypeFacet>,
    pub characters: Vec<FacetChoice>,
    pub results: Arc<crate::BrowserResults>,
}

fn token(value: &str) -> String {
    value.trim().to_lowercase()
}

pub(super) fn vendor_key(value: &str) -> Option<String> {
    vendor_identity(value).map(|(key, _)| key)
}

fn vendor_identity(value: &str) -> Option<(String, String)> {
    let label = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let key = label.to_lowercase();
    match key.as_str() {
        "" => None,
        // Irish Harp factory rows use the misspelling with the manufacturer's full name as author.
        "native instruments" | "native instruments gmbh" | "native insturments" => {
            Some(("native instruments".into(), "Native Instruments".into()))
        }
        _ => Some((key, label)),
    }
}

impl BrowserContext {
    pub fn has_vendor_filter(self) -> bool {
        matches!(self.kind, Kind::Instrument | Kind::Effect | Kind::Loop | Kind::OneShot)
    }
}

fn product_name(label: &str) -> String {
    match token(label).as_str() {
        // Maschine calls the same host product “Maschine” in the library,
        // while the registered application includes its major version.
        "maschine 2" | "maschine 3" => "maschine".into(),
        name => name.into(),
    }
}

pub(super) fn qualify(prefix: &str, value: &str) -> String {
    format!("{prefix}:{}:{value}", value.len())
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(super) struct ProductIdentities {
    owners: BTreeMap<String, BTreeSet<String>>,
    maschine_owners: BTreeMap<String, BTreeMap<String, Vec<PathBuf>>>,
    vendors: BTreeMap<String, BTreeSet<String>>,
    installation_vendors: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>,
}

impl ProductIdentities {
    pub(super) fn from_sources(own: &crate::user::UserIndex, ni: Option<&crate::ni::NiIndex>) -> Self {
        let mut identities = Self::new(
            crate::native_index::browser_owners(&own.db),
            ni.map_or_else(Vec::new, |ni| ni.browser_owners()),
            own.browser_vendors(),
        );
        for (owner, product, vendor) in crate::native_index::browser_vendors(&own.db) {
            identities.add_vendor(Some(&owner), &product, &vendor);
        }
        identities
    }

    fn new(
        owners: BTreeMap<String, String>,
        maschine_owners: Vec<(String, String, PathBuf)>,
        local_vendors: impl IntoIterator<Item = (String, String)>,
    ) -> Self {
        let mut identities = Self::default();
        for (id, label) in owners {
            // Versioned host installations are explicit aliases of Maschine.
            if product_name(&label) == token(&label) {
                identities.owners.entry(product_name(&label)).or_default().insert(id);
            }
        }
        for (id, label, root) in maschine_owners {
            if product_name(&label) == token(&label) {
                identities.maschine_owners.entry(product_name(&label)).or_default().entry(id).or_default().push(root);
            }
        }
        for (label, vendor) in local_vendors {
            identities.add_vendor(None, &label, &vendor);
        }
        identities
    }

    fn add_vendor(&mut self, owner: Option<&str>, product: &str, vendor: &str) {
        let Some((key, label)) = vendor_identity(vendor) else { return };
        let product = product_name(product);
        self.vendors.entry(product.clone()).or_default().insert(key.clone());
        if let Some(owner) = owner {
            self.installation_vendors.entry(owner.into()).or_default().entry(product).or_default().entry(key).or_insert(label);
        }
    }

    fn add_browser_items(&mut self, items: &[Item]) {
        for item in items {
            if let Some(product) = &item.product {
                self.add_vendor(item.native_key.as_deref().and_then(crate::native_index::key_owner), product, &item.vendor);
            }
        }
    }

    pub(super) fn vendor(&self, item: &Item) -> Option<(String, String)> {
        vendor_identity(&item.vendor).or_else(|| {
            let owner = crate::native_index::key_owner(item.native_key.as_deref()?)?;
            let product = product_name(item.product.as_deref()?);
            let vendors = self.installation_vendors.get(owner)?.get(&product)?;
            let (key, label) = vendors.first_key_value()?;
            (vendors.len() == 1).then(|| (key.clone(), label.clone()))
        })
    }

    pub(super) fn key(&self, item: &Item) -> Option<String> {
        let vendor = self.vendor(item);
        self.key_for_vendor(item, vendor.as_ref().map_or("", |(key, _)| key))
    }

    pub(super) fn key_for_vendor(&self, item: &Item, vendor: &str) -> Option<String> {
        let name = product_name(item.product.as_deref()?);
        if name.is_empty() {
            return None;
        }
        // Manual roots intentionally group under this synthetic catalog product.
        let key = qualify("product", &name);
        if name == "libraries" {
            return Some(key);
        }
        if let Some(owners) = self.owners.get(&name).filter(|owners| owners.len() > 1) {
            if let Some(owner) = item.native_key.as_deref().and_then(crate::native_index::key_owner).filter(|id| owners.contains(*id)) {
                let key = qualify(&qualify(&key, "owner"), owner);
                return Some(self.qualify_owner_vendor(key, owner, &name, vendor));
            }
            return Some(qualify(&qualify(&key, "unverified"), vendor));
        }
        if let Some(owners) = self.maschine_owners.get(&name).filter(|owners| owners.len() > 1) {
            let id = item.preview_subpath.as_ref().and_then(|path| path.iter().next()).and_then(|part| part.to_str());
            if let Some((id, _)) =
                owners.iter().find(|(owner, roots)| id == Some(owner.as_str()) || roots.iter().any(|root| item.path.starts_with(root)))
            {
                return Some(qualify(&qualify(&key, "upid"), id));
            }
            return Some(qualify(&qualify(&key, "unverified"), vendor));
        }
        if self.vendors.get(&name).is_some_and(|vendors| vendors.len() > 1) {
            return Some(qualify(&qualify(&key, "vendor"), vendor));
        }
        Some(key)
    }

    fn qualify_owner_vendor(&self, key: String, owner: &str, product: &str, vendor: &str) -> String {
        if self.installation_vendors.get(owner).and_then(|products| products.get(product)).is_some_and(|vendors| vendors.len() > 1) {
            qualify(&qualify(&key, "vendor"), vendor)
        } else {
            key
        }
    }
}

/// Immutable merged catalog for one content kind and Factory/User side.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct BrowserCatalog {
    index: Arc<crate::catalog_index::CatalogIndex>,
    items: Arc<[Arc<Item>]>,
}

impl BrowserCatalog {
    fn new(context: BrowserContext, mut identities: ProductIdentities, items: Vec<Item>) -> Self {
        identities.add_browser_items(&items);
        let items: Arc<[_]> = items.into_iter().map(Arc::new).collect();
        let index = crate::catalog_index::CatalogIndex::new(context, identities, &items);
        Self { index: Arc::new(index), items }
    }

    pub fn project(&self, selection: &FilterSelection, scope: &Query) -> BrowserProjection {
        self.index.project(&self.items, selection, scope)
    }

    pub fn product_key(&self, item: &Item) -> Option<String> {
        self.index.identities.key(item)
    }

    pub fn set_favorite(&mut self, key: &str, on: bool) {
        if let Some(&id) = self.index.favorite_ids.get(key)
            && self.items[id].favorite != on
        {
            let row = &mut Arc::make_mut(&mut self.items)[id];
            Arc::make_mut(row).favorite = on;
        }
    }
}

impl Library {
    pub fn resolve_browser(&mut self, context: BrowserContext, selection: &FilterSelection, scope: &Query) -> BrowserProjection {
        self.browser_snapshot(context).project(selection, scope)
    }

    pub fn browser_catalog(&mut self, context: BrowserContext, _selection: &FilterSelection, _scope: &Query) -> BrowserCatalog {
        self.browser_snapshot(context)
    }

    pub fn browser_snapshot(&mut self, context: BrowserContext) -> BrowserCatalog {
        self.try_browser_snapshot(context).unwrap_or_else(|_| BrowserCatalog::new(context, ProductIdentities::default(), Vec::new()))
    }

    /// Fetch or prepare a complete snapshot. A failed read can be retried at the same generation.
    pub fn try_browser_snapshot(&mut self, context: BrowserContext) -> Result<BrowserCatalog, String> {
        if let Some(snapshot) = self.browser_snapshots.get(&context) {
            return Ok(snapshot.clone());
        }
        let query = Query { kind: context.kind, user: context.user, ..Default::default() };
        let (identities, items) = self.browser_snapshot_data(&query)?;
        let catalog = BrowserCatalog::new(context, identities, items);
        self.browser_snapshots.insert(context, catalog.clone());
        Ok(catalog)
    }

    pub fn browser_product_key(&self, item: &Item) -> Option<String> {
        ProductIdentities::from_sources(&self.own, self.ni.as_ref()).key(item)
    }

    pub fn browser_generation(&self) -> u64 {
        self.browser_generation
    }

    pub fn refresh_external_sources(&mut self) -> Result<(), String> {
        let version = self.own.db.pragma_query_value(None, "data_version", |row| row.get(0)).map_err(|e| e.to_string())?;
        if self.own_data_version != version {
            let revision = crate::browser_index_store::source_revision(&self.own.db).map_err(|e| e.to_string())?;
            let schema = self.own.db.pragma_query_value(None, "schema_version", |row| row.get(0)).map_err(|e| e.to_string())?;
            self.own_data_version = version;
            if self.own_source_revision != revision || self.own_schema_version != schema {
                self.own_source_revision = revision;
                self.own_schema_version = schema;
                self.canonical_paths.clear();
                self.invalidate_browser(true);
            }
        }
        let stamp = self.ni_path.as_deref().map(crate::ni::SourceStamp::read);
        if stamp != self.ni_stamp || self.ni_error.is_some() {
            self.refresh_maschine();
        }
        if let (Some(ni), Some(stamp)) = (&self.ni, &self.ni_stamp) {
            match ni.sync_pending_folders(&self.own.db, stamp) {
                Ok(false) => {}
                Ok(true) => {
                    self.canonical_paths.clear();
                    self.invalidate_browser(true);
                }
                Err(error) => {
                    self.ni = None;
                    self.ni_error = Some(error);
                    self.invalidate_browser(true);
                }
            }
        }
        Ok(())
    }

    /// Reopen the read-only optional index on an explicit library refresh.
    /// Maschine can replace its file, its shared favorites, or its pending content.
    pub fn refresh_maschine(&mut self) {
        let Some(path) = self.ni_path.as_ref() else { return };
        self.ni_stamp = Some(crate::ni::SourceStamp::read(path));
        match crate::ni::NiIndex::open(path) {
            Ok(ni) => {
                self.ni = Some(ni);
                self.ni_error = None;
            }
            Err(error) => {
                self.ni = None;
                self.ni_error = Some(error);
            }
        }
        self.invalidate_browser(true);
    }

    /// The latest commit that can remove or hide an item in an older snapshot.
    pub fn browser_visibility_generation(&self) -> u64 {
        self.browser_visibility_generation
    }

    pub(super) fn publish_favorite(&mut self, key: &str, on: bool) {
        for snapshot in self.browser_snapshots.values_mut() {
            snapshot.set_favorite(key, on);
        }
        self.record_local_source_revision();
        self.browser_generation += 1;
    }

    pub(super) fn invalidate_browser(&mut self, removes_visible: bool) {
        self.browser_snapshots.clear();
        self.record_local_source_revision();
        self.browser_generation += 1;
        if removes_visible {
            self.browser_visibility_generation = self.browser_generation;
        }
    }

    fn record_local_source_revision(&mut self) {
        if let Ok(revision) = crate::browser_index_store::source_revision(&self.own.db)
            && self
                .own
                .db
                .pragma_query_value(None, "data_version", |row| row.get::<_, i64>(0))
                .is_ok_and(|version| version == self.own_data_version)
        {
            self.own_source_revision = revision;
        }
    }
}

pub(super) fn eligible<'a>(choices: &'a [FacetChoice], wanted: &str) -> Option<&'a FacetChoice> {
    choices.iter().find(|choice| choice.key == wanted).or_else(|| {
        // Saved searches originally stored labels. Only a unique label is safe to recall.
        let mut matches = choices.iter().filter(|choice| token(&choice.label) == token(wanted));
        let choice = matches.next()?;
        matches.next().is_none().then_some(choice)
    })
}

pub(super) fn legacy_counts(choices: &[FacetChoice]) -> Vec<(String, usize)> {
    choices.iter().map(|choice| (choice.label.clone(), choice.count)).collect()
}
