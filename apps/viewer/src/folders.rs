//! FILE ▸ FOLDERS: the folders and projects under one top folder (the SD card on the
//! Maschine+, the home folder elsewhere), walked one folder at a time, so a project
//! copied anywhere on the card can be opened.

use std::path::PathBuf;

use deckard_surface::{FolderEntry, FolderView};

use crate::App;

pub(crate) struct Folders {
    /// The top folder, and what it's called on the screens.
    root: PathBuf,
    name: String,
    /// The folder shown, under `root`.
    at: PathBuf,
    entries: Vec<FolderEntry>,
    /// The folder just come back up from.
    from: Option<String>,
}

impl Default for Folders {
    /// The home folder.
    fn default() -> Self {
        Folders::named(std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/")), "Home")
    }
}

impl Folders {
    pub(crate) fn new(root: PathBuf) -> Self {
        Folders::named(root, "SD card")
    }

    pub(crate) fn named(root: PathBuf, name: &str) -> Self {
        Folders { at: root.clone(), root, name: name.into(), entries: Vec::new(), from: None }
    }

    /// Read the folder shown again (back to the top if it's gone).
    pub(crate) fn look(&mut self) {
        if !self.at.is_dir() {
            self.at = self.root.clone();
            self.from = None;
        }
        let (mut dirs, mut projects) = (Vec::new(), Vec::new());
        for e in std::fs::read_dir(&self.at).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // (Hidden ones, and macOS's "._" copies, aren't the user's.)
            if name.starts_with('.') {
                continue;
            }
            let path = e.path();
            if path.is_dir() {
                dirs.push(name);
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("mxprj")) {
                projects.push(path.file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned()));
            }
        }
        for list in [&mut dirs, &mut projects] {
            list.sort_by_key(|n| n.to_lowercase());
        }
        self.entries = dirs.into_iter().map(|name| FolderEntry { name, folder: true }).collect();
        self.entries.extend(projects.into_iter().map(|name| FolderEntry { name, folder: false }));
    }

    /// Open entry `n`: a folder is shown; a project's file is given back, to load.
    pub(crate) fn open(&mut self, n: usize) -> Option<PathBuf> {
        let e = self.entries.get(n)?;
        if !e.folder {
            let file = std::fs::read_dir(&self.at).into_iter().flatten().flatten().map(|d| d.path()).find(|p| {
                p.file_stem().is_some_and(|s| s.to_string_lossy() == e.name)
                    && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mxprj"))
            });
            return file;
        }
        self.at = self.at.join(&e.name);
        self.from = None;
        self.look();
        None
    }

    /// Back up a folder, no further than the top.
    pub(crate) fn up(&mut self) {
        if self.at == self.root {
            return;
        }
        self.from = self.at.file_name().map(|n| n.to_string_lossy().into_owned());
        if !self.at.pop() || !self.at.starts_with(&self.root) {
            self.at = self.root.clone();
        }
        self.look();
    }

    pub(crate) fn view(&self) -> FolderView {
        let path = self.at.strip_prefix(&self.root).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        FolderView { root: self.name.clone(), path, top: self.at == self.root, entries: self.entries.clone(), from: self.from.clone() }
    }
}

impl App {
    /// FILE ▸ FOLDERS opening entry `n`: a project loads (asking about unsaved changes
    /// first, as opening a recent one does).
    pub(crate) fn folder_open(&mut self, n: usize) {
        if let Some(path) = self.folders.open(n) {
            self.menu_commands.push(crate::menu::Command::OpenRecent(path));
        }
    }
}
