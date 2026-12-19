//! Finding sample files on this machine.
//!
//! Projects store library samples as (library name, path inside the library) plus
//! the library root on the machine that saved the file, which is often another
//! computer or OS. Native Instruments installers record each library's location in
//! `/Library/Preferences/com.native-instruments.<library>.plist` (`ContentDir`, an
//! HFS-style path) or, on Windows, `HKLM\SOFTWARE\Native Instruments\<library>`
//! (`ContentDir`); that is tried first.

use super::{PreloadedSamples, SampleCache, SampleCacheSnapshot, collect_sound_sample_refs, parallel_preload_samples};
use deckard_model::SampleRef;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Where a sample named by a full path may have been copied: a path starting with
/// `prefix` is also looked for as `to/<the rest>` (`prefix` empty: any full path, its
/// leading `/` dropped and a drive's `C:` as `C`). Desktop sync puts samples there.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mirror {
    pub prefix: String,
    pub to: PathBuf,
}

#[derive(Clone, Default)]
pub struct Resolver {
    /// Directory of the project file (for relative paths and its own library).
    project_dir: Option<PathBuf>,
    /// Folders the user added (Preferences ▸ Library), searched like installed libraries.
    extra: Vec<PathBuf>,
    roots: HashMap<String, Vec<PathBuf>>,
    installed: Vec<PathBuf>,
    revision: u64,
    mirrors: Vec<Mirror>,
}

impl Resolver {
    pub fn new(project_path: Option<&Path>) -> Resolver {
        Resolver {
            project_dir: project_path.and_then(Path::parent).map(Path::to_path_buf),
            extra: Vec::new(),
            roots: HashMap::new(),
            installed: Vec::new(),
            revision: 0,
            mirrors: Vec::new(),
        }
    }

    /// Also look for full paths in `mirrors`.
    pub fn set_mirrors(&mut self, mirrors: &[Mirror]) {
        self.mirrors = mirrors.to_vec();
    }

    pub(crate) fn for_project(&self, project_path: Option<&Path>) -> Self {
        Self { project_dir: project_path.and_then(Path::parent).map(Path::to_path_buf), ..self.clone() }
    }

    /// Also look in `dirs` (a library folder added in Preferences, an expansion's folder).
    pub fn set_extra(&mut self, dirs: &[PathBuf]) {
        self.extra = dirs.to_vec();
    }

    /// A discovery revision, supplied before resolving; negative root caches expire.
    pub fn set_installed_content(&mut self, revision: u64, roots: &[PathBuf]) {
        if self.revision != revision {
            self.roots.clear();
            self.revision = revision;
        }
        self.installed = roots.to_vec();
    }

    /// The local file for a sample reference, if one exists.
    pub fn resolve(&mut self, s: &SampleRef) -> Option<PathBuf> {
        if s.path.is_empty() {
            return None;
        }
        let path = s.path.replace('\\', "/");
        // Library-relative paths (kind 2) are sometimes written with leading slashes.
        let rel = if s.kind == 2 { path.trim_start_matches('/') } else { path.as_str() };
        let p = Path::new(rel);
        let drive = rel.as_bytes().get(1) == Some(&b':') && rel.as_bytes().first().is_some_and(u8::is_ascii_alphabetic);
        // (Another machine's `/Users/…` or `/run/media/…` isn't absolute on Windows.)
        let full = p.is_absolute() || rel.starts_with('/');
        if full || (s.kind != 2 && drive) {
            if full && p.exists() {
                return Some(p.to_path_buf());
            }
            return self.mirrors.iter().find_map(|m| mirrored(&path, &m.prefix).map(|rest| m.to.join(rest)).filter(|c| c.is_file()));
        }
        let mut candidates = self.library_roots(&s.library).clone();
        candidates.extend(self.extra.iter().cloned());
        candidates.push(PathBuf::from(s.library_root.replace('\\', "/")));
        // The root recorded in the file is the machine that authored it
        // (`/Volumes/…/Aquarius Earth Library`). Its folder name is the library
        // installed here, which the product name ("Maschine 2.0 Library") is not.
        if let Some(name) = saved_root_name(&s.library_root)
            && let Some(docs) = public_documents()
        {
            candidates.push(docs.join(name));
        }
        if let Some(dir) = &self.project_dir {
            // a project inside a library: <root>/Projects/x.mxprj
            if let Some(parent) = dir.parent() {
                candidates.push(parent.to_path_buf());
            }
            candidates.push(dir.clone());
        }
        // Cross-product matches can share filenames. Try them after the saved and project locations.
        candidates.extend(self.installed.iter().cloned());
        let file = p.to_path_buf();
        if let Some(found) = candidates.into_iter().map(|root| root.join(&file)).find(|c| c.is_file()) {
            return Some(found);
        }
        // Every expansion group names its library "Maschine 2.0 Library", so the
        // product key never matches. The relative path lives in one installed ContentDir.
        installed_content_dirs().iter().map(|root| root.join(&file)).find(|c| c.is_file())
    }

    fn library_roots(&mut self, library: &str) -> &Vec<PathBuf> {
        self.roots.entry(library.to_string()).or_insert_with(|| library_roots(library))
    }
}

/// `path` (with `/`s) under a mirror for `prefix`: the rest after the prefix, or, with
/// no prefix, the whole path less its leading `/` (a drive's `C:` as `C`).
fn mirrored(path: &str, prefix: &str) -> Option<String> {
    let rest = path.strip_prefix(prefix)?;
    let rest =
        if prefix.is_empty() && rest.as_bytes().get(1) == Some(&b':') { format!("{}{}", &rest[..1], &rest[2..]) } else { rest.to_string() };
    let rest = rest.trim_start_matches('/');
    (!rest.is_empty()).then(|| rest.to_string())
}

impl SampleCache {
    /// Use the discovered installations as last-resort sample roots. Retry failed decodes on refresh.
    pub fn set_installed_content(&mut self, revision: u64, roots: &[std::path::PathBuf]) {
        if self.content_revision != revision {
            self.content_revision = revision;
            self.previous_found.extend(self.found.drain());
            self.by_path.retain(|_, v| v.is_some());
        }
        self.installed_dirs = roots.to_vec();
    }

    /// Start a separate playback or preview cache with the same sample lookup order.
    pub fn empty_with_libraries(&self) -> Self {
        Self {
            library_dirs: self.library_dirs.clone(),
            mirrors: self.mirrors.clone(),
            installed_dirs: self.installed_dirs.clone(),
            content_revision: self.content_revision,
            ..Default::default()
        }
    }

    pub fn resolver(&self, project_path: Option<&Path>) -> Resolver {
        let mut resolver = Resolver::new(project_path);
        resolver.set_extra(&self.library_dirs);
        resolver.set_mirrors(&self.mirrors);
        resolver.set_installed_content(self.content_revision, &self.installed_dirs);
        resolver
    }

    /// Capture just the references to recheck before handing file I/O to the discovery retry worker.
    pub fn project_sample_refs(groups: &[deckard_model::Group]) -> Vec<SampleRef> {
        let mut refs = Vec::new();
        for group in groups {
            for sound in &group.sounds {
                collect_sound_sample_refs(sound, &mut refs);
            }
        }
        refs
    }

    /// Recheck project references against the current filesystem, including old hits.
    pub fn refresh_project_samples(refs: Vec<SampleRef>, project_path: Option<&Path>, snapshot: &SampleCacheSnapshot) -> PreloadedSamples {
        let resolver = snapshot.resolver.for_project(project_path);
        parallel_preload_samples(refs, project_path, &resolver, &HashMap::new(), |p| snapshot.cached.contains(p))
    }

    /// Publish fresh resolutions and report whether any project reference gained, lost, or changed playable audio.
    pub fn apply_sample_refresh(&mut self, fresh: PreloadedSamples) -> bool {
        let recovered = fresh.decoded.iter().any(|(path, _)| !self.has_cached(path));
        let was_playable = |key| self.found.get(key).or_else(|| self.previous_found.get(key)).filter(|p| self.has_cached(p));
        let lost = fresh.missing.iter().any(|key| was_playable(key).is_some());
        let changed = fresh.found.iter().any(|(key, path)| {
            let previous = was_playable(key);
            let current = self.has_cached(path).then_some(path);
            previous != current
        });
        self.previous_found.clear();
        self.found = fresh.found.into_iter().collect();
        for (path, sample) in fresh.decoded {
            self.by_path.insert(path, Some(sample));
        }
        recovered || lost || changed
    }
}

/// The library folder named at the end of a saved root
/// (`/Volumes/ohne titel 1/+Expansions/Aquarius Earth Library` → `Aquarius Earth Library`).
fn saved_root_name(library_root: &str) -> Option<String> {
    let root = library_root.replace('\\', "/");
    let name = root.trim_matches('/').rsplit('/').next()?.trim();
    (!name.is_empty() && !name.contains(':')).then(|| name.to_string())
}

/// Names a library is registered under. A group file says "Elastic Thump Library";
/// Native Instruments' installer records the key "Elastic Thump".
fn library_key_names(library: &str) -> Vec<String> {
    let mut names = vec![library.to_string()];
    let short = library.trim_end_matches(" Library");
    if short != library {
        names.push(short.to_string());
    }
    let factory = short.trim_end_matches(" Factory");
    if factory != short {
        names.push(factory.to_string());
    }
    names
}

/// Plausible install locations of a content library.
fn library_roots(library: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if library.is_empty() {
        return out;
    }
    let plist = PathBuf::from(format!("/Library/Preferences/com.native-instruments.{library}.plist"));
    if let Ok(v) = plist::Value::from_file(&plist)
        && let Some(dir) = v.as_dictionary().and_then(|d| d.get("ContentDir")).and_then(|d| d.as_string())
    {
        out.extend(hfs_to_posix(dir));
    }
    // Windows: HKLM\SOFTWARE\Native Instruments\<library>\ContentDir.
    #[cfg(windows)]
    out.extend(windows_content_dirs(library));
    // Default install folder: "<name> Library", where factory libraries drop "Factory".
    let short = library.trim_end_matches(" Library").replace(" Factory", "");
    out.push(PathBuf::from(format!("/Users/Shared/{short} Library")));
    out.push(PathBuf::from(format!("/Users/Shared/{library}")));
    if let Some(public) = public_documents() {
        out.push(public.join(format!("{short} Library")));
        out.push(public.join(library));
    }
    out
}

/// `C:\Users\Public\Documents`, where Native Instruments installs expansion libraries.
fn public_documents() -> Option<PathBuf> {
    let public = std::env::var_os("PUBLIC")?;
    Some(PathBuf::from(public).join("Documents"))
}

/// Every Native Instruments content library installed on this machine (`ContentDir`).
fn installed_content_dirs() -> &'static Vec<PathBuf> {
    use std::sync::OnceLock;
    static DIRS: OnceLock<Vec<PathBuf>> = OnceLock::new();
    DIRS.get_or_init(read_installed_content_dirs)
}

#[cfg(windows)]
fn read_installed_content_dirs() -> Vec<PathBuf> {
    const HKLM: isize = 0x80000002u32 as i32 as isize;
    let mut out = Vec::new();
    for prefix in ["SOFTWARE\\Native Instruments", "SOFTWARE\\WOW6432Node\\Native Instruments"] {
        for name in registry_subkeys(HKLM, prefix) {
            if let Some(dir) = registry_sz(HKLM, &format!("{prefix}\\{name}"), "ContentDir") {
                let path = PathBuf::from(dir);
                if path.is_dir() && !out.contains(&path) {
                    out.push(path);
                }
            }
        }
    }
    out
}

#[cfg(not(windows))]
fn read_installed_content_dirs() -> Vec<PathBuf> {
    Vec::new()
}

/// Subkey names of `subkey`.
#[cfg(windows)]
fn registry_subkeys(root: isize, subkey: &str) -> Vec<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    unsafe extern "system" {
        fn RegOpenKeyExW(key: isize, sub: *const u16, options: u32, sam: u32, result: *mut isize) -> i32;
        fn RegEnumKeyExW(
            key: isize,
            index: u32,
            name: *mut u16,
            name_len: *mut u32,
            reserved: *mut u32,
            class: *mut u16,
            class_len: *mut u32,
            time: *mut u8,
        ) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }
    const KEY_READ: u32 = 0x20019;
    let wide = |s: &str| OsStr::new(s).encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let mut key = 0isize;
    if unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return Vec::new();
    }
    let mut names = Vec::new();
    let mut index = 0u32;
    loop {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: `buf` holds `len` wide characters; 259 is ERROR_NO_MORE_ITEMS.
        let rc = unsafe {
            RegEnumKeyExW(
                key,
                index,
                buf.as_mut_ptr(),
                &mut len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if rc != 0 {
            break;
        }
        names.push(std::ffi::OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned());
        index += 1;
    }
    unsafe { RegCloseKey(key) };
    names
}

/// ContentDir from the Native Instruments registry keys for `library`.
#[cfg(windows)]
fn windows_content_dirs(library: &str) -> Vec<PathBuf> {
    const HKLM: isize = 0x80000002u32 as i32 as isize;
    let mut out = Vec::new();
    for name in library_key_names(library) {
        for prefix in ["SOFTWARE\\Native Instruments", "SOFTWARE\\WOW6432Node\\Native Instruments"] {
            let sub = format!("{prefix}\\{name}");
            for value in ["ContentDir", "ContentDir64", "InstallDir"] {
                if let Some(dir) = registry_sz(HKLM, &sub, value) {
                    let path = PathBuf::from(dir);
                    if path.is_dir() {
                        out.push(path);
                    }
                }
            }
        }
    }
    out
}

/// A registry string value, if the key exists.
#[cfg(windows)]
fn registry_sz(root: isize, subkey: &str, value: &str) -> Option<String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    unsafe extern "system" {
        fn RegOpenKeyExW(key: isize, sub: *const u16, options: u32, sam: u32, result: *mut isize) -> i32;
        fn RegQueryValueExW(key: isize, name: *const u16, reserved: *mut u32, typ: *mut u32, data: *mut u8, len: *mut u32) -> i32;
        fn RegCloseKey(key: isize) -> i32;
    }
    const KEY_READ: u32 = 0x20019;
    let wide = |s: &str| OsStr::new(s).encode_wide().chain(Some(0)).collect::<Vec<u16>>();
    let mut key = 0isize;
    // SAFETY: the subkey is a null-terminated wide string; the key is closed below.
    if unsafe { RegOpenKeyExW(root, wide(subkey).as_ptr(), 0, KEY_READ, &mut key) } != 0 {
        return None;
    }
    let name = wide(value);
    let mut typ = 0u32;
    let mut len = 0u32;
    // SAFETY: a size query (null buffer) against the open key.
    let sized = unsafe { RegQueryValueExW(key, name.as_ptr(), std::ptr::null_mut(), &mut typ, std::ptr::null_mut(), &mut len) };
    if sized != 0 {
        unsafe { RegCloseKey(key) };
        return None;
    }
    let mut buf = vec![0u16; len as usize / 2 + 1];
    let mut len2 = (buf.len() * 2) as u32;
    // SAFETY: `buf` is writable for `len2` bytes.
    let rc = unsafe { RegQueryValueExW(key, name.as_ptr(), std::ptr::null_mut(), &mut typ, buf.as_mut_ptr() as *mut u8, &mut len2) };
    unsafe { RegCloseKey(key) };
    if rc != 0 {
        return None;
    }
    let n = (len2 as usize / 2).min(buf.len());
    let text = std::ffi::OsString::from_wide(&buf[..n]).to_string_lossy().trim_end_matches('\0').to_string();
    (!text.is_empty()).then_some(text)
}

/// `Macintosh HD:Users:Shared:X Library:` -> `/Users/Shared/X Library` (boot volume)
/// or `/Volumes/<vol>/...` (other volumes). Both are returned when unsure.
pub fn hfs_to_posix(hfs: &str) -> Vec<PathBuf> {
    vec![deckard_ni_content::paths::hfs_to_posix(hfs)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_library_name_matches_its_registry_key() {
        assert_eq!(library_key_names("Elastic Thump Library"), ["Elastic Thump Library", "Elastic Thump"]);
        assert_eq!(library_key_names("Massive X Factory Library"), ["Massive X Factory Library", "Massive X Factory", "Massive X"]);
    }

    #[test]
    fn an_expansion_root_is_the_folder_it_was_saved_from() {
        assert_eq!(saved_root_name("/Volumes/ohne titel 1/+Expansions/Aquarius Earth Library"), Some("Aquarius Earth Library".into()));
    }

    /// Aquarius Earth (and the other expansions) store samples under their own
    /// ContentDir, while the group file calls the library "Maschine 2.0 Library"
    /// and records the Mac volume the expansion was authored on.
    #[test]
    fn an_expansion_group_sample_resolves_from_its_content_dir() {
        let wav = PathBuf::from(r"C:\Users\Public\Documents\Aquarius Earth Library\Samples\Drums\Kick\Kick BabyMayka 1.wav");
        if !wav.is_file() {
            return;
        }
        let sample = deckard_model::SampleRef {
            kind: 2,
            path: "Samples/Drums/Kick/Kick BabyMayka 1.wav".into(),
            library_root: "/Volumes/ohne titel 1/+Expansions/Aquarius Earth Library".into(),
            library: "Maschine 2.0 Library".into(),
        };
        assert_eq!(Resolver::new(None).resolve(&sample).as_deref(), Some(wav.as_path()));
    }

    #[test]
    fn hfs_paths() {
        assert_eq!(
            hfs_to_posix("Macintosh HD:Users:Shared:Maschine 2 Library:"),
            vec![deckard_ni_content::paths::hfs_to_posix("Macintosh HD:Users:Shared:Maschine 2 Library:")]
        );
    }
}

#[cfg(test)]
#[path = "library_mirror_tests.rs"]
mod mirror_tests;

#[cfg(test)]
mod catalog_tests {
    use super::*;
    #[test]
    fn discovered_expansion_resolves_generic_maschine_reference_after_refresh() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("Expansion");
        std::fs::create_dir_all(root.join("Samples")).unwrap();
        let wav = root.join("Samples/Hit.wav");
        std::fs::write(&wav, b"sample").unwrap();
        let sample = SampleRef { kind: 2, library: "Maschine 2.0 Library".into(), path: "Samples/Hit.wav".into(), ..Default::default() };
        let mut resolver = Resolver::new(None);
        assert!(resolver.resolve(&sample).is_none());
        resolver.set_installed_content(1, &[root]);
        assert_eq!(resolver.resolve(&sample), Some(wav));
    }
}
