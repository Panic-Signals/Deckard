//! Scan-local observations for matching legacy favorites to native paths.
use crate::scan_manifest::Stamp;
use std::{
    collections::{HashMap, hash_map::Entry as MapEntry},
    ffi::{OsStr, OsString},
    fs,
    path::{Component, Path, PathBuf},
};

#[derive(Default)]
pub(super) struct AliasPaths {
    publication: u64,
    directories: HashMap<PathBuf, Directory>,
}

struct Directory {
    checked: u64,
    stamp: Stamp,
    entries: HashMap<OsString, Entry>,
}

#[derive(Clone)]
enum Entry {
    Plain { path: PathBuf, directory: bool },
    Link(PathBuf),
}

impl AliasPaths {
    pub fn begin_publication(&mut self) {
        self.publication += 1;
    }

    pub fn canonicalize(&mut self, path: &Path) -> Option<PathBuf> {
        let mut links_left = 40;
        self.resolve(path, None, &mut links_left).map(|(path, _)| path).or_else(|| path.canonicalize().ok())
    }

    fn resolve(&mut self, path: &Path, parent: Option<&Path>, links_left: &mut usize) -> Option<(PathBuf, bool)> {
        let mut current = if path.is_absolute() {
            path.ancestors().last()?.to_path_buf()
        } else {
            // A drive-relative or root-relative link on Windows needs OS resolution.
            if path.has_root() || matches!(path.components().next(), Some(Component::Prefix(_))) {
                return None;
            }
            parent?.to_path_buf()
        };
        let mut directory = true;
        for component in path.components() {
            if !directory {
                return None;
            }
            match component {
                Component::Normal(name) => match self.entry(&current, name)? {
                    Entry::Plain { path, directory: is_dir } => {
                        current = path;
                        directory = is_dir;
                    }
                    Entry::Link(target) => {
                        *links_left = links_left.checked_sub(1)?;
                        // Follow the target again through its own checked directories.
                        // An unchanged link can lead through another link that changed.
                        (current, directory) = self.resolve(&target, Some(&current), links_left)?;
                    }
                },
                Component::ParentDir => {
                    // Enter the directory before moving back out. Access to
                    // the parent alone doesn't prove that this hop is usable.
                    self.entry(&current, OsStr::new(".."))?;
                    current.pop();
                }
                Component::Prefix(_) | Component::RootDir | Component::CurDir => {}
            }
        }
        let bytes = path.as_os_str().as_encoded_bytes();
        let requires_directory =
            bytes.ends_with(b"/") || bytes.ends_with(b"/.") || (cfg!(windows) && (bytes.ends_with(b"\\") || bytes.ends_with(b"\\.")));
        (!requires_directory || directory).then_some((current, directory))
    }

    fn entry(&mut self, dir: &Path, name: &OsStr) -> Option<Entry> {
        // Check each directory at most once per publication. A changed listing
        // invalidates its entries, so stable files need no new filesystem probe.
        let directory = match self.directories.entry(dir.to_owned()) {
            MapEntry::Occupied(entry) => entry.into_mut(),
            MapEntry::Vacant(entry) => entry.insert(Directory {
                checked: self.publication,
                stamp: Stamp::new(&dir.metadata().ok()?).ok()?,
                entries: HashMap::new(),
            }),
        };
        if directory.checked != self.publication {
            let stamp = Stamp::new(&dir.metadata().ok()?).ok()?;
            if directory.stamp != stamp {
                directory.stamp = stamp;
                directory.entries.clear();
            }
            directory.checked = self.publication;
        }
        if let Some(entry) = directory.entries.get(name) {
            return Some(entry.clone());
        }
        let path = dir.join(name);
        let metadata = fs::symlink_metadata(&path).ok()?;
        let entry = if is_link(&metadata) {
            Entry::Link(path.read_link().ok()?)
        } else {
            // Let platforms that normalize names or prefixes supply the path.
            #[cfg(not(target_os = "linux"))]
            let path = path.canonicalize().ok()?;
            Entry::Plain { path, directory: metadata.is_dir() }
        };
        directory.entries.insert(name.to_owned(), entry.clone());
        Some(entry)
    }
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}
