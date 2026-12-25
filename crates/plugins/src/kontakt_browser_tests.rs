use super::native_preset_or_open;
use crate::scan::{Entry, Kind};
use std::path::Path;

#[test]
fn linux_browser_snapshots_require_a_kontakt_vst3_instrument() {
    let mut snapshot = [0; 32];
    snapshot[12..16].copy_from_slice(b"hsin");
    let entry = Entry {
        kind: Kind::Vst3,
        instrument: false,
        name: "Kontakt 8".into(),
        vendor: "Native Instruments".into(),
        cid: "11111111111111111111111111111111".into(),
        location: String::new(),
    };
    let err = native_preset_or_open(Path::new("Preset.NKSN"), &snapshot, &[entry]).unwrap().unwrap_err();
    assert_eq!(err, "Kontakt isn't installed as VST3");
}

#[test]
fn linux_browser_refuses_a_malformed_snapshot_before_opening_kontakt() {
    let entry = Entry {
        kind: Kind::Vst3,
        instrument: true,
        name: "Kontakt 8".into(),
        vendor: "Native Instruments".into(),
        cid: "11111111111111111111111111111111".into(),
        location: String::new(),
    };
    let err = native_preset_or_open(Path::new("Broken.nksn"), b"not a snapshot", &[entry]).unwrap().unwrap_err();
    assert_eq!(err, "not a Kontakt 5 or later snapshot");
}
