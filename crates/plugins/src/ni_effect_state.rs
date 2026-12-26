//! Legacy factory NKS for these effects saves a parameter map. Their VST3s
//! require it inside the versioned component state returned by `getState`.
use crate::state::{Format, PluginId, State};
use deckard_ni_content::msgpack::{Mp, Reader};
use std::collections::BTreeMap;

pub(crate) fn translate(id: &PluginId, incoming: &State, current: impl FnOnce() -> State) -> Option<State> {
    if id.format != Format::Vst2 || id.kind != "FX" || !incoming.controller.is_empty() {
        return None;
    }
    let header = match &id.cid {
        b"VSTNi$Mbite\0\0\0\0\0" => b"M$iN\x02\0\0\0",
        b"VSTNi$Ldirt\0\0\0\0\0" => b"L$iN\x02\0\0\0",
        b"VSTNi$Ichoral\0\0\0" => b"I$iN\x02\0\0\0",
        b"VSTNi$Qraum\0\0\0\0\0" => b"Q$iN\x02\0\0\0",
        b"VSTNi$Kflair\0\0\0\0" => b"K$iN\x02\0\0\0",
        b"VSTNi$Nfreak\0\0\0\0" => b"N$iN\x02\0\0\0",
        b"VSTNi$Jphasis\0\0\0" => b"J$iN\x02\0\0\0",
        _ => return None,
    };
    let mut reader = Reader { b: &incoming.component, at: 0 };
    let preset = read_fields(&mut reader)?;
    // Some factory NKS payloads pad the complete outer map with a zero byte.
    if !matches!(&reader.b[reader.at..], [] | [0]) {
        return None;
    }
    let saved = *preset.get("parameters")?;
    let parameters = fields(saved)?;
    if parameters.is_empty() || !parameters.values().all(|entry| parameter_value(entry)) {
        return None;
    }

    let mut current = current();
    let body = current.component.strip_prefix(header)?;
    // The effect can return trailing bytes after the outer state map. Leave them in place.
    let preset = read_fields(&mut Reader { b: body, at: 0 })?;
    let active = fields(preset.get("preset_state")?)?;
    let component = fields(active.get("component")?)?;
    let parameters = *component.get("parameters")?;
    fields(parameters)?;

    // Keep the host-reported state byte-for-byte outside the parameter map.
    // Preserve the saved value types, including Bite's boolean DC toggle.
    let start = parameters.as_ptr() as usize - current.component.as_ptr() as usize;
    current.component.splice(start..start + parameters.len(), saved.iter().copied());
    Some(current)
}

fn parameter_value(entry: &[u8]) -> bool {
    let Some(fields) = fields(entry) else { return false };
    let Some(&value) = fields.get("value") else { return false };
    match (Reader { b: value, at: 0 }).value(0) {
        Ok(Mp::Int(_)) => true,
        Ok(Mp::Float(number)) => number.is_finite(),
        _ => matches!(value, [0xc2 | 0xc3]),
    }
}

/// A complete map of unique string keys with slices of its original values.
fn fields(bytes: &[u8]) -> Option<BTreeMap<&str, &[u8]>> {
    let mut reader = Reader { b: bytes, at: 0 };
    let fields = read_fields(&mut reader)?;
    (reader.at == bytes.len()).then_some(fields)
}

fn read_fields<'a>(reader: &mut Reader<'a>) -> Option<BTreeMap<&'a str, &'a [u8]>> {
    let count = reader.map_len().ok()?;
    let mut fields = BTreeMap::new();
    for _ in 0..count {
        let key = reader.strict_string().ok()?;
        let start = reader.at;
        reader.value(0).ok()?;
        if fields.insert(key, &reader.b[start..reader.at]).is_some() {
            return None;
        }
    }
    Some(fields)
}

#[cfg(test)]
#[path = "ni_effect_state_tests.rs"]
mod tests;
