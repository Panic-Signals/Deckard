//! What the sync remembers between launches, in the settings folder's
//! `maschine_plus.json`: the paired units, the choices made, and what the last sync left.

use super::desk::{Kind, Shelf};
use super::plan::{Past, Record, Stamp};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Unit {
    pub name: String,
    pub address: String,
    pub token: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Store {
    pub units: Vec<Unit>,
    /// Where the person keeps Linux builds of plug-ins.
    pub plugins_folder: Option<PathBuf>,
    pub libraries: Vec<String>,
    /// New libraries, pictures and plug-ins go to the USB stick, not the SD card. Not
    /// unless chosen: writing a new image to the stick erases what was synced there.
    pub libraries_to_stick: bool,
    /// Folders of the person's own samples, anywhere on this computer, to send.
    pub sample_folders: Vec<PathBuf>,
    /// The kinds of the user folders' files to send (`desk::Kind::key`s).
    pub kinds: Vec<String>,
    /// Send NI's pictures.
    pub pictures: bool,
    pub projects: Vec<PathBuf>,
    pub plugins: Vec<PathBuf>,
    /// The projects as the last sync left them, by card ([`super::card::ID`]). Under "",
    /// what was kept before cards were told apart: the next one synced takes it up.
    pub cards: BTreeMap<String, Past>,
    /// The last sync's speed, in bytes a second (0: none yet).
    pub speed: u64,
}

fn strings(v: &Value) -> impl Iterator<Item = String> + '_ {
    v.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(str::to_string))
}

fn stamp(v: &Value) -> Stamp {
    Stamp { size: v["size"].as_u64().unwrap_or(0), modified: v["modified"].as_u64().unwrap_or(0) }
}

fn past(v: &Value) -> Past {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    Past {
        records: list(&v["records"])
            .iter()
            .filter_map(|r| Some(Record { desktop: PathBuf::from(r["desktop"].as_str()?), card: r["card"].as_str()?.into(), at: stamp(r) }))
            .collect(),
        left: list(&v["left"]).iter().filter_map(|r| Some((r["card"].as_str()?.to_string(), stamp(r)))).collect(),
    }
}

impl Store {
    /// Whether anything was chosen or synced before.
    pub(crate) fn chosen(&self) -> bool {
        !(self.kinds.is_empty()
            && self.projects.is_empty()
            && self.libraries.is_empty()
            && self.plugins.is_empty()
            && self.sample_folders.is_empty()
            && self.cards.is_empty())
    }

    /// What a first sync starts with: the person's own things, and no library (they're
    /// tens of GB).
    pub(crate) fn tick_first(&mut self, look: &super::Look) {
        let kinds = [Kind::Groups, Kind::Sounds, Kind::Samples, Kind::Recordings, Kind::Presets];
        self.kinds = kinds.iter().map(|k| k.key().to_string()).collect();
        self.pictures = true;
        self.projects = look.projects.iter().map(|(p, _)| p.clone()).collect();
        self.plugins = look.plugins.clone();
    }

    /// Every kind, project, library and Linux plug-in `look` found ticked, and the pictures.
    pub(crate) fn tick_all(&mut self, look: &super::Look) {
        self.kinds = Kind::FILES.iter().map(|k| k.key().to_string()).collect();
        self.pictures = true;
        self.projects = look.projects.iter().map(|(p, _)| p.clone()).collect();
        self.libraries = look.libraries.iter().filter(|l| l.shelf != Shelf::None).map(|l| l.name.clone()).collect();
        self.plugins = look.plugins.clone();
    }

    /// What the last sync left with card `id` (none: it has no id yet).
    pub(crate) fn past(cards: &BTreeMap<String, Past>, id: Option<&str>) -> Past {
        id.and_then(|id| cards.get(id)).or_else(|| cards.get("")).cloned().unwrap_or_default()
    }

    /// Remember what a sync left with card `id`.
    pub(crate) fn synced(&mut self, id: String, past: Past) {
        self.cards.remove("");
        self.cards.insert(id, past);
    }

    pub(crate) fn from_json(text: &str) -> Store {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return Store::default() };
        Store {
            units: v["units"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|u| {
                    Some(Unit {
                        name: u["name"].as_str()?.into(),
                        address: u["address"].as_str()?.into(),
                        token: u["token"].as_str()?.into(),
                    })
                })
                .collect(),
            plugins_folder: v["plugins_folder"].as_str().map(PathBuf::from),
            libraries: strings(&v["libraries"]).collect(),
            sample_folders: strings(&v["sample_folders"]).map(PathBuf::from).collect(),
            // (Not `libraries_to_card`, the stick unless the card was chosen: left behind.)
            libraries_to_stick: v["libraries_to_stick"].as_bool().unwrap_or(false),
            // Before kinds, one "My Maschine content" choice: what it held.
            kinds: if v["kinds"].is_array() {
                strings(&v["kinds"]).collect()
            } else if v["user_content"].as_bool() == Some(true) {
                ["groups", "sounds", "samples", "recordings", "exports", "presets"].map(String::from).to_vec()
            } else {
                Vec::new()
            },
            speed: v["speed"].as_u64().unwrap_or(0),
            pictures: v["pictures"].as_bool().unwrap_or(false),
            projects: strings(&v["projects"]).map(PathBuf::from).collect(),
            plugins: strings(&v["plugins"]).map(PathBuf::from).collect(),
            cards: match v["cards"].as_object() {
                Some(cards) => cards.iter().map(|(id, v)| (id.clone(), past(v))).collect(),
                None => Some(past(&v)).filter(|p| *p != Past::default()).map(|p| (String::new(), p)).into_iter().collect(),
            },
        }
    }

    pub(crate) fn to_json(&self) -> String {
        let path = |p: &PathBuf| p.to_string_lossy().into_owned();
        let v = json!({
            "libraries_to_stick": self.libraries_to_stick,
            "sample_folders": self.sample_folders,
            "units": self.units.iter().map(|u| json!({"name": u.name, "address": u.address, "token": u.token})).collect::<Vec<_>>(),
            "plugins_folder": self.plugins_folder.as_ref().map(path),
            "libraries": self.libraries,
            "kinds": self.kinds,
            "pictures": self.pictures,
            "speed": self.speed,
            "projects": self.projects.iter().map(path).collect::<Vec<_>>(),
            "plugins": self.plugins.iter().map(path).collect::<Vec<_>>(),
            "cards": self.cards.iter().map(|(id, p)| (id.clone(), json!({
                "records": p.records.iter().map(|r| json!({"desktop": path(&r.desktop), "card": r.card, "size": r.at.size, "modified": r.at.modified})).collect::<Vec<_>>(),
                "left": p.left.iter().map(|(c, s)| json!({"card": c, "size": s.size, "modified": s.modified})).collect::<Vec<_>>(),
            }))).collect::<serde_json::Map<_, _>>(),
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    pub(crate) fn load(dir: &Path) -> Store {
        std::fs::read_to_string(dir.join(FILE)).map(|t| Store::from_json(&t)).unwrap_or_default()
    }

    /// Written beside and renamed into place (a power cut leaves the old one).
    pub(crate) fn save(&self, dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let part = dir.join(format!("{FILE}.part"));
        std::fs::write(&part, self.to_json())?;
        std::fs::rename(part, dir.join(FILE))
    }
}

const FILE: &str = "maschine_plus.json";
