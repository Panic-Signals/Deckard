use super::{DecodedImage, decode};
use deckard_ni_content::{Availability, Installation, resources};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

#[derive(Clone, Debug, Eq, Hash, PartialEq)]
struct Fingerprint {
    installation: String,
    version: Option<String>,
    path: PathBuf,
    length: u64,
    modified: SystemTime,
}

pub(super) struct Product {
    registration: String,
    name: String,
    pub(super) images: [DecodedImage; 2],
}

impl Product {
    pub(super) fn alias_for(&self, name: &str) -> Option<&str> {
        if self.registration == self.name {
            None
        } else if name == self.registration {
            Some(&self.name)
        } else {
            Some(&self.registration)
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct EmbeddedCatalog {
    cache: HashMap<Fingerprint, Option<Arc<Product>>>,
    products: HashMap<String, Option<Arc<Product>>>,
}

impl EmbeddedCatalog {
    pub(super) fn build(installations: &[Installation], previous: &Self) -> Self {
        let mut catalog = Self::default();
        let registered: HashSet<_> = installations.iter().map(|install| install.name.to_lowercase()).collect();
        for install in installations.iter().filter(|i| i.availability == Availability::Available) {
            let Some(root) = &install.root else { continue };
            let Ok(entries) = std::fs::read_dir(root) else { continue };
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("nicnt")) {
                    continue;
                }
                let Ok(metadata) = entry.metadata() else { continue };
                if !metadata.is_file() || metadata.len() > resources::MAX_NICNT_BYTES as u64 {
                    continue;
                }
                let Ok(modified) = metadata.modified() else { continue };
                let fingerprint = Fingerprint {
                    installation: install.id.clone(),
                    version: install.version.clone(),
                    path,
                    length: metadata.len(),
                    modified,
                };
                let product = previous.cache.get(&fingerprint).cloned().unwrap_or_else(|| read_product(&fingerprint.path, &install.name));
                if let Some(product) = &product {
                    claim(&mut catalog.products, &product.registration, product);
                    if product.name != product.registration && !registered.contains(&product.name) {
                        claim(&mut catalog.products, &product.name, product);
                    }
                }
                catalog.cache.insert(fingerprint, product);
            }
        }
        catalog
    }

    pub(super) fn product(&self, name: &str) -> Option<&Product> {
        self.products.get(name)?.as_deref()
    }

    pub(super) fn alias_for<'a>(&self, product: &'a Product, name: &str) -> Option<&'a str> {
        let alias = product.alias_for(name)?;
        std::ptr::eq(self.product(alias)?, product).then_some(alias)
    }
}

fn claim(products: &mut HashMap<String, Option<Arc<Product>>>, name: &str, product: &Arc<Product>) {
    products.entry(name.to_owned()).and_modify(|existing| *existing = None).or_insert_with(|| Some(Arc::clone(product)));
}

fn read_product(path: &Path, registration: &str) -> Option<Arc<Product>> {
    let mut bytes = Vec::new();
    File::open(path).ok()?.take(resources::MAX_NICNT_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    let artwork = resources::nicnt_artwork(&bytes, registration)?;
    let images = [artwork.thumbnail, artwork.logo].map(|role| role.into_iter().flatten().find_map(decode));
    Some(Arc::new(Product { registration: registration.to_lowercase(), name: artwork.name.to_lowercase(), images }))
}
