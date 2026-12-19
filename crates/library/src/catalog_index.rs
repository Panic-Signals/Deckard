//! Membership lists use row IDs in merge order. The separate display order is a
//! stable name sort, so equal names keep their canonical path and snapshot UUID order.
use crate::{
    BrowserContext, BrowserProjection, BrowserResults, BrowserRows, FacetChoice, FilterSelection, Item, Kind, Query, TypeFacet,
    browser_facets::{ProductIdentities, eligible, legacy_counts, qualify, vendor_key},
};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

type Memberships = BTreeMap<String, Vec<usize>>;

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct CatalogIndex {
    pub(super) identities: ProductIdentities,
    pub(super) favorite_ids: HashMap<String, usize>,
    names: Vec<String>,
    order: Arc<[usize]>,
    products: Memberships,
    scoped_products: Memberships,
    vendors: Memberships,
    vendor_labels: BTreeMap<String, String>,
    banks: BTreeMap<String, Memberships>,
    types: BTreeMap<Vec<String>, Memberships>,
    characters: Memberships,
    third_level: bool,
    vendor_filter: bool,
}

// An unrestricted domain needs no allocation; after narrowing, membership and
// union tests are constant-time even when the same preset has several tag paths.
#[derive(Default)]
struct Domain(Option<Vec<bool>>);

impl Domain {
    fn contains(&self, id: usize) -> bool {
        self.0.as_ref().is_none_or(|rows| rows[id])
    }

    fn narrow<'a>(&mut self, size: usize, lists: impl Iterator<Item = &'a Vec<usize>>) {
        let mut next = vec![false; size];
        for &id in lists.flatten() {
            next[id] = self.contains(id);
        }
        self.0 = Some(next);
    }

    fn choices<'a>(&self, memberships: Option<&'a Memberships>, label: impl Fn(&'a str, usize) -> &'a str) -> Vec<FacetChoice> {
        let mut choices = Vec::new();
        for (key, members) in memberships.into_iter().flatten() {
            let (first, count) = if let Some(mask) = &self.0 {
                let mut found = members.iter().copied().filter(|&id| mask[id]);
                let Some(first) = found.next() else { continue };
                (first, 1 + found.count())
            } else {
                (members[0], members.len())
            };
            choices.push(FacetChoice { key: key.clone(), label: label(key, first).into(), count });
        }
        choices.sort_by_cached_key(|choice| (choice.label.to_lowercase(), choice.key.clone()));
        choices
    }
}

fn add_member(memberships: &mut Memberships, key: &str, id: usize) {
    let list = memberships.entry(key.to_owned()).or_default();
    if list.last() != Some(&id) {
        list.push(id);
    }
}

impl CatalogIndex {
    pub(super) fn new(context: BrowserContext, identities: ProductIdentities, items: &[Arc<Item>]) -> Self {
        let names: Vec<_> = items.iter().map(|item| item.name.to_lowercase()).collect();
        let mut order: Vec<_> = (0..items.len()).collect();
        order.sort_by(|&a, &b| names[a].cmp(&names[b]));
        let third_level = matches!(context.kind, Kind::Project | Kind::Group | Kind::Sound);
        let mut index = Self {
            identities,
            favorite_ids: HashMap::with_capacity(items.len()),
            names,
            order: order.into(),
            products: Memberships::new(),
            scoped_products: Memberships::new(),
            vendors: Memberships::new(),
            vendor_labels: BTreeMap::new(),
            banks: BTreeMap::new(),
            types: BTreeMap::new(),
            characters: Memberships::new(),
            third_level,
            vendor_filter: context.has_vendor_filter(),
        };
        for (id, item) in items.iter().enumerate() {
            index.favorite_ids.insert(item.favorite_key(), id);
            for label in item.product.iter().chain(item.bank.first()) {
                add_member(&mut index.scoped_products, &label.to_ascii_lowercase(), id);
            }
            let vendor = index.identities.vendor(item);
            let product = index.identities.key_for_vendor(item, vendor.as_ref().map_or("", |(key, _)| key));
            if let Some((key, label)) = vendor {
                add_member(&mut index.vendors, &key, id);
                index.vendor_labels.entry(key).or_insert(label);
            }
            if let Some(product) = product {
                add_member(&mut index.products, &product, id);
                let mut parent = qualify("bank", &product);
                for label in item.browser_bank() {
                    let key = qualify(&parent, &label.to_lowercase());
                    add_member(index.banks.entry(parent).or_default(), &key, id);
                    parent = key;
                }
            }
            for tags in &item.types {
                let mut parent = Vec::new();
                for tag in tags.iter().map(|tag| tag.trim()).take(if third_level { 3 } else { 2 }).take_while(|tag| !tag.is_empty()) {
                    add_member(index.types.entry(parent.clone()).or_default(), tag, id);
                    parent.push(tag.into());
                }
            }
            if !third_level {
                for tag in item.characters.iter().map(|tag| tag.trim()).filter(|tag| !tag.is_empty()) {
                    add_member(&mut index.characters, tag, id);
                }
            }
        }
        index
    }

    pub(super) fn project(&self, items: &Arc<[Arc<Item>]>, selection: &FilterSelection, scope: &Query) -> BrowserProjection {
        let mut domain = Domain::default();
        if !scope.products.is_empty() {
            domain.narrow(items.len(), scope.products.iter().filter_map(|p| self.scoped_products.get(&p.to_ascii_lowercase())));
        }
        if let Some(vendor) = &scope.vendor {
            domain.narrow(items.len(), vendor_key(vendor).as_ref().and_then(|key| self.vendors.get(key)).into_iter());
        }
        let mut projection = BrowserProjection::default();
        if self.vendor_filter {
            projection.vendors = domain.choices(Some(&self.vendors), |key, _| &self.vendor_labels[key]);
            if let Some(key) = selection.vendor.as_deref().and_then(vendor_key)
                && projection.vendors.iter().any(|choice| choice.key == key)
            {
                domain.narrow(items.len(), self.vendors.get(&key).into_iter());
                projection.effective.vendor = Some(key);
            }
        }
        projection.products = domain.choices(Some(&self.products), |_, id| items[id].product.as_deref().unwrap());
        if let Some(product) = selection.product.as_deref().and_then(|wanted| eligible(&projection.products, wanted)) {
            let key = &product.key;
            projection.effective.product = Some(key.clone());
            domain.narrow(items.len(), self.products.get(key).into_iter());
            let wanted = selection.banks.get(key).or_else(|| selection.product.as_ref().and_then(|label| selection.banks.get(label)));
            let mut parent = qualify("bank", key);
            for (level, choices) in projection.banks.iter_mut().enumerate() {
                let lists = self.banks.get(&parent);
                *choices = domain.choices(lists, |_, id| items[id].browser_bank().nth(level).unwrap());
                let Some(bank) = wanted.and_then(|path| path.get(level)).and_then(|key| eligible(choices, key)) else { break };
                domain.narrow(items.len(), lists.and_then(|m| m.get(&bank.key)).into_iter());
                projection.effective.bank.push(bank.key.clone());
                parent.clone_from(&bank.key);
            }
        }

        self.type_branch(selection, &domain, &mut projection, Vec::new());
        if !projection.effective.types.is_empty() {
            domain.narrow(
                items.len(),
                projection.effective.types.iter().filter_map(|path| {
                    let (child, parent) = path.split_last()?;
                    self.types.get(parent)?.get(child)
                }),
            );
        }
        if !self.third_level {
            projection.characters = domain.choices(Some(&self.characters), |key, _| key);
            projection.effective.characters = projection
                .characters
                .iter()
                .filter(|choice| selection.characters.contains(&choice.key))
                .map(|choice| choice.key.clone())
                .collect();
            if !projection.effective.characters.is_empty() {
                domain.narrow(items.len(), projection.effective.characters.iter().filter_map(|key| self.characters.get(key)));
            }
        }
        let text = scope.text.to_lowercase();
        let order = if domain.0.is_none() && !scope.favorites && text.is_empty() {
            self.order.clone()
        } else {
            self.order
                .iter()
                .copied()
                .filter(|&id| {
                    domain.contains(id) && (!scope.favorites || items[id].favorite) && (text.is_empty() || self.names[id].contains(&text))
                })
                .collect()
        };
        let legacy_parent = projection.effective.types.first().map(Vec::as_slice).unwrap_or_default();
        projection.results = Arc::new(BrowserResults {
            items: BrowserRows::new(items.clone(), order),
            products: projection.products.iter().map(|choice| choice.label.clone()).collect(),
            bank_choices: projection.banks.each_ref().map(|levels| levels.iter().map(|choice| choice.label.clone()).collect()),
            types: projection
                .types
                .iter()
                .find(|facet| facet.parent == legacy_parent)
                .map_or_else(Vec::new, |facet| legacy_counts(&facet.choices)),
            characters: legacy_counts(&projection.characters),
        });
        projection
    }

    fn type_branch(&self, selection: &FilterSelection, domain: &Domain, projection: &mut BrowserProjection, parent: Vec<String>) {
        let choices = domain.choices(self.types.get(&parent), |key, _| key);
        let selected: Vec<_> = choices
            .iter()
            .filter(|choice| selection.types.get(&parent).is_some_and(|wanted| wanted.contains(&choice.key)))
            .map(|choice| [parent.as_slice(), std::slice::from_ref(&choice.key)].concat())
            .collect();
        if !choices.is_empty() {
            projection.types.push(TypeFacet { parent: parent.clone(), choices });
        }
        if selected.is_empty() && !parent.is_empty() {
            projection.effective.types.push(parent);
        }
        for path in selected {
            self.type_branch(selection, domain, projection, path);
        }
    }
}
