use super::translate;
use crate::state::{Format, PluginId, State};

fn map(fields: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0x80 | fields.len() as u8];
    for (key, value) in fields {
        bytes.push(0xa0 | key.len() as u8);
        bytes.extend(key.bytes());
        bytes.extend_from_slice(value);
    }
    bytes
}

fn id(magic: &[u8; 4], name: &str) -> PluginId {
    PluginId::parse(&format!("Native Instruments:VST:FX:{}", u32::from_be_bytes(*magic)), name).unwrap()
}

fn legacy(parameters: &[u8]) -> State {
    State { component: map(&[("parameters", parameters), ("view_size", &[0xc0])]), controller: vec![] }
}

fn versioned(magic: &[u8; 4], version: u8, parameters: &[u8]) -> State {
    let component = map(&[("parameters", parameters), ("view_size", &[0xc0])]);
    let preset = map(&[("component", &component), ("is_changed", &[0xc2])]);
    let body = map(&[("cached_preset_state", &[0xc0]), ("preset_state", &preset), ("controller_maps", &[0x90])]);
    let mut state: Vec<_> = magic.iter().rev().copied().collect();
    state.extend([version, 0, 0, 0]);
    state.extend(body);
    State { component: state, controller: vec![7, 42] }
}

#[test]
fn legacy_factory_parameters_replace_only_the_active_parameter_map() {
    // Float32 and boolean values must reach the plug-in in their original representation.
    let saved = map(&[("freq", &map(&[("value", &[0xca, 0x3f, 0x00, 0x00, 0x00])])), ("dcshift", &map(&[("value", &[0xc3])]))]);
    let defaults = map(&[("freq", &map(&[("value", &[0x01])]))]);
    for (magic, name) in [(b"Ni$M", "Bite"), (b"Ni$L", "Dirt"), (b"Ni$I", "Choral"), (b"Ni$Q", "Raum")] {
        let preset = legacy(&saved);
        let mut current = versioned(magic, 2, &defaults);
        current.component.push(0);
        let mut expected = versioned(magic, 2, &saved);
        expected.component.push(0);
        assert_eq!(translate(&id(magic, name), &preset, || current), Some(expected));
    }
}

#[test]
fn native_saved_state_does_not_read_a_template() {
    let state = versioned(b"Ni$M", 2, &[0x80]);
    let mut bite = id(b"Ni$M", "Bite");
    assert_eq!(translate(&bite, &state, || panic!("native state is already complete")), None);
    bite.format = Format::Vst3;
    assert_eq!(translate(&bite, &state, || panic!("native state is already complete")), None);
}

#[test]
fn unsupported_formats_fall_back_to_the_original_state() {
    let params = map(&[("freq", &map(&[("value", &[0x01])]))]);
    let preset = legacy(&params);
    let bite = id(b"Ni$M", "Bite");
    let mut truncated = preset.clone();
    truncated.component.pop();
    let duplicate = legacy(&map(&[("freq", &map(&[("value", &[0x01])])), ("freq", &map(&[("value", &[0x02])]))]));
    assert_eq!(translate(&bite, &truncated, || panic!("truncated state")), None);
    assert_eq!(translate(&bite, &duplicate, || panic!("duplicate parameter")), None);
    assert_eq!(translate(&id(b"test", "Other"), &preset, || panic!("unrelated class")), None);
    assert_eq!(translate(&bite, &preset, || versioned(b"Ni$M", 3, &params)), None);
    assert_eq!(translate(&bite, &preset, || versioned(b"Ni$L", 2, &params)), None);
}
