use deckard_library::{Kind, Library, Query, ScanRequest, testing};
use deckard_ni_content::{DiscoveryReport, Installation};
use mxprj::{container, sound_info::SoundInfo};
use std::path::Path;

fn scan_names(dir: &Path, kind: Kind) -> Vec<String> {
    let discovery = DiscoveryReport {
        installations: vec![Installation::registered("fixture", "Expansion", Some(dir.into()), None)],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    };
    let mut lib = Library::new(None, &dir.join("index.db")).unwrap();
    lib.begin_scan(ScanRequest { generation: 1, discovery, manual: vec![] }).unwrap();
    while !lib.scan_step(20).unwrap().finished {}
    lib.query(&Query { kind, ..Default::default() }).items.into_iter().map(|row| row.name).collect()
}

fn write_preset(dir: &Path, name: &str, visibility: &str, device: &str) {
    let mut info = SoundInfo::default();
    info.bank = vec!["Product".into()];
    info.set_prop("\\@visib", visibility);
    info.set_prop("\\@devicetypeflags", device);
    std::fs::write(dir.join(name), container::new_file(*b"INST", b"fixture", "test", &info, &mut || [0; 16])).unwrap();
}

#[test]
fn native_preset_visibility_follows_the_embedded_sound_description() {
    let dir = tempfile::tempdir().unwrap();
    for ext in ["nki", "nksn", "nrkt"] {
        write_preset(dir.path(), &format!("Excluded {ext}.{ext}"), "1", "1");
        write_preset(dir.path(), &format!("Visible {ext}.{ext}"), "0", "1");
    }
    assert_eq!(scan_names(dir.path(), Kind::Instrument), ["Visible nki", "Visible nksn", "Visible nrkt"]);
}

#[test]
fn a_native_preset_with_explicit_ineligible_device_flags_is_absent() {
    let dir = tempfile::tempdir().unwrap();
    write_preset(dir.path(), "Unassigned.nmsv", "0", "0");
    write_preset(dir.path(), "Instrument.nmsv", "0", "1");
    assert_eq!(scan_names(dir.path(), Kind::Instrument), ["Instrument"]);
}

#[test]
fn factory_audio_requires_a_chain_but_allows_empty_optional_bank_slots() {
    let dir = tempfile::tempdir().unwrap();
    for (name, chain) in
        [("Absent", vec![]), ("Blank", vec!["", "", ""]), ("Product", vec!["Product", "", ""]), ("Sub-bank", vec!["Product", "", "Detail"])]
    {
        let mut info = SoundInfo::default();
        info.bank = chain.into_iter().map(str::to_owned).collect();
        info.set_prop("\\@devicetypeflags", "8");
        testing::tagged_wav(&dir.path().join(format!("{name}.wav")), &info);
    }
    assert_eq!(scan_names(dir.path(), Kind::Loop), ["Product", "Sub-bank"]);
}

#[test]
fn legacy_banked_samples_default_to_one_shots_without_facets() {
    let dir = tempfile::tempdir().unwrap();
    let mut info = SoundInfo::default();
    info.bank = vec!["Expansion".into()];
    testing::tagged_wav(&dir.path().join("Sample.wav"), &info);
    info.set_prop("\\@visib", "1");
    testing::tagged_wav(&dir.path().join("Internal.wav"), &info);
    assert_eq!(scan_names(dir.path(), Kind::OneShot), ["Sample"]);
}
