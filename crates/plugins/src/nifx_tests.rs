use super::with_factory_sound;
use crate::state::State;

fn sound(marker: u8) -> Vec<u8> {
    let mut bytes = vec![0; 72];
    bytes[..8].copy_from_slice(&72u64.to_le_bytes());
    bytes[8..16].copy_from_slice(b"\x01\0\0\0hsin");
    bytes[40..48].copy_from_slice(&32u64.to_le_bytes());
    bytes[48..52].copy_from_slice(b"DSIN");
    bytes[71] = marker;
    bytes
}

#[test]
fn replaces_only_the_first_sound_in_a_version_one_effect_state() {
    let header = b"=$iN\x01\0\0\0\x02\0\0\0";
    let original = sound(1);
    let selected = sound(9);
    let other = sound(2);
    let trailer = b"other host state";
    let component = [header.as_slice(), &original, &other, trailer].concat();
    let template = State { component, controller: vec![3] };
    let converted = with_factory_sound(*b"Ni$=", &selected, template.clone()).unwrap();
    assert_eq!(converted.component, [header.as_slice(), &selected, &other, trailer].concat());
    assert_eq!(converted.controller, vec![3]);
    assert!(with_factory_sound(*b"Ni$=", &selected[..71], template.clone()).is_none());
    assert!(with_factory_sound(*b"Ni$A", &selected, template).is_none());
}
