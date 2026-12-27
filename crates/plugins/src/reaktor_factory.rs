//! Recall factory snapshots through ordinary VST3 component state. Reaktor 6
//! opens the path from its v17 header with an empty host frame. The state it
//! returns contains its own parameter mappings and a v14 BEER program selector.
use crate::nks::Resolved;
use crate::{
    Host, Slot, Why,
    scan::Entry,
    state::{State, wrap_chunk},
};
use deckard_ni_content::metadata::ReaktorSnapshotRef;
use std::path::Path;

pub fn load(path: &Path, snapshot: &ReaktorSnapshotRef, effect: bool, installed: &[Entry]) -> Result<Resolved, String> {
    snapshot.validate(path)?;
    open(path, Some(snapshot), effect, installed)
}

pub(crate) fn open_rack(path: &Path, effect: bool, installed: &[Entry]) -> Result<Resolved, String> {
    let class = if effect { "Reaktor 6 FX" } else { "Reaktor 6" };
    let entry = installed
        .iter()
        .find(|e| e.kind == crate::scan::Kind::Vst3 && e.instrument != effect && e.name.eq_ignore_ascii_case(class))
        .ok_or_else(|| format!("{class} VST3 is required to load this Rack"))?;
    if !crate::on_main_thread() {
        return Err("Reaktor presets must be opened on the main thread".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let size = u32_at(&bytes, 4)? as usize;
    if bytes.len().checked_sub(8) != Some(size) {
        return Err("invalid NKS Rack file size".into());
    }
    let preset = crate::nks::parse(&bytes)?;
    if preset.state.is_empty() {
        return Err("the NKS Rack has no state".into());
    }

    // Reaktor's v17 component-state header can open an entire NKS Rack.
    // Submit the original RIFF, including the metadata and plug-in identifier.
    const RACK_HEADER: &[u8; 10] = b"\x014RIN\x11\0\0\0\x01";
    let requested = State { component: [RACK_HEADER.as_slice(), &bytes].concat(), controller: Vec::new() };
    let id = entry.maschine_id().ok_or("invalid Reaktor VST3 class ID")?;
    // The effect class shares the Reaktor 6 bundle with the instrument.
    // Give the host the bundle name so it can prioritize it on first load and recall.
    let name = Path::new(&entry.location).file_stem().and_then(|s| s.to_str()).unwrap_or(&entry.name);
    let mut host = Host::default();
    let slot = if effect { Slot::Chain { group: 0, sound: 0, slot: 1 } } else { Slot::Sound { group: 0, sound: 0 } };
    let plugin = host.instance(slot, &id, name, &[], 48_000.0)?;
    let mut plugin = plugin.park(Why::Library);
    let empty = plugin.read_import_state().map_err(|error| format!("Reaktor failed while reading its initial state: {error}"))?;
    let defaults: Vec<_> = plugin.parameters().into_iter().map(|param| (param.id, plugin.param_value(param.id))).collect();
    plugin.set_state(&requested)?;
    let loaded = plugin.read_import_state().map_err(|error| format!("Reaktor failed while reading the loaded Rack: {error}"))?;
    // Reaktor can accept setState and save a Rack container with its Blocks
    // missing. Require both a state change and a change to the exposed controls.
    if loaded.component.is_empty()
        || loaded.component == empty.component
        || !defaults.into_iter().any(|(id, value)| (plugin.param_value(id) - value).abs() > 0.00001)
    {
        return Err("Reaktor did not load the Rack. Check that the required Blocks are installed".into());
    }
    let chunk = wrap_chunk(&loaded, plugin.id.format, &plugin.id.cid);
    Ok(Resolved { id, name: name.into(), chunk, pages: preset.pages })
}

pub(crate) fn open(path: &Path, snapshot: Option<&ReaktorSnapshotRef>, effect: bool, installed: &[Entry]) -> Result<Resolved, String> {
    if !crate::on_main_thread() {
        return Err("Reaktor presets must be opened on the main thread".into());
    }
    let class = if effect { "Reaktor 6 FX" } else { "Reaktor 6" };
    let entry = installed
        .iter()
        .find(|e| e.kind == crate::scan::Kind::Vst3 && e.name.eq_ignore_ascii_case(class))
        .ok_or_else(|| format!("{class} VST3 is required to load this snapshot"))?;
    let name = path.file_stem().and_then(|s| s.to_str()).ok_or("invalid ensemble filename")?;
    let host_path = plugin_path(path, entry)?;
    let id = entry.maschine_id().ok_or("invalid Reaktor VST3 class ID")?;
    let mut host = Host::default();
    let slot = if effect { Slot::Chain { group: 0, sound: 0, slot: 1 } } else { Slot::Sound { group: 0, sound: 0 } };
    let plugin = host.instance(slot, &id, &entry.name, &[], 48_000.0)?;
    let mut p = plugin.park(Why::Library);
    let mut state = p.state();
    state.component = seed(&host_path, name)?;
    p.set_state(&state)?;
    state = p.state();
    if let Some(snapshot) = snapshot {
        state.component = recall(&state.component, snapshot.bank, snapshot.program)?;
        p.set_state(&state)?;
        state = p.state();
        if selected(&state.component)? != snapshot.selector {
            return Err(format!("{class} did not recall the indexed snapshot"));
        }
    } else {
        host_frame(&state.component)?;
    }
    let chunk = wrap_chunk(&state, p.id.format, &p.id.cid);
    Ok(Resolved { id, name: name.into(), pages: crate::nks::parse_reaktor_state_dsiny(&state.component), chunk })
}

/// The Linux VST3 is hosted in a Wine prefix by yabridge. Map the ensemble
/// through that prefix's actual DOS drives, including nonstandard mappings.
#[cfg(target_os = "linux")]
fn plugin_path(path: &Path, entry: &Entry) -> Result<String, String> {
    let bundle = Path::new(&entry.location);
    let module = bundle
        .join("Contents")
        .join(format!("{}-win", std::env::consts::ARCH))
        .join(bundle.file_name().ok_or("invalid Reaktor bridge path")?)
        .canonicalize()
        .map_err(|_| "Reaktor requires a yabridge bundle with a registered Wine module")?;
    let prefix = module.ancestors().find(|p| p.join("dosdevices").is_dir()).ok_or("cannot locate Reaktor's Wine prefix")?;
    let path = path.canonicalize().map_err(|e| e.to_string())?;
    let drives = std::fs::read_dir(prefix.join("dosdevices")).map_err(|e| e.to_string())?;
    let mut matches = Vec::new();
    for drive in drives.flatten() {
        let name = drive.file_name();
        let name = name.to_string_lossy();
        if name.len() != 2 || !name.ends_with(':') || !name.as_bytes()[0].is_ascii_alphabetic() {
            continue;
        }
        if let Ok(root) = drive.path().canonicalize()
            && let Ok(relative) = path.strip_prefix(&root)
            && let Some(relative) = relative.to_str()
        {
            matches.push((root.components().count(), format!("{}/{relative}", name.to_ascii_uppercase())));
        }
    }
    matches.sort();
    matches.pop().map(|(_, path)| path).ok_or_else(|| "ensemble path is not mapped in Reaktor's Wine prefix".into())
}

#[cfg(not(target_os = "linux"))]
fn plugin_path(path: &Path, _: &Entry) -> Result<String, String> {
    let path = std::path::absolute(path).map_err(|e| e.to_string())?;
    let text = path.to_str().ok_or("invalid ensemble path")?;
    #[cfg(windows)]
    {
        let path = text.replace('\\', "/");
        if let Some(unc) = path.strip_prefix("//?/UNC/") {
            return Ok(format!("//{unc}"));
        }
        Ok(path.strip_prefix("//?/").unwrap_or(&path).to_owned())
    }
    #[cfg(not(windows))]
    Ok(text.to_owned())
}

const HEADER: &[u8] = b"\x014RIN\x11\0\0\0\0\x01CSAR\x06\0\0\0\0\0\0\0\0";
fn seed(path: &str, name: &str) -> Result<Vec<u8>, String> {
    let (parent, _) = path.rsplit_once('/').ok_or("expected an absolute ensemble path")?;
    let mut state = HEADER.to_vec();
    for (text, after) in [(path, &[4u32][..]), (name, &[1, 0][..]), (parent, &[0, 0][..])] {
        let size = u32::try_from(text.len()).map_err(|_| "ensemble path too long")?;
        state.extend(size.to_le_bytes());
        state.extend(text.as_bytes());
        for v in after {
            state.extend(v.to_le_bytes());
        }
    }
    Ok(state)
}

fn u32_at(data: &[u8], at: usize) -> Result<u32, String> {
    let bytes = data.get(at..).and_then(|tail| tail.get(..4)).ok_or("truncated Reaktor state")?;
    Ok(u32::from_le_bytes(bytes.try_into().unwrap()))
}

/// The host frame's size field and the BEER settings in its payload.
fn host_frame(state: &[u8]) -> Result<(usize, usize), String> {
    if !state.starts_with(HEADER) {
        return Err("Reaktor did not open the ensemble in a supported state format".into());
    }
    let mut at = HEADER.len();
    for after in [4, 8, 4] {
        let len = u32_at(state, at)? as usize;
        at = at.checked_add(len).and_then(|n| n.checked_add(4 + after)).ok_or("invalid Reaktor header")?;
    }
    let size = u32_at(state, at)? as usize;
    let payload =
        state.get(at + 4..).filter(|b| b.len() == size && b.starts_with(b"\x01FP5R\x0d\0\0\0")).ok_or("unsupported Reaktor host frame")?;
    let offset = payload.windows(8).position(|w| w == b"BEER\x0e\0\0\0").ok_or("unsupported Reaktor program selector")?;
    Ok((at, at + 4 + offset))
}

/// Positions in the v14 BEER table of the opened ensemble. The active
/// instrument can appear anywhere in the table (second in Monark, first in Prism).
struct ProgramState {
    frame_length: usize,
    active_bank: usize,
    snapshot: std::ops::Range<usize>,
}

impl ProgramState {
    fn parse(state: &[u8]) -> Result<Self, String> {
        let (frame_length, beer) = host_frame(state)?;
        let active_id = u32_at(state, beer + 8)?;
        let count = u32_at(state, beer + 20)? as usize;
        let mut at = beer + 24;
        let mut active_bank = None;
        for _ in 0..count {
            let record = state.get(at..).and_then(|b| b.get(..20)).ok_or("truncated Reaktor instrument record")?;
            if !record.starts_with(&[0xde, 0xad, 0xbe, 0xef]) {
                return Err("invalid Reaktor instrument record".into());
            }
            if u32_at(record, 4)? == active_id && active_bank.replace(at + 8).is_some() {
                return Err("ambiguous active Reaktor instrument".into());
            }
            at += record.len();
        }
        let active_bank = active_bank.ok_or("missing active Reaktor instrument")?;
        let size = u32_at(state, at)? as usize;
        let start = at + 4;
        let end = start.checked_add(size).filter(|&n| n <= state.len()).ok_or("truncated Reaktor program")?;
        Ok(Self { frame_length, active_bank, snapshot: start..end })
    }
}

fn recall(state: &[u8], bank: u32, program: u32) -> Result<Vec<u8>, String> {
    let ProgramState { frame_length, active_bank, snapshot } = ProgramState::parse(state)?;
    // Remove the embedded current snapshot so Reaktor recalls the requested program.
    let length = u32_at(state, frame_length)? - snapshot.len() as u32;
    let mut result = state[..snapshot.start].to_vec();
    result.extend_from_slice(&state[snapshot.end..]);
    result[frame_length..frame_length + 4].copy_from_slice(&length.to_le_bytes());
    result[active_bank..active_bank + 4].copy_from_slice(&bank.to_le_bytes());
    result[active_bank + 4..active_bank + 8].copy_from_slice(&program.to_le_bytes());
    result[snapshot.start - 4..snapshot.start].fill(0);
    Ok(result)
}

fn selected(state: &[u8]) -> Result<[u8; 16], String> {
    let program = ProgramState::parse(state)?;
    deckard_ni_content::metadata::reaktor_saved_selector(&state[program.snapshot])
}

#[cfg(test)]
#[path = "reaktor_factory_tests.rs"]
mod tests;
