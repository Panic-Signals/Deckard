use super::{native_preset_file, native_preset_or_open};
use crate::scan::{Entry, Kind};
use std::path::Path;

fn kontakt(instrument: bool) -> Entry {
    Entry {
        kind: Kind::Vst3,
        instrument,
        name: "Kontakt 8".into(),
        vendor: "Native Instruments".into(),
        cid: "11111111111111111111111111111111".into(),
        location: String::new(),
    }
}

#[test]
fn linux_browser_snapshots_require_a_kontakt_vst3_instrument() {
    let mut snapshot = [0; 32];
    snapshot[12..16].copy_from_slice(b"hsin");
    let err = native_preset_or_open(Path::new("Preset.NKSN"), &snapshot, &[kontakt(false)]).unwrap().unwrap_err();
    assert_eq!(err, "Kontakt isn't installed as VST3");
}

#[test]
fn linux_browser_refuses_a_malformed_snapshot_before_opening_kontakt() {
    let err = native_preset_or_open(Path::new("Broken.nksn"), b"not a snapshot", &[kontakt(true)]).unwrap().unwrap_err();
    assert_eq!(err, "not a Kontakt 5 or later snapshot");
}

#[test]
fn linux_browser_instrument_uses_the_path_instead_of_the_supplied_bytes() {
    let file = std::env::temp_dir().join(format!("deckard-missing-kontakt-instrument-{}.NKI", std::process::id()));
    assert!(!file.exists());
    let err = native_preset_or_open(&file, b"opaque instrument data", &[kontakt(true)]).unwrap().unwrap_err();
    assert!(err.starts_with(file.to_string_lossy().as_ref()), "{err}");
}

#[test]
fn linux_browser_rejects_a_directory_named_like_an_instrument_before_contacting_kontakt() {
    let dir = std::env::temp_dir().join(format!("deckard-kontakt-instrument-dir-{}.nki", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let result = native_preset_file(&dir, None, false, &[kontakt(true)]).unwrap();
    std::fs::remove_dir(&dir).unwrap();
    assert!(result.unwrap_err().ends_with("not a regular file"));
}
