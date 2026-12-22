//! The library worker owns the remembered choices. The UI only receives the
//! projection for the current context and sends explicit edits back here.
use std::collections::{BTreeSet, HashMap};

use deckard_library::{BrowserCatalog, BrowserContext, BrowserProjection, EffectiveFilters, FacetChoice, FilterSelection, Kind, Query};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterEdit {
    Replace,
    Add,
    Remove,
    Clear,
}

pub(super) enum FilterChange {
    Vendor(Option<String>),
    Product(Option<String>),
    Bank {
        level: usize,
        key: Option<String>,
        owner: Option<(String, Vec<String>)>,
    },
    Type(Vec<String>, Vec<String>, FilterEdit),
    Character(Vec<String>, FilterEdit),
    #[cfg(test)]
    LegacyPath(Vec<String>),
    #[cfg(test)]
    Reset,
}

#[derive(Debug)]
pub(super) struct CatalogError {
    pub generation: u64,
    pub message: String,
}

#[derive(Clone)]
pub(super) struct CatalogSnapshot {
    pub generation: u64,
    pub context: BrowserContext,
    pub catalog: BrowserCatalog,
    pub error: Option<String>,
}

struct Validation {
    generation: u64,
    query: Query,
    selection: FilterSelection,
    projection: BrowserProjection,
}

#[derive(Default)]
pub(super) struct BrowserFilters {
    selection: FilterSelection,
    vendors: HashMap<BrowserContext, String>,
    validation: Option<Validation>,
}

pub(super) fn context(q: &Query) -> BrowserContext {
    BrowserContext { kind: q.kind, user: q.user }
}

pub(super) fn choice_key(choices: &[FacetChoice], key_or_label: &str) -> Option<String> {
    if let Some(choice) = choices.iter().find(|c| c.key == key_or_label) {
        return Some(choice.key.clone());
    }
    let mut matching = choices.iter().filter(|c| c.label.eq_ignore_ascii_case(key_or_label));
    let choice = matching.next()?;
    matching.next().is_none().then(|| choice.key.clone())
}

pub(super) fn labels(q: &Query, p: &BrowserProjection) -> Query {
    let selected_label = |choices: &[FacetChoice], key: &str| choices.iter().find(|c| c.key == key).map(|c| c.label.clone());
    let mut q = q.clone();
    q.product = p.effective.product.as_ref().and_then(|k| selected_label(&p.products, k));
    q.bank.clear();
    q.browser_bank = p.effective.bank.iter().zip(&p.banks).filter_map(|(k, choices)| selected_label(choices, k)).collect();
    q.types = p
        .effective
        .types
        .first()
        .into_iter()
        .flat_map(|path| {
            path.iter().enumerate().filter_map(|(depth, key)| {
                let row = p.types.iter().find(|row| row.parent == path[..depth])?;
                selected_label(&row.choices, key)
            })
        })
        .collect();
    q.characters = p.characters.iter().filter(|c| p.effective.characters.contains(&c.key)).map(|c| c.label.clone()).collect();
    q
}

/// Type selections are sets of children keyed by the exact parent path. An
/// inactive branch may still have remembered descendants.
fn apply_type(selection: &mut FilterSelection, parent: &[String], keys: Vec<String>, edit: FilterEdit) {
    let siblings = selection.types.entry(parent.to_vec()).or_default();
    match edit {
        FilterEdit::Replace => *siblings = keys.into_iter().collect(),
        FilterEdit::Add => siblings.extend(keys),
        FilterEdit::Clear => selection.types.retain(|path, _| !path.starts_with(parent)),
        FilterEdit::Remove => {
            siblings.retain(|sibling| !keys.contains(sibling));
            selection.types.retain(|path, _| !path.starts_with(parent) || path.get(parent.len()).is_none_or(|key| !keys.contains(key)));
        }
    }
}

fn remember_path(selection: &mut FilterSelection, path: &[String]) {
    for (depth, key) in path.iter().enumerate() {
        selection.types.entry(path[..depth].to_vec()).or_default().insert(key.clone());
    }
}

#[cfg(test)]
fn replace_path(selection: &mut FilterSelection, path: Vec<String>) {
    if path.is_empty() {
        selection.types.clear();
    }
    for (depth, key) in path.iter().enumerate() {
        selection.types.insert(path[..depth].to_vec(), BTreeSet::from([key.clone()]));
    }
    selection.types.retain(|child, _| !child.starts_with(&path));
}

fn snapshot(filters: &EffectiveFilters) -> FilterSelection {
    let mut selection = FilterSelection {
        vendor: filters.vendor.clone(),
        product: filters.product.clone(),
        characters: filters.characters.clone(),
        ..Default::default()
    };
    if let Some(product) = &filters.product {
        selection.banks.insert(product.clone(), filters.bank.clone());
    }
    for path in &filters.types {
        remember_path(&mut selection, path);
    }
    selection
}

fn from_legacy(q: &Query, item: Option<&deckard_library::Item>) -> FilterSelection {
    let mut selection =
        FilterSelection { product: q.product.clone(), characters: q.characters.iter().cloned().collect(), ..Default::default() };
    remember_path(&mut selection, &q.types);
    if let Some(product) = &q.product {
        let mut path = q.browser_bank.clone();
        if path.is_empty() && !q.bank.is_empty() {
            let expected = q.bank.iter().filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>();
            if let Some(item) = item {
                let full = item.bank.iter().filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>();
                let bank = item.browser_bank().collect::<Vec<_>>();
                if full.starts_with(&expected) {
                    let depth = expected.len().saturating_sub(full.len().saturating_sub(bank.len()));
                    path = bank.into_iter().take(depth).map(str::to_owned).collect();
                } else if bank.starts_with(&expected) {
                    path = expected.into_iter().map(str::to_owned).collect();
                }
            }
        }
        selection.banks.insert(product.clone(), path);
    }
    selection
}

impl BrowserFilters {
    pub(super) fn project(&mut self, snapshot: &CatalogSnapshot, q: &Query) -> BrowserProjection {
        self.selection.vendor = self.vendors.get(&context(q)).cloned();
        if let Some(v) = &self.validation
            && v.generation == snapshot.generation
            && context(&v.query) == context(q)
            && v.query.products == q.products
            && v.query.vendor == q.vendor
            && v.query.favorites == q.favorites
            && v.query.text == q.text
            && v.selection == self.selection
        {
            return v.projection.clone();
        }
        let projection = snapshot.catalog.project(&self.selection, q);
        self.remember(snapshot, q, &projection);
        projection
    }

    fn remember(&mut self, snapshot: &CatalogSnapshot, q: &Query, projection: &BrowserProjection) {
        self.validation = Some(Validation {
            generation: snapshot.generation,
            query: q.clone(),
            selection: self.selection.clone(),
            projection: projection.clone(),
        });
    }

    pub(super) fn apply(&mut self, snapshot: &CatalogSnapshot, q: &Query, change: FilterChange) -> BrowserProjection {
        #[cfg(test)]
        if matches!(change, FilterChange::Reset) {
            self.selection = from_legacy(q, None);
            self.remember_vendor(context(q), None);
            return self.project(snapshot, q);
        }
        let type_edit = match &change {
            FilterChange::Type(..) => true,
            #[cfg(test)]
            FilterChange::LegacyPath(_) => true,
            _ => false,
        };
        let before = self.project(snapshot, q);
        match change {
            FilterChange::Vendor(wanted) => {
                let context = context(q);
                if !context.has_vendor_filter() {
                    return before;
                }
                let key = match wanted {
                    Some(value) => {
                        let Some(key) = choice_key(&before.vendors, &value) else { return before };
                        Some(key)
                    }
                    None => None,
                };
                self.remember_vendor(context, key);
            }
            FilterChange::Product(None) => {
                if let Some(previous) = self.selection.product.take() {
                    self.selection.banks.remove(&previous);
                }
            }
            FilterChange::Product(Some(value)) => {
                if let Some(product) = choice_key(&before.products, &value) {
                    self.selection.product = Some(product);
                }
            }
            FilterChange::Bank { level, key, owner } => {
                if let Some(product) = &before.effective.product
                    && let Some(choices) = before.banks.get(level)
                    && level <= before.effective.bank.len()
                    && owner.as_ref().is_none_or(|(owner, parent)| owner == product && before.effective.bank[..level] == parent[..])
                {
                    let selected = match key {
                        Some(value) => {
                            let Some(key) = choice_key(choices, &value) else { return before };
                            if before.effective.bank.get(level) == Some(&key) {
                                return before;
                            }
                            Some(key)
                        }
                        None => None,
                    };
                    let bank = before.effective.bank[..level].iter().cloned().chain(selected).collect::<Vec<_>>();
                    if bank.is_empty() {
                        self.selection.banks.remove(product);
                    } else {
                        self.selection.banks.insert(product.clone(), bank);
                    }
                }
            }
            FilterChange::Type(parent, keys, edit) => {
                let Some(row) = before.types.iter().find(|row| row.parent == parent) else { return before };
                let keys: Vec<_> = keys.iter().filter_map(|key| choice_key(&row.choices, key)).collect();
                if keys.is_empty() && edit != FilterEdit::Clear {
                    return before;
                }
                apply_type(&mut self.selection, &parent, keys, edit);
            }
            FilterChange::Character(keys, edit) => {
                let keys: BTreeSet<_> = keys.iter().filter_map(|key| choice_key(&before.characters, key)).collect();
                if keys.is_empty() && edit != FilterEdit::Clear {
                    return before;
                }
                match edit {
                    FilterEdit::Replace => self.selection.characters = keys,
                    FilterEdit::Add => self.selection.characters.extend(keys),
                    FilterEdit::Remove => self.selection.characters.retain(|key| !keys.contains(key)),
                    FilterEdit::Clear => self.selection.characters.clear(),
                }
            }
            #[cfg(test)]
            FilterChange::LegacyPath(path) => {
                replace_path(&mut self.selection, path);
            }
            #[cfg(test)]
            FilterChange::Reset => unreachable!(),
        };
        let after = snapshot.catalog.project(&self.selection, q);
        if type_edit {
            self.selection.characters.retain(|key| !before.effective.characters.contains(key) || after.effective.characters.contains(key));
        }
        self.remember(snapshot, q, &after);
        after
    }

    /// Apply the recalled filters as an explicit action. Bank preferences for
    /// other products still belong to those products.
    fn adopt(&mut self, context: BrowserContext, mut selection: FilterSelection, effective: &EffectiveFilters) {
        if let Some(key) = &effective.product {
            let remembered = selection.product.replace(key.clone()).and_then(|old| selection.banks.remove(&old));
            let mut bank = effective.bank.clone();
            if let Some(remembered) = remembered {
                bank.extend(remembered.into_iter().skip(effective.bank.len()));
            }
            selection.banks.insert(key.clone(), bank);
        }
        let previous_banks = std::mem::take(&mut self.selection.banks);
        for (product, bank) in previous_banks {
            selection.banks.entry(product).or_insert(bank);
        }
        selection.vendor = effective.vendor.clone().or(selection.vendor);
        self.remember_vendor(context, selection.vendor.clone());
        self.selection = selection;
    }

    fn remember_vendor(&mut self, context: BrowserContext, vendor: Option<String>) {
        if let Some(key) = &vendor {
            self.vendors.insert(context, key.clone());
        } else {
            self.vendors.remove(&context);
        }
        self.selection.vendor = vendor;
    }

    pub(super) fn locate(
        &mut self,
        mut catalog: impl FnMut(BrowserContext) -> Result<CatalogSnapshot, CatalogError>,
        base: &Query,
        find: &super::browser::Find,
    ) -> Result<(Query, BrowserProjection, Option<String>, u64), CatalogError> {
        let wanted = find.name.to_lowercase();
        let matches = |item: &deckard_library::Item| {
            item.name.to_lowercase() == wanted || item.path.file_stem().is_some_and(|stem| stem.to_string_lossy().to_lowercase() == wanted)
        };
        if let Some(recalled) = &find.recalled {
            let mut query = recalled.query.clone();
            let legacy_vendor = if recalled.filters.is_none() && context(&query).has_vendor_filter() { query.vendor.take() } else { None };
            let q = &query;
            let source = catalog(context(q))?;
            let mut found_legacy_bank = true;
            let mut selection = if let Some(effective) = &recalled.filters {
                snapshot(effective)
            } else if q.bank.is_empty() || !q.browser_bank.is_empty() {
                from_legacy(q, None)
            } else {
                // The old raw chain could omit empty slots. Match the saved Product
                // and bank before using the located row to translate that chain.
                let root = FilterSelection { vendor: legacy_vendor.clone(), product: q.product.clone(), ..Default::default() };
                let scope = Query { products: q.products.clone(), vendor: q.vendor.clone(), ..Default::default() };
                let p = source.catalog.project(&root, &scope);
                let bank_query = Query { bank: q.bank.clone(), ..Default::default() };
                let found = p.results.items.iter().find(|item| matches(item) && bank_query.admits(item));
                found_legacy_bank = found.is_some();
                from_legacy(q, found)
            };
            if legacy_vendor.is_some() {
                selection.vendor = legacy_vendor;
            }
            let p = source.catalog.project(&selection, q);
            let vendor_available = selection.vendor.is_none() || p.effective.vendor.is_some();
            let product_available = selection.product.is_none() || p.effective.product.is_some();
            let bank_available = selection
                .product
                .as_ref()
                .and_then(|key| selection.banks.get(key))
                .is_none_or(|chain| chain.len() == p.effective.bank.len());
            if found_legacy_bank && vendor_available && product_available && bank_available && p.results.items.iter().any(matches) {
                self.adopt(source.context, selection, &p.effective);
                self.remember(&source, q, &p);
                return Ok((labels(q, &p), p, source.error, source.generation));
            }
        }
        let companion = match base.kind {
            Kind::Loop => Some(Kind::OneShot),
            Kind::OneShot => Some(Kind::Loop),
            Kind::Sound => Some(Kind::Instrument),
            Kind::Instrument => Some(Kind::Sound),
            _ => None,
        };
        let recalled = find.recalled.as_ref().map(|saved| &saved.query);
        let remembered = recalled.map(|q| q.kind);
        let kinds = remembered
            .into_iter()
            .chain((remembered != Some(base.kind)).then_some(base.kind))
            .chain(companion.filter(|kind| Some(*kind) != remembered));
        for kind in kinds {
            let user = recalled.filter(|q| q.kind == kind).map_or(base.user, |q| q.user);
            for user in [user, !user] {
                let mut q = Query { kind, user, ..Default::default() };
                let source = catalog(context(&q))?;
                let p = source.catalog.project(&FilterSelection::default(), &q);
                if let Some(item) = p.results.items.iter().find(|item| matches(item)) {
                    q.product = source.catalog.product_key(item);
                    q.browser_bank = item.browser_bank().map(str::to_owned).collect();
                    q.types = item.types.first().and_then(|t| t.first()).cloned().into_iter().collect();
                    let selection = from_legacy(&q, Some(item));
                    let p = source.catalog.project(&selection, &q);
                    self.adopt(source.context, selection, &p.effective);
                    self.remember(&source, &q, &p);
                    return Ok((labels(&q, &p), p, source.error, source.generation));
                }
            }
        }
        let q = Query { kind: base.kind, user: base.user, ..Default::default() };
        let source = catalog(context(&q))?;
        // Keep the worker's choices in sync with the cleared filters it shows.
        self.selection = FilterSelection::default();
        self.remember_vendor(source.context, None);
        let p = self.project(&source, &q);
        Ok((q, p, source.error, source.generation))
    }
}

pub(super) fn snapshot_types(v: &serde_json::Value) -> Option<EffectiveFilters> {
    let strings = |v: &serde_json::Value| -> Option<Vec<String>> { v.as_array()?.iter().map(|s| s.as_str().map(str::to_owned)).collect() };
    Some(EffectiveFilters {
        vendor: v.get("vendor").and_then(|p| p.as_str()).map(str::to_owned),
        product: v.get("product").and_then(|p| p.as_str()).map(str::to_owned),
        bank: strings(v.get("bank")?)?,
        types: v.get("types")?.as_array()?.iter().map(strings).collect::<Option<_>>()?,
        characters: strings(v.get("characters")?)?.into_iter().collect(),
    })
}
