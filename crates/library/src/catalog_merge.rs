//! File ownership, optional Maschine enrichment, and favorite overrides shared by both query APIs.

use crate::{Item, Library, Query, Results, manual_visibility::Visibility, native_index};
use std::{collections::HashMap, path::PathBuf};

struct Sources<'a> {
    own: &'a crate::user::UserIndex,
    ni: Option<&'a crate::ni::NiIndex>,
    ni_error: &'a mut Option<String>,
    canonical_paths: &'a mut HashMap<PathBuf, PathBuf>,
}

impl Library {
    fn sources(&mut self) -> Sources<'_> {
        Sources { own: &self.own, ni: self.ni.as_ref(), ni_error: &mut self.ni_error, canonical_paths: &mut self.canonical_paths }
    }

    pub(super) fn merged_items(&mut self, q: &Query, native: Vec<Item>) -> Vec<Item> {
        let mut sources = self.sources();
        let local = sources.local_rows(q.kind, q.user).unwrap_or_default();
        let saved = if q.user { Vec::new() } else { sources.local_rows(q.kind, true).unwrap_or_default() };
        sources.merged_items(q, native, local, saved)
    }

    /// The header, ownership, favorite and detail reads must see the same commit
    /// even if a different connection publishes a scan while we read.
    pub(super) fn browser_snapshot_data(&mut self, q: &Query) -> Result<(crate::browser_facets::ProductIdentities, Vec<Item>), String> {
        let mut sources = self.sources();
        let db = sources.own;
        let tx = db.db.unchecked_transaction().map_err(|error| error.to_string())?;
        let native = native_index::browser_headers(db, q)?;
        let local = sources.local_rows(q.kind, q.user)?;
        let saved = if q.user { Vec::new() } else { sources.local_rows(q.kind, true)? };
        let candidates = sources.merged_items(q, native, local, saved);
        let identities = crate::browser_facets::ProductIdentities::from_sources(db, sources.ni);
        let items = deduplicate_native_snapshots(sources.browser_details(q, candidates)?);
        tx.commit().map_err(|error| error.to_string())?;
        Ok((identities, items))
    }
}

impl Sources<'_> {
    fn local_rows(&self, kind: crate::Kind, user: bool) -> Result<Vec<Item>, String> {
        self.own.query(&Query { kind, user, ..Default::default() }).map(|results| results.items)
    }

    fn merged_items(&mut self, q: &Query, native: Vec<Item>, local: Vec<Item>, saved: Vec<Item>) -> Vec<Item> {
        let theirs = match &self.ni {
            Some(ni) => match ni.query(&Query { kind: q.kind, user: q.user, ..Default::default() }) {
                Ok(r) => {
                    *self.ni_error = None;
                    r
                }
                Err(e) => {
                    *self.ni_error = Some(e);
                    Results::default()
                }
            },
            None => Results::default(),
        };
        // Maschine's favourites and DECKARD's: NI's file is never written, so one taken off
        // here is remembered here. Ensemble containers share one file across hundreds of
        // snapshots, so key DECKARD's overrides by `<path>#<uuid>` and preserve NI's per-row
        // favorite status instead of merging by file path alone.
        let (favorites, not_favorites) = (self.own.favorite_keys(), self.own.not_favorite_keys());
        let owned: Vec<_> = native_index::owned_roots(&self.own.db).into_iter().map(|p| p.canonicalize().unwrap_or(p)).collect();
        let unavailable: Vec<_> =
            native_index::unavailable_roots(&self.own.db).into_iter().map(|p| p.canonicalize().unwrap_or(p)).collect();
        let manual_visibility = Visibility::read(&self.own.db).unwrap_or_default();
        let paths = &mut self.canonical_paths;
        let mut key = |path: &PathBuf, uuid: Option<&str>| {
            (
                paths.entry(path.clone()).or_insert_with(|| path.canonicalize().unwrap_or_else(|_| path.clone())).clone(),
                if Item::is_ensemble_container(path) { uuid.filter(|u| !u.is_empty()).map(str::to_owned) } else { None },
            )
        };
        // Optional Maschine rows may still group a file under its old product.
        // Suppress those rows without loading native presets from other products.
        let shadowed: std::collections::HashSet<_> = if !q.user
            && q.product.is_some()
            && theirs.items.iter().any(|i| owned.iter().any(|root| key(&i.path, None).0.starts_with(root)))
        {
            native_index::other_product_paths(self.own, q)
                .unwrap_or_default()
                .iter()
                .map(|(path, uuid)| key(path, uuid.as_deref()))
                .collect()
        } else {
            Default::default()
        };
        let mut merge_key = |item: &Item| key(&item.path, item.uuid.as_deref());
        let saved: std::collections::HashSet<_> = saved.iter().map(&mut merge_key).collect();
        let mut merged = std::collections::BTreeMap::new();
        for item in theirs.items {
            let key = merge_key(&item);
            if manual_visibility.hides(&item.path) || (key.0 != item.path && manual_visibility.hides(&key.0)) {
                continue;
            }
            let bare_native_ensemble = Item::is_ensemble_container(&item.path)
                && item.uuid.as_deref().is_none_or(|id| id.trim().is_empty())
                && owned.iter().any(|root| key.0.starts_with(root));
            if !item.user && (bare_native_ensemble || shadowed.contains(&key) || unavailable.iter().any(|root| key.0.starts_with(root))) {
                continue;
            }
            merged.insert(key, item);
        }
        for mut item in native {
            if item.kind != q.kind || saved.contains(&merge_key(&item)) {
                continue;
            }
            if let Some(old) = merged.get(&merge_key(&item)) {
                inherit_maschine_metadata(&mut item, old);
            }
            merged.insert(merge_key(&item), item);
        }
        for item in local {
            if item.user || !owned.iter().any(|r| merge_key(&item).0.starts_with(r)) {
                merged.insert(merge_key(&item), item);
            }
        }
        let mut items: Vec<_> = merged.into_values().filter(|i| i.user == q.user && (q.user || !saved.contains(&merge_key(i)))).collect();
        for i in &mut items {
            let key = i.favorite_key();
            let legacy_key =
                i.native_key.is_some() || i.uuid.as_deref().filter(|u| !u.is_empty()).is_some_and(|_| Item::is_ensemble_container(&i.path));
            let suppressed = not_favorites.contains(&key) || (!legacy_key && not_favorites.contains(&*i.path.to_string_lossy()));
            let added = favorites.contains(&key) || (!legacy_key && favorites.contains(&*i.path.to_string_lossy()));
            i.favorite = !suppressed && (added || i.favorite);
        }
        items
    }

    fn browser_details(&self, q: &Query, candidates: Vec<Item>) -> Result<Vec<Item>, String> {
        let keys: Vec<_> = candidates.iter().filter_map(|item| item.native_key.as_deref()).collect();
        let mut details = native_index::browser_details(self.own, q, &keys)?;
        Ok(candidates
            .into_iter()
            .filter_map(|header| {
                let Some(key) = &header.native_key else { return Some(header) };
                let mut item = details.remove(key)?;
                inherit_maschine_metadata(&mut item, &header);
                Some(item)
            })
            .collect())
    }
}

fn inherit_maschine_metadata(item: &mut Item, old: &Item) {
    if item.types.is_empty() {
        item.types = old.types.clone();
    }
    if item.characters.is_empty() {
        item.characters = old.characters.clone();
    }
    if item.bank.is_empty() {
        item.bank = old.bank.clone();
    }
    if item.vendor.trim().is_empty() {
        item.vendor = old.vendor.clone();
    }
    if item.author.is_empty() {
        item.author = old.author.clone();
    }
    if item.tempo.is_none() {
        item.tempo = old.tempo;
    }
    item.favorite = old.favorite;
    item.preview_subpath = old.preview_subpath.clone();
    if item.uuid.is_none() {
        item.uuid = old.uuid.clone();
    }
}

// Factory and Selection installations can ship the same snapshot in separate
// copies of an ensemble. Keep the first published path for a matching identity.
fn deduplicate_native_snapshots(mut items: Vec<Item>) -> Vec<Item> {
    let mut seen = std::collections::HashSet::new();
    let mut duplicates = std::collections::HashSet::new();
    for (index, item) in items.iter().enumerate() {
        let (Some(reference), Some(ensemble)) = (&item.reaktor_snapshot, item.path.file_name()) else { continue };
        if !seen.insert((ensemble, reference.selector, &item.name, &item.product, &item.bank, &item.types, &item.characters)) {
            duplicates.insert(index);
        }
    }
    let mut index = 0;
    items.retain(|_| {
        let keep = !duplicates.contains(&index);
        index += 1;
        keep
    });
    items
}
