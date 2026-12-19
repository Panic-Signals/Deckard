use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

#[path = "ni_pictures_embedded.rs"]
mod embedded;
use embedded::EmbeddedCatalog;

/// Whether DECKARD has a picture of the plug-in with this key.
pub fn has(key: &str) -> bool {
    PICTURES.iter().any(|(k, ..)| *k == key)
}

/// Give DECKARD's controller layer the pictures (thumbnails and logos).
pub fn give(s: &mut deckard_surface::Surface) {
    for (key, thumb, logo) in PICTURES {
        for (bytes, is_thumb) in [(*thumb, true), (*logo, false)] {
            if let Some((w, h, px)) = decode(bytes) {
                s.add_picture(key, is_thumb, w, h, px);
            }
        }
    }
}

/// The picture key for a chain slot (`s.name`): the pictures of the library its preset
/// came from (`library`, from the slot's tags: a Kontakt instrument's own, as Maschine
/// shows it) if `NI Resources\image` has them; else DECKARD's own built-in picture if it
/// has one, else the plug-in's thumbnail and logo from `NI Resources\image` (loaded on
/// demand into `s`).
pub fn slot_key(s: &deckard_surface::Surface, name: &str, library: &str) -> Option<String> {
    let ni = picture_catalog();
    refresh_surface(s, ni.revision);
    let lib = deckard_lua_host::plugin_picture_key(library);
    if !lib.is_empty() && !has(&lib) {
        let key = format!("library:{lib}");
        if s.has_picture(&key, true) || s.has_picture(&key, false) || ni.load_slot(s, library, &key) {
            return Some(key);
        }
    }
    let key = deckard_lua_host::plugin_picture_key(name);
    if key.is_empty() {
        return None;
    }
    if has(&key) || s.has_picture(&key, true) || s.has_picture(&key, false) {
        return Some(key);
    }
    ni.load_slot(s, name, &key).then_some(key)
}

/// Ensure the controller's surface has the browser tile (`thumb = true`) and right-screen
/// logo (`thumb = false`) for `product` under `"artwork:<lower>"`.
pub fn ensure_browser_product(s: &deckard_surface::Surface, product: &str) {
    let ni = picture_catalog();
    refresh_surface(s, ni.revision);
    let lower = product.trim().to_lowercase();
    if lower.is_empty() {
        return;
    }
    let key = format!("artwork:{lower}");
    if s.has_picture(&key, true) && s.has_picture(&key, false) {
        return;
    }
    ni.load_browser_product(s, &lower, &key);
}

impl crate::App {
    /// The library each slot of the focused chain was loaded from (its tags' first
    /// level), for a hosted plug-in; empty for the rest (DECKARD's own modules are tagged
    /// "Maschine").
    pub(crate) fn slot_libraries(&self) -> Vec<String> {
        let native = deckard_plugins::native::VENDOR;
        let Some(doc) = self.doc.as_ref().map(|d| d.borrow()) else { return Vec::new() };
        let c = self.chain();
        let banks = doc.slot_banks(c);
        doc.chain_slots(c)
            .unwrap_or_default()
            .iter()
            .zip(banks)
            .map(|(x, bank)| match &x.plugin {
                Some(p) if !p.id.starts_with(native) => bank.into_iter().next().unwrap_or_default(),
                _ => String::new(),
            })
            .collect()
    }
}

#[derive(Clone, Default)]
struct Entry {
    artwork: Option<PathBuf>,
    plugin: Option<PathBuf>,
    logo: Option<PathBuf>,
}

impl Entry {
    fn merge(&mut self, other: &Self) {
        if self.artwork.is_none() {
            self.artwork.clone_from(&other.artwork);
        }
        if self.plugin.is_none() {
            self.plugin.clone_from(&other.plugin);
        }
        if self.logo.is_none() {
            self.logo.clone_from(&other.logo);
        }
    }
}

type Image = (usize, usize, Vec<[u8; 4]>);
type DecodedImage = Option<Image>;

struct LooseImage {
    length: u64,
    modified: Option<SystemTime>,
    image: DecodedImage,
}

type LooseImages = HashMap<PathBuf, Arc<LooseImage>>;

#[derive(Default)]
struct NiPictures {
    revision: u64,
    by_name: HashMap<String, Entry>,
    by_key: HashMap<String, Entry>,
    decoded: LooseImages,
    aliases: HashMap<String, Entry>,
    exact_aliases: HashMap<String, Entry>,
    fallback: Option<Box<NiPictures>>,
    embedded: EmbeddedCatalog,
}

/// NI's shared pictures folder (`NI Resources/image`) on this computer.
pub(crate) fn ni_image_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("DECKARD_NI_IMAGE_DIR") {
        let p = PathBuf::from(dir);
        return p.is_dir().then_some(p);
    }
    let mut candidates =
        vec![PathBuf::from(r"C:\Users\Public\Documents\NI Resources\image"), PathBuf::from("/Users/Shared/NI Resources/image")];
    if let Some(pub_dir) = std::env::var_os("PUBLIC") {
        candidates.insert(0, PathBuf::from(pub_dir).join(r"Documents\NI Resources\image"));
    }
    candidates.into_iter().find(|p| p.is_dir())
}

fn strip_hash(name: &str) -> &str {
    if name.len() > 33 && name.is_char_boundary(name.len() - 33) {
        let (stem, suffix) = name.split_at(name.len() - 33);
        if suffix.starts_with('_') && suffix[1..].bytes().all(|b| b.is_ascii_hexdigit()) {
            return stem;
        }
    }
    name
}

fn compatibility_keys(key: &str) -> Vec<&str> {
    let mut keys = Vec::new();
    let stem = key.strip_suffix("fx").filter(|s| !s.is_empty()).unwrap_or(key);
    if stem != key {
        keys.push(stem);
    }
    let unversioned = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    if !unversioned.is_empty() && unversioned != stem {
        keys.push(unversioned);
    }
    keys
}

impl NiPictures {
    fn walk(dir: &Path, depth: usize, ni: &mut Self, previous: &LooseImages) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for path in dirs {
            let artwork = ni.loose_image(&path, &["MST_artwork.png", "VB_artwork.png"], previous);
            let plugin = ni.loose_image(&path, &["MST_plugin.png"], previous);
            let logo = ni.loose_image(&path, &["MST_logo.png", "VB_logo.png"], previous);
            if artwork.is_some() || plugin.is_some() || logo.is_some() {
                if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                    let entry = Entry { artwork, plugin, logo };
                    let lower = name.trim().to_lowercase();
                    let clean = strip_hash(&lower).trim().to_string();
                    ni.by_name.entry(lower).or_default().merge(&entry);
                    ni.by_name.entry(clean.clone()).or_default().merge(&entry);
                    // Metadata aliases are deliberately separate from normal name/key lookup.
                    let mut metadata: Vec<_> = std::fs::read_dir(&path)
                        .into_iter()
                        .flatten()
                        .flatten()
                        .map(|e| e.path())
                        .filter(|p| p.extension().is_some_and(|e| e == "meta"))
                        .collect();
                    metadata.sort();
                    for file in metadata {
                        use std::io::Read;
                        let Ok(file) = std::fs::File::open(file) else { continue };
                        let mut bytes = Vec::new();
                        if file.take(65537).read_to_end(&mut bytes).is_err() {
                            continue;
                        }
                        if let Some(aliases) = deckard_ni_content::resources::image_aliases(&bytes) {
                            for alias in aliases {
                                ni.exact_aliases.entry(alias.trim().to_lowercase()).or_default().merge(&entry);
                                let key = deckard_lua_host::plugin_picture_key(&alias);
                                if !key.is_empty() {
                                    ni.aliases.entry(key).or_default().merge(&entry);
                                }
                            }
                        }
                    }
                    let key = deckard_lua_host::plugin_picture_key(&clean);
                    if !key.is_empty() {
                        ni.by_key.entry(key).or_default().merge(&entry);
                    }
                }
            }
            if depth > 1 {
                Self::walk(&path, depth - 1, ni, previous);
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<Entry> {
        let lower = strip_hash(&name.trim().to_lowercase()).trim().to_string();
        let key = deckard_lua_host::plugin_picture_key(&lower);
        self.lookup_identity(&lower, &key).or_else(|| compatibility_keys(&key).into_iter().find_map(|k| self.lookup_identity(k, k)))
    }

    /// Match one product identity across the catalogs. Later matches fill missing
    /// assets while retaining the primary catalog's images and declared aliases.
    fn lookup_identity(&self, name: &str, key: &str) -> Option<Entry> {
        let mut matches = std::iter::once(self)
            .chain(self.fallback.as_deref())
            .flat_map(|catalog| [catalog.by_name.get(name), catalog.by_key.get(key), catalog.aliases.get(key)])
            .flatten();
        let mut found = matches.next()?.clone();
        for entry in matches {
            found.merge(entry);
        }
        Some(found)
    }

    fn loose_image(&mut self, dir: &Path, names: &[&str], previous: &LooseImages) -> Option<PathBuf> {
        names.iter().find_map(|name| {
            let path = dir.join(name);
            if let Some(cached) = self.decoded.get(&path) {
                return cached.image.is_some().then_some(path);
            }
            let metadata = std::fs::metadata(&path).ok().filter(|m| m.is_file())?;
            let length = metadata.len();
            let modified = metadata.modified().ok();
            let cached = match previous.get(&path) {
                Some(cached) if modified.is_some() && cached.modified == modified && cached.length == length => Arc::clone(cached),
                _ => Arc::new(LooseImage { length, modified, image: decode(&std::fs::read(&path).ok()?) }),
            };
            let valid = cached.image.is_some();
            self.decoded.insert(path.clone(), cached);
            valid.then_some(path)
        })
    }

    fn image(&self, path: &Option<PathBuf>) -> Option<&Image> {
        self.decoded.get(path.as_ref()?)?.image.as_ref()
    }

    fn load_slot(&self, s: &deckard_surface::Surface, name: &str, key: &str) -> bool {
        let Some(entry) = self.lookup(name) else { return false };
        let artwork = self.image(&entry.artwork);
        let plugin = self.image(&entry.plugin);
        let logo = self.image(&entry.logo);
        add_images(s, key, [plugin.or(artwork).or(logo), logo.or(plugin).or(artwork)])
    }

    fn add_installation_resources(&mut self, installations: &[deckard_ni_content::Installation], previous: &EmbeddedCatalog) {
        self.embedded = EmbeddedCatalog::build(installations, previous);
    }

    fn browser_images(&self, name: &str) -> [Option<&Image>; 2] {
        let lower = name.trim().to_lowercase();
        let name = strip_hash(&lower).trim();
        let key = deckard_lua_host::plugin_picture_key(name);
        let embedded = self.embedded.product(name);
        let alias = embedded.and_then(|product| self.embedded.alias_for(product, name));
        let mut exact = Entry::default();
        for identity in std::iter::once(name).chain(alias) {
            for catalog in std::iter::once(self).chain(self.fallback.as_deref()) {
                for entry in [catalog.by_name.get(identity), catalog.exact_aliases.get(identity)].into_iter().flatten() {
                    exact.merge(entry);
                }
            }
        }

        let [embedded_tile, embedded_logo] = embedded.map_or([None; 2], |product| product.images.each_ref().map(Option::as_ref));
        let mut images = [self.image(&exact.artwork).or(embedded_tile), self.image(&exact.logo).or(embedded_logo)];
        if images.iter().any(Option::is_none) {
            // Normalized keys discard whitespace and parenthesized text. An exact
            // embedded role must win before these compatibility matches can fill it.
            for identity in std::iter::once(name).chain(alias) {
                if let Some(entry) = self.lookup_identity(identity, &deckard_lua_host::plugin_picture_key(identity)) {
                    exact.merge(&entry);
                }
            }
            if exact.artwork.is_none()
                && exact.plugin.is_none()
                && exact.logo.is_none()
                && let Some(entry) = compatibility_keys(&key).into_iter().find_map(|k| self.lookup_identity(k, k))
            {
                exact = entry;
            }
            let artwork = self.image(&exact.artwork);
            let plugin = self.image(&exact.plugin);
            let logo = self.image(&exact.logo);
            images[0] = images[0].or(artwork).or(plugin).or(logo);
            images[1] = images[1].or(logo).or(artwork).or(plugin);
        }
        // The Factory Library 2 presets are listed under Kontakt in the Browser.
        if name == "kontakt" && images[0].is_none() {
            images[0] = self.browser_images("kontakt factory library 2")[0];
        }
        images
    }

    fn load_browser_product(&self, s: &deckard_surface::Surface, product: &str, key: &str) -> bool {
        add_images(s, key, self.browser_images(product))
    }
}

fn add_images(surface: &deckard_surface::Surface, key: &str, images: [Option<&Image>; 2]) -> bool {
    for (is_thumb, image) in [true, false].into_iter().zip(images) {
        if let Some((w, h, px)) = image {
            if !surface.has_picture(key, is_thumb) {
                surface.add_picture(key, is_thumb, *w, *h, px.clone());
            }
        }
    }
    images.iter().any(Option::is_some)
}

static NI: LazyLock<Mutex<Arc<NiPictures>>> = LazyLock::new(Default::default);

fn picture_catalog() -> Arc<NiPictures> {
    Arc::clone(&NI.lock().expect("ni pictures lock"))
}

/// Called by the catalog worker: enumerate and decode resource files off the UI thread.
pub fn set_content_catalog(revision: u64, installations: &[deckard_ni_content::Installation]) {
    let previous = picture_catalog();
    let ni = catalog_installations(revision, installations, &previous);
    *NI.lock().expect("ni pictures lock") = Arc::new(ni);
}

fn catalog_installations(revision: u64, installations: &[deckard_ni_content::Installation], previous: &NiPictures) -> NiPictures {
    let mut roots = Vec::new();
    if let Some(path) = std::env::var_os("DECKARD_NI_IMAGE_DIR") {
        roots.push(PathBuf::from(path));
    }
    for i in installations {
        if let Some(root) = &i.root {
            roots.push(root.join("PAResources/image"));
        }
    }
    for i in installations {
        roots.extend(i.image_roots.clone());
    }
    if let Some(root) = ni_image_root() {
        roots.push(root);
    }
    let fallback_roots: Vec<_> = installations.iter().flat_map(|i| i.fallback_image_roots.clone()).collect();
    let mut ni = scan_pictures(revision, &roots, &fallback_roots, &previous.decoded);
    ni.add_installation_resources(installations, &previous.embedded);
    ni
}

fn scan_pictures(revision: u64, roots: &[PathBuf], fallback_roots: &[PathBuf], previous: &LooseImages) -> NiPictures {
    let mut seen = std::collections::HashSet::new();
    let mut ni = NiPictures { revision, ..Default::default() };
    for root in roots {
        if seen.insert(root.clone()) {
            NiPictures::walk(root, 3, &mut ni, previous);
        }
    }
    let mut fallback = NiPictures::default();
    for root in fallback_roots {
        if seen.insert(root.clone()) {
            NiPictures::walk(root, 3, &mut fallback, previous);
        }
    }
    ni.decoded.extend(std::mem::take(&mut fallback.decoded));
    ni.fallback = Some(Box::new(fallback));
    ni
}

#[cfg(test)]
fn catalog_pictures(revision: u64, roots: &[PathBuf], fallback_roots: &[PathBuf]) -> NiPictures {
    scan_pictures(revision, roots, fallback_roots, &LooseImages::new())
}

/// A PNG as RGBA pixels (w, h, pixels).
fn decode(bytes: &[u8]) -> DecodedImage {
    let mut dec = png::Decoder::new(std::io::Cursor::new(bytes));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = dec.read_info().ok()?;
    if r.info().width > 2048 || r.info().height > 2048 {
        return None;
    }
    let mut buf = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut buf).ok()?;
    let buf = &buf[..info.buffer_size()];
    let px = match info.color_type {
        png::ColorType::Rgba => buf.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect(),
        png::ColorType::Rgb => buf.chunks(3).map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf.chunks(2).map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf.iter().map(|&g| [g, g, g, 255]).collect(),
        _ => return None,
    };
    Some((info.width as usize, info.height as usize, px))
}

fn refresh_surface(surface: &deckard_surface::Surface, revision: u64) {
    surface.refresh_external_pictures(revision, &PICTURES.iter().map(|(key, ..)| *key).collect::<Vec<_>>());
}

#[cfg(test)]
#[path = "ni_pictures_tests.rs"]
mod ni_pictures_tests;

#[cfg(test)]
mod ni_pictures_fallback_tests {
    use super::*;

    fn artwork(root: &Path, name: &str) -> PathBuf {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("MST_artwork.png");
        std::fs::write(&path, PICTURES[0].1).unwrap();
        path
    }

    #[test]
    fn vendor_metadata_alias_is_only_a_fallback() {
        let t = tempfile::tempdir().unwrap();
        let aliased = artwork(t.path(), "izotope/ozone 12 equalizer");
        std::fs::write(
            aliased.parent().unwrap().join("ozone.meta"),
            b"<resource><vendor>iZotope</vendor><name>Ozone 12 Equalizer</name><type>image</type></resource>",
        )
        .unwrap();
        let ni = catalog_pictures(1, &[t.path().into()], &[]);
        assert_eq!(ni.lookup("iZotope-Ozone 12 Equalizer").unwrap().artwork, Some(aliased.clone()));
        let surface = deckard_surface::Surface::new();
        assert!(ni.load_browser_product(&surface, "izotope-ozone 12 equalizer", "ozone"));
        assert!(surface.has_picture("ozone", true) && surface.has_picture("ozone", false));
        assert!(ni.lookup("AnotherVendor-Ozone 12 Equalizer").is_none());
        let exact = artwork(t.path(), "iZotope-Ozone 12 Equalizer");
        let ni = catalog_pictures(2, &[t.path().into()], &[]);
        assert_eq!(ni.lookup("iZotope-Ozone 12 Equalizer").unwrap().artwork, Some(exact));
        assert_eq!(ni.lookup("Ozone 12 Equalizer").unwrap().artwork, Some(aliased));
    }

    #[test]
    fn host_resources_never_override_existing_artwork_or_aliases() {
        let t = tempfile::tempdir().unwrap();
        let primary = t.path().join("primary");
        let host = t.path().join("host");
        let fallback = artwork(&host, "Massive");
        let ni = catalog_pictures(1, &[primary.clone()], &[host.clone()]);
        assert_eq!(ni.lookup("Massive").unwrap().artwork, Some(fallback));
        let surface = deckard_surface::Surface::new();
        assert!(ni.load_browser_product(&surface, "massive", "massive"));
        let exact = artwork(&primary, "Massive");
        let alias = artwork(&primary, "ozone");
        std::fs::write(
            alias.parent().unwrap().join("ozone.meta"),
            b"<resource><vendor>iZotope</vendor><name>Ozone 12 Equalizer</name><type>image</type></resource>",
        )
        .unwrap();
        artwork(&host, "iZotope-Ozone 12 Equalizer");
        let ni = catalog_pictures(2, &[primary], &[host]);
        assert_eq!(ni.lookup("Massive").unwrap().artwork, Some(exact));
        assert_eq!(ni.lookup("iZotope-Ozone 12 Equalizer").unwrap().artwork, Some(alias));
    }

    /// Read-only check against installed assets; no app, preferences, or index writes.
    #[test]
    #[ignore = "requires installed NI content; set DECKARD_TEST_WINE_PREFIX on Linux"]
    fn installed_massive_and_ozone_artwork() {
        let explicit = std::env::var_os("DECKARD_TEST_WINE_PREFIX").map(PathBuf::from).into_iter().collect();
        let request = deckard_ni_content::DiscoveryRequest::from_environment(explicit).unwrap();
        let report = deckard_ni_content::discover(&request);
        let installations = deckard_ni_content::select_installations(&report);
        let roots: Vec<_> = installations.iter().flat_map(|i| i.image_roots.clone()).collect();
        let fallback_roots: Vec<_> = installations.iter().flat_map(|i| i.fallback_image_roots.clone()).collect();
        let ni = catalog_pictures(1, &roots, &fallback_roots);
        let surface = deckard_surface::Surface::new();
        for name in ["Massive", "iZotope-Ozone 12 Equalizer"] {
            let entry = ni.lookup(name).unwrap_or_else(|| panic!("no artwork for {name}"));
            eprintln!("{name}: {}", entry.artwork.as_ref().unwrap().display());
            assert!(ni.load_browser_product(&surface, name, name));
            assert!(surface.has_picture(name, true) && surface.has_picture(name, false));
            assert!(ni.load_slot(&surface, name, &format!("slot:{name}")));
        }
    }
}
