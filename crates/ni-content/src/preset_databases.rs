//! Optional local preset caches created by individual NI products.
use crate::paths::{hfs_to_posix, wine_to_host};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PresetPathStyle {
    Native,
    Macos,
    Wine(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct PresetDatabase {
    pub file: PathBuf,
    pub paths: PresetPathStyle,
    pub extension: &'static str,
}

impl PresetDatabase {
    /// `base` is the current profile's Native Instruments data directory.
    pub fn find(base: &Path, paths: PresetPathStyle) -> Vec<Self> {
        if !base.is_absolute() {
            return Vec::new();
        }
        [("Massive", "NIMassiveDatabase2_ul", "nmsv"), ("FM8", "NIFM8Database2_ul", "nfm8")]
            .into_iter()
            .filter_map(|(product, filename, extension)| {
                let file = base.join(product).join(filename);
                file.is_file().then(|| Self { file, paths: paths.clone(), extension })
            })
            .collect()
    }

    /// Resolve an existing file using this database's path conventions. Match by full
    /// path so presets of the same name in different banks remain independent.
    pub fn resolve_preset(&self, value: &str) -> Option<PathBuf> {
        let path = match &self.paths {
            PresetPathStyle::Native => PathBuf::from(value),
            PresetPathStyle::Macos => hfs_to_posix(value),
            PresetPathStyle::Wine(prefix) => wine_to_host(prefix, value).ok()?,
        };
        if !path.is_absolute() || !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case(self.extension)) {
            return None;
        }
        path.canonicalize().ok().filter(|p| p.is_file())
    }
}
