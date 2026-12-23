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
    for (magic, name) in [
        (b"Ni$M", "Bite"),
        (b"Ni$L", "Dirt"),
        (b"Ni$I", "Choral"),
        (b"Ni$Q", "Raum"),
        (b"Ni$K", "Flair"),
        (b"Ni$N", "Freak"),
        (b"Ni$J", "Phasis"),
    ] {
        let preset = legacy(&saved);
        let mut current = versioned(magic, 2, &defaults);
        current.component.push(0);
        let mut expected = versioned(magic, 2, &saved);
        expected.component.push(0);
        assert_eq!(translate(&id(magic, name), &preset, || current), Some(expected));
    }
}

#[test]
fn legacy_outer_map_accepts_one_padding_byte() {
    let saved = map(&[("freq", &map(&[("value", &[0x02])]))]);
    let mut preset = legacy(&saved);
    preset.component.push(0);
    assert_eq!(translate(&id(b"Ni$M", "Bite"), &preset, || versioned(b"Ni$M", 2, &[0x80])), Some(versioned(b"Ni$M", 2, &saved)));
}

#[test]
fn legacy_outer_map_rejects_other_tails_and_truncated_entries() {
    let saved = map(&[("freq", &map(&[("value", &[0x02])]))]);
    let bite = id(b"Ni$M", "Bite");
    for tail in [&[1][..], &[0, 0], &[0, 1]] {
        let mut preset = legacy(&saved);
        preset.component.extend_from_slice(tail);
        assert_eq!(translate(&bite, &preset, || panic!("invalid trailing bytes")), None);
    }

    // Both nested maps claim a key that is missing from the payload.
    for parameters in [
        &[0x82, 0xa1, b'x', 0x81, 0xa5, b'v', b'a', b'l', b'u', b'e', 0x02][..],
        &[0x81, 0xa1, b'x', 0x82, 0xa5, b'v', b'a', b'l', b'u', b'e', 0x02],
    ] {
        let mut preset = legacy(parameters);
        preset.component.push(0);
        assert_eq!(translate(&bite, &preset, || panic!("incomplete nested map")), None);
    }
}

#[test]
fn malformed_utf8_parameter_key_falls_back() {
    let bite = id(b"Ni$M", "Bite");
    for key in [&[0xa1, 0xff][..], &[0xd9, 1, 0xff], &[0xda, 0, 1, 0xff], &[0xdb, 0, 0, 0, 1, 0xff]] {
        let mut parameters = vec![0x81];
        parameters.extend_from_slice(key);
        parameters.extend(map(&[("value", &[0x02])]));
        assert_eq!(translate(&bite, &legacy(&parameters), || versioned(b"Ni$M", 2, &[0x80])), None);
    }
}

#[test]
fn valid_unicode_parameter_key_is_preserved() {
    let saved = map(&[("�", &map(&[("value", &[0x02])]))]);
    assert_eq!(translate(&id(b"Ni$M", "Bite"), &legacy(&saved), || versioned(b"Ni$M", 2, &[0x80])), Some(versioned(b"Ni$M", 2, &saved)));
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
