//! Bounded metadata-only readers. Audio, archives and plug-in state are never decoded.
mod audio;
mod guitar_rig;
mod id3;
mod legacy;
mod nks;
mod reaktor;
mod reaktor_ensemble;
mod sample_taxonomy;
mod sample_xml;
mod xml_fields;
use crate::msgpack::{Mp, Reader};
pub use nks::{NksSoundInfo, read_nks_description};
pub use reaktor::reaktor_snapshot_reference;
pub use reaktor_ensemble::{
    ReaktorEnsembleError, ReaktorSnapshot, ReaktorSnapshotRef, inspect_reaktor_ensemble, read_reaktor_ensemble, reaktor_saved_selector,
};
use std::path::Path;
pub const READER_VERSION: u32 = 5;
pub(crate) const BLOCK: usize = 4 * 1024 * 1024;
pub(crate) const TOTAL: usize = 16 * 1024 * 1024;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentKind {
    Project,
    Group,
    Sound,
    Instrument,
    Effect,
    Loop,
    OneShot,
}
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ContentMetadata {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub author: Option<String>,
    pub tempo: Option<f64>,
    pub kind: Option<ContentKind>,
    /// NISound browser visibility (the `\@visib` property).
    pub hidden: bool,
    /// Explicit NISound device bits. Older opaque presets have no description.
    pub device_flags: Option<u32>,
    pub uuid: Option<String>,
    pub bank: Vec<String>,
    /// The named plug-in in PLID, or the ensemble referenced by a Reaktor snapshot.
    pub preset_product: Option<String>,
    pub plugin_vendor: Option<String>,
    pub types: Vec<Vec<String>>,
    pub characters: Vec<String>,
    /// Older NKS descriptions use playing modes as a fallback for Characters.
    pub nks_modes: Vec<String>,
    /// Unqualified attributes from the legacy NI taxonomy. These alone do not
    /// distinguish Types, Sub-types, and Characters.
    pub legacy_attributes: Vec<String>,
}
impl ContentMetadata {
    pub fn include_fallback_nks_modes(&mut self) {
        if self.nks_modes.is_empty() {
            return;
        }
        let mut seen: std::collections::HashSet<_> = self.characters.iter().cloned().collect();
        self.characters.extend(self.nks_modes.drain(..).filter(|mode| !mode.trim().is_empty() && seen.insert(mode.clone())));
    }

    fn fill(&mut self, other: Self) {
        if self.name.is_none() {
            self.name = other.name;
        }
        if self.vendor.is_none() {
            self.vendor = other.vendor;
        }
        if self.author.is_none() {
            self.author = other.author;
        }
        if self.tempo.is_none() {
            self.tempo = other.tempo;
        }
        self.hidden |= other.hidden;
        self.device_flags = self.device_flags.or(other.device_flags);
        if self.kind.is_none() {
            self.kind = other.kind;
        }
        if self.uuid.is_none() {
            self.uuid = other.uuid;
        }
        if self.bank.is_empty() {
            self.bank = other.bank;
        }
        if self.types.is_empty() {
            self.types = other.types;
        }
        if self.characters.is_empty() {
            self.characters = other.characters;
        }
        if self.nks_modes.is_empty() {
            self.nks_modes = other.nks_modes;
        }
        if self.legacy_attributes.is_empty() {
            self.legacy_attributes = other.legacy_attributes;
        }
    }
}
#[derive(Debug, Clone, Default)]
pub struct MetadataRead {
    pub metadata: ContentMetadata,
    pub warnings: Vec<String>,
}

enum ReadError {
    Io(std::io::Error),
    Format(String),
}

impl From<std::io::Error> for ReadError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<String> for ReadError {
    fn from(message: String) -> Self {
        Self::Format(message)
    }
}

impl From<&str> for ReadError {
    fn from(message: &str) -> Self {
        Self::Format(message.into())
    }
}
fn nonempty(s: String) -> Option<String> {
    (!s.is_empty()).then_some(s)
}
fn tempo(t: f64) -> Option<f64> {
    (t.is_finite() && t > 0.0).then_some(t)
}

/// Omit trailing placeholders while preserving the positions of known levels.
pub fn trim_bank_chain(mut bank: Vec<String>) -> Vec<String> {
    bank.truncate(bank.iter().rposition(|part| !part.is_empty()).map_or(0, |i| i + 1));
    bank
}

fn from_nks(b: &[u8]) -> Result<ContentMetadata, String> {
    let info = read_nks_description(b)?;
    // A description with explicit Characters may use modes for private labels.
    // Resolve precedence before merging NISound, which has its own Character tags.
    let modes = if info.characters.iter().any(|c| !c.trim().is_empty()) { Vec::new() } else { info.modes };
    let mut m = ContentMetadata {
        name: nonempty(info.name),
        vendor: nonempty(info.vendor),
        author: nonempty(info.author),
        uuid: nonempty(info.uuid),
        bank: trim_bank_chain(info.bankchain),
        types: info.types,
        characters: info.characters,
        nks_modes: modes,
        ..Default::default()
    };
    m.kind = match info.device_type.as_str() {
        "INST" => Some(ContentKind::Instrument),
        "FX" => Some(ContentKind::Effect),
        "LOOP" => Some(ContentKind::Loop),
        "ONESHOT" => Some(ContentKind::OneShot),
        _ => None,
    };
    if let Mp::Map(fields) = (Reader { b, at: 0 }).value(0)? {
        m.tempo = fields.into_iter().find_map(|(k, v)| {
            if k == "tempo" {
                match v {
                    Mp::Float(f) => tempo(f),
                    Mp::Int(i) => tempo(i as f64),
                    _ => None,
                }
            } else {
                None
            }
        });
    }
    Ok(m)
}
// SoundInfo writes IEEE 754 BPM as eight hex digits in older descriptions.
fn sound_info_tempo(value: &str) -> Option<f64> {
    let bpm = if value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        f32::from_bits(u32::from_str_radix(value, 16).ok()?) as f64
    } else {
        value.parse().ok()?
    };
    tempo(bpm)
}

fn from_nisound(b: &[u8], preset: bool) -> Result<ContentMetadata, String> {
    let info = mxprj::sound_info::SoundInfo::parse(b).map_err(|e| e.to_string())?;
    Ok(nisound_metadata(info, preset))
}
fn nisound_metadata(info: mxprj::sound_info::SoundInfo, preset: bool) -> ContentMetadata {
    let device_flags = match info.prop("\\@devicetypeflags") {
        Some(value) => value.parse().ok(),
        None if preset => info.legacy_device_flags(),
        None => None,
    };
    let kind = match device_flags {
        Some(1) if preset => Some(ContentKind::Instrument),
        Some(2) if preset => Some(ContentKind::Effect),
        Some(4) => Some(ContentKind::OneShot),
        Some(8) => Some(ContentKind::Loop),
        _ => None,
    };
    ContentMetadata {
        types: info.types(),
        characters: info.characters(),
        legacy_attributes: info.attributes().iter().filter(|value| !value.is_empty() && !value.starts_with('\\')).cloned().collect(),
        tempo: match info.prop("\\@tempo") {
            Some(value) => sound_info_tempo(value),
            None if preset => info.legacy_tempo(),
            None => None,
        },
        kind,
        hidden: info.prop("\\@visib").and_then(|value| value.parse::<u32>().ok()).is_some_and(|flags| flags != 0),
        device_flags,
        name: nonempty(info.name),
        vendor: nonempty(info.vendor),
        author: nonempty(info.author),
        bank: info.bank,
        ..Default::default()
    }
}
/// Read usable metadata and format warnings. Failed filesystem operations return an error.
pub fn read_content(path: &Path) -> Result<MetadataRead, String> {
    let mut file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let len = file.metadata().map_err(|e| format!("{}: {e}", path.display()))?.len();
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let mut result = MetadataRead::default();
    let r = match ext.as_str() {
        "wav" | "aif" | "aiff" | "aifc" | "nksf" | "nksfx" | "nksr" => audio::chunks(&mut file, len, &mut result),
        "mp3" => audio::mp3(&mut file, len, &mut result),
        "mxprj" | "mxgrp" | "mxsnd" | "mxinst" | "mxfx" => audio::maschine(&mut file, len, &mut result),
        "nrkt" => audio::reaktor_snapshot(&mut file, len, &mut result),
        "nmsv" | "nfm8" | "nki" | "nksn" | "nbkt" | "nifx" => audio::native_sound(&mut file, len, &mut result),
        "ngrr" => guitar_rig::read(&mut file, len, &mut result),
        _ => Ok(()),
    };
    match r {
        Ok(()) => {}
        Err(ReadError::Format(warning)) => result.warnings.push(warning),
        Err(ReadError::Io(error)) => return Err(format!("{}: {error}", path.display())),
    }
    Ok(result)
}
