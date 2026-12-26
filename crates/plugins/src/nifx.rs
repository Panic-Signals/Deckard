//! Version-one NI effects store the active sound as an NI Sound item inside
//! the VST3 state. A factory NIFX is that item without the host's other state.
use crate::nks::{Resolved, parse_dsiny};
use crate::scan::{Entry, Kind};
use crate::state::{Format, State, hex16, vst2_cid, wrap_chunk};
use crate::{Host, Slot, Why, module::same_class};
use std::path::Path;

pub(crate) fn load(path: &Path, product: &str, installed: &[Entry], host: &mut Host) -> Result<Resolved, String> {
    let code = match product {
        "Driver" => *b"Ni$=",
        "Replika" => *b"Ni$B",
        "Replika XT" => *b"Ni$C",
        "Solid Bus Comp" => *b"Ni$6",
        "Solid Dynamics" => *b"Ni$7",
        "Solid EQ" => *b"Ni$8",
        "Supercharger" => *b"Ni$@",
        "Supercharger GT" => *b"Ni$A",
        "Transient Master" => *b"Ni$5",
        _ => return Err(format!("{product}: this NIFX effect format is not supported")),
    };
    let class = vst2_cid(u32::from_be_bytes(code), product);
    let (entry, cid) = installed
        .iter()
        .filter(|entry| entry.kind == Kind::Vst3 && !entry.instrument)
        .filter_map(|entry| Some((entry, hex16(&entry.cid)?)))
        .find(|(_, cid)| same_class(cid, &class))
        .ok_or_else(|| format!("{product} isn't installed as VST3"))?;
    let bytes = std::fs::read(path).map_err(|error| error.to_string())?;
    if sound_item(&bytes) != Some(bytes.len()) {
        return Err("invalid NIFX sound item".into());
    }
    let id = entry.maschine_id().ok_or("invalid VST3 class ID")?;
    let reference = match host.nifx_references.get(&cid) {
        Some(reference) => reference.clone(),
        None => {
            let slot = Slot::Chain { group: 0, sound: 0, slot: 1 };
            let shared = Host::default().instance(slot, &id, &entry.name, &[], 48_000.0)?;
            let reference = shared.park(Why::Library).state();
            host.nifx_references.insert(cid, reference.clone());
            reference
        }
    };
    let state = with_factory_sound(code, &bytes, reference).ok_or_else(|| format!("{product} returned an unsupported VST3 state"))?;
    Ok(Resolved { id, name: entry.name.clone(), chunk: wrap_chunk(&state, Format::Vst3, &cid), pages: parse_dsiny(&bytes) })
}

/// Replace the active item in the plug-in's own state. The remaining state,
/// including the alternate sound, stays as the plug-in supplied it.
fn with_factory_sound(code: [u8; 4], raw: &[u8], mut state: State) -> Option<State> {
    let header = state.component.get(..12)?;
    if header[..4] != u32::from_be_bytes(code).to_le_bytes() || header[4..] != *b"\x01\0\0\0\x02\0\0\0" {
        return None;
    }
    let size = sound_item(state.component.get(12..)?)?;
    let end = 12 + size;
    if sound_item(raw) != Some(raw.len()) || end == state.component.len() {
        return None;
    }
    state.component.splice(12..end, raw.iter().copied());
    Some(state)
}

fn sound_item(bytes: &[u8]) -> Option<usize> {
    let size = usize::try_from(u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?)).ok()?;
    let item = bytes.get(..size)?;
    if item.get(8..16)? != b"\x01\0\0\0hsin" || item.get(48..52)? != b"DSIN" {
        return None;
    }
    let frame = usize::try_from(u64::from_le_bytes(item.get(40..48)?.try_into().ok()?)).ok()?;
    (20..=size - 40).contains(&frame).then_some(size)
}

#[cfg(test)]
#[path = "nifx_tests.rs"]
mod tests;
