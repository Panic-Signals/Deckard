use deckard_ni_content::metadata::*;
use std::io::{Seek, SeekFrom, Write};
fn str_(b: &mut Vec<u8>, s: &str) {
    b.push(0xa0 | s.len() as u8);
    b.extend(s.as_bytes());
}
fn description() -> Vec<u8> {
    let mut b = vec![0x86];
    str_(&mut b, "name");
    str_(&mut b, "Shuffle Woo 1");
    str_(&mut b, "bankchain");
    b.push(0x91);
    str_(&mut b, "Rhythm Source");
    str_(&mut b, "types");
    b.extend([0x91, 0x92]);
    str_(&mut b, "Percussion");
    str_(&mut b, "Other");
    str_(&mut b, "modes");
    b.push(0x91);
    str_(&mut b, "Chord");
    str_(&mut b, "deviceType");
    str_(&mut b, "LOOP");
    str_(&mut b, "tempo");
    b.push(0xcb);
    b.extend(123.0f64.to_be_bytes());
    b
}
fn sync(n: usize) -> [u8; 4] {
    [((n >> 21) & 127) as u8, ((n >> 14) & 127) as u8, ((n >> 7) & 127) as u8, (n & 127) as u8]
}
fn id3(version: u8) -> Vec<u8> {
    let mut geob = b"\0\0\0com.native-instruments.nks.soundinfo\0".to_vec();
    geob.extend(description());
    let mut frame = b"GEOB".to_vec();
    frame.extend(if version == 4 { sync(geob.len()) } else { (geob.len() as u32).to_be_bytes() });
    frame.extend([0, 0]);
    frame.extend(geob);
    let mut tag = vec![b'I', b'D', b'3', version, 0, 0];
    tag.extend(sync(frame.len()));
    tag.extend(frame);
    tag
}
fn riff(chunks: Vec<(&[u8; 4], Vec<u8>)>, form: &[u8; 4]) -> Vec<u8> {
    let mut body = form.to_vec();
    for (id, b) in chunks {
        body.extend(id);
        body.extend((b.len() as u32).to_le_bytes());
        body.extend(&b);
        if b.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut out = b"RIFF".to_vec();
    out.extend((body.len() as u32).to_le_bytes());
    out.extend(body);
    out
}
#[test]
fn wav_geob_types_product_kind_and_tempo() {
    for version in [3, 4] {
        let t = tempfile::tempdir().unwrap();
        let p = t.path().join("untagged 90.wav");
        std::fs::write(&p, riff(vec![(b"JUNK", vec![0]), (b"ID3 ", id3(version))], b"WAVE")).unwrap();
        let r = read_content(&p).unwrap();
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
        let m = r.metadata;
        assert_eq!(m.name.as_deref(), Some("Shuffle Woo 1"));
        assert_eq!(m.bank, vec!["Rhythm Source"]);
        assert_eq!(m.types, vec![vec!["Percussion", "Other"]]);
        assert_eq!(m.kind, Some(ContentKind::Loop));
        assert_eq!(m.tempo, Some(123.0));
    }
}
#[test]
fn nks_description_without_plugin_state() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("preset.nksf");
    let mut b = 1u32.to_le_bytes().to_vec();
    b.extend(description());
    std::fs::write(&p, riff(vec![(b"NISI", b)], b"NIKS")).unwrap();
    assert_eq!(read_content(&p).unwrap().metadata.name.as_deref(), Some("Shuffle Woo 1"));
}
#[test]
fn inventory_only_and_truncated_metadata() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("preset.nki");
    std::fs::write(&p, b"opaque native preset").unwrap();
    assert_eq!(read_content(&p).unwrap().metadata, ContentMetadata::default());
    let p = t.path().join("broken.wav");
    std::fs::write(&p, b"RIFF\xff\xff\xff\xffWAVEID3 \xff\xff\xff\xff").unwrap();
    assert!(!read_content(&p).unwrap().warnings.is_empty());
}
#[test]
fn skips_large_audio_payload() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("large.wav");
    let mut f = std::fs::File::create(&p).unwrap();
    let tag = id3(4);
    let size = 128 * 1024 * 1024u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(4 + 8 + size + 8 + tag.len() as u32 + (tag.len() % 2) as u32).to_le_bytes()).unwrap();
    f.write_all(b"WAVEdata").unwrap();
    f.write_all(&size.to_le_bytes()).unwrap();
    f.seek(SeekFrom::Current(size as i64)).unwrap();
    f.write_all(b"ID3 ").unwrap();
    f.write_all(&(tag.len() as u32).to_le_bytes()).unwrap();
    f.write_all(&tag).unwrap();
    if tag.len() % 2 == 1 {
        f.write_all(&[0]).unwrap();
    }
    assert_eq!(read_content(&p).unwrap().metadata.tempo, Some(123.0));
}
#[test]
fn maschine_sound_info_without_reading_archive() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("group.mxgrp");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Tagged kit".into();
    info.bank = vec!["Synthetic".into()];
    info.set_tags(&[vec!["Kits".into(), "Percussion".into()]], &["Acoustic".into()]);
    let b = mxprj::container::new_file(*b"MAS2", b"irrelevant archive", "test", &info, &mut || [0; 16]);
    std::fs::write(&p, b).unwrap();
    let r = read_content(&p).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!(r.metadata.name.as_deref(), Some("Tagged kit"));
    assert_eq!(r.metadata.characters, vec!["Acoustic"]);
}
#[test]
fn legacy_sound_info_tempo_reads_hexadecimal_float() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Storyfield.mxgrp");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.set_prop("\\@tempo", "42FA0000");
    let bytes = mxprj::container::new_file(*b"MAS2", b"archive", "test", &info, &mut || [0; 16]);
    std::fs::write(&path, bytes).unwrap();
    assert_eq!(read_content(&path).unwrap().metadata.tempo, Some(125.0));
}

#[test]
fn mp3_and_aiff_metadata() {
    let t = tempfile::tempdir().unwrap();
    for ext in ["mp3", "aiff"] {
        let p = t.path().join(format!("sample.{ext}"));
        let tag = id3(4);
        let mut b = tag.clone();
        if ext == "aiff" {
            let mut body = b"AIFFID3 ".to_vec();
            body.extend((tag.len() as u32).to_be_bytes());
            body.extend(&tag);
            if tag.len() % 2 == 1 {
                body.push(0);
            }
            b = b"FORM".to_vec();
            b.extend((body.len() as u32).to_be_bytes());
            b.extend(body);
        }
        std::fs::write(&p, b).unwrap();
        assert_eq!(read_content(&p).unwrap().metadata.tempo, Some(123.0));
    }
}
#[test]
fn unnamed_maschine_description_does_not_corrupt_child_traversal() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("project.mxprj");
    let info = mxprj::sound_info::SoundInfo::default();
    std::fs::write(&p, mxprj::container::new_file(*b"PROJ", b"archive", "test", &info, &mut || [0; 16])).unwrap();
    assert!(read_content(&p).unwrap().warnings.is_empty());
}
#[test]
fn malicious_maschine_frame_size_is_a_warning_not_a_panic() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("bad.mxgrp");
    let mut b = mxprj::container::new_file(*b"GRP ", b"archive", "test", &Default::default(), &mut || [0; 16]);
    b[40..48].copy_from_slice(&u64::MAX.to_le_bytes());
    std::fs::write(&p, b).unwrap();
    assert!(!read_content(&p).unwrap().warnings.is_empty());
}
#[test]
fn valid_metadata_survives_a_later_truncated_id3_frame() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("sample.mp3");
    let mut tag = id3(4);
    tag.extend(b"GEOB\x00\x00\x00\x7f\x00\x00broken");
    let n = tag.len() - 10;
    tag[6..10].copy_from_slice(&sync(n));
    std::fs::write(&p, tag).unwrap();
    let r = read_content(&p).unwrap();
    assert!(!r.warnings.is_empty());
    assert_eq!(r.metadata.name.as_deref(), Some("Shuffle Woo 1"));
}
#[test]
fn nisound_fills_only_missing_nks_fields() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("sample.wav");
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Fallback name".into();
    info.author = "Fallback author".into();
    info.set_tags(&[vec!["Wrong".into()]], &["Acoustic".into()]);
    let mut geob = b"\0\0\0com.native-instruments.nisound.soundinfo\0".to_vec();
    geob.extend(info.to_bytes());
    let mut tag = id3(4);
    tag.extend(b"GEOB");
    tag.extend(sync(geob.len()));
    tag.extend([0, 0]);
    tag.extend(geob);
    let n = tag.len() - 10;
    tag[6..10].copy_from_slice(&sync(n));
    std::fs::write(&p, riff(vec![(b"ID3 ", tag)], b"WAVE")).unwrap();
    let mut m = read_content(&p).unwrap().metadata;
    assert_eq!(m.name.as_deref(), Some("Shuffle Woo 1"));
    assert_eq!(m.author.as_deref(), Some("Fallback author"));
    assert_eq!(m.types, vec![vec!["Percussion", "Other"]]);
    m.include_fallback_nks_modes();
    assert_eq!(m.characters, ["Acoustic", "Chord"]);
}

#[test]
fn native_presets_read_structured_tags_from_sound_info() {
    let t = tempfile::tempdir().unwrap();
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Tagged preset".into();
    info.set_tags(&[vec!["Kits".into(), "Vinyl Kit".into()]], &["Acoustic".into()]);
    let preset = mxprj::container::new_file(*b"SLOT", b"irrelevant preset state", "test", &info, &mut || [0; 16]);
    // The Kontakt/Battery wrapper has a 4KIN/3 frame above the same DSIN base
    // chain. Its NISD/108 child still carries the SoundInfo payload.
    let mut kontakt = preset.clone();
    let root_frame_len = u64::from_le_bytes(kontakt[40..48].try_into().unwrap()) as usize;
    let child_entry = 40 + root_frame_len + 8;
    let child_frame = child_entry + 12 + 40;
    for domain in [child_entry + 4, child_frame + 8] {
        kontakt[domain..domain + 4].copy_from_slice(b"4KIN");
        kontakt[domain + 4..domain + 8].copy_from_slice(&3_u32.to_le_bytes());
    }
    for (ext, bytes) in [("nfm8", &preset), ("NMSV", &preset), ("nrkt", &preset), ("nki", &kontakt), ("nksn", &kontakt), ("nbkt", &kontakt)]
    {
        let path = t.path().join(format!("preset.{ext}"));
        std::fs::write(&path, bytes).unwrap();
        let r = read_content(&path).unwrap();
        assert!(r.warnings.is_empty(), "{ext}: {:?}", r.warnings);
        assert_eq!(r.metadata.name.as_deref(), Some("Tagged preset"), "{ext}");
        assert_eq!(r.metadata.types, vec![vec!["Kits", "Vinyl Kit"]], "{ext}");
        assert_eq!(r.metadata.characters, vec!["Acoustic"], "{ext}");
    }
}

#[test]
fn native_presets_read_legacy_device_flags_when_property_is_missing() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("legacy.nmsv");
    for (legacy_flags, property, expected_flags, expected_kind) in
        [(0_u32, None, 0, None), (1, None, 1, Some(ContentKind::Instrument)), (0, Some("2"), 2, Some(ContentKind::Effect))]
    {
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.name = "Legacy".into();
        if let Some(value) = property {
            info.set_prop("\\@devicetypeflags", value);
        } else {
            info.props.retain(|(key, _)| key != "\\@devicetypeflags");
        }
        let mut serialized = info.to_bytes();
        // Header, six length-prefixed UTF-16 strings, date, and four u32 fields.
        let offset = 56 + 2 * info.name.encode_utf16().count();
        serialized[offset..offset + 4].copy_from_slice(&legacy_flags.to_le_bytes());
        let info = mxprj::sound_info::SoundInfo::parse(&serialized).unwrap();
        let preset = mxprj::container::new_file(*b"SLOT", b"preset state", "test", &info, &mut || [0; 16]);
        std::fs::write(&path, preset).unwrap();
        let read = read_content(&path).unwrap();
        assert!(read.warnings.is_empty());
        assert_eq!(read.metadata.device_flags, Some(expected_flags));
        assert_eq!(read.metadata.kind, expected_kind);
    }
}

#[test]
fn legacy_preset_tempo_uses_the_fixed_field_only_if_the_property_is_absent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.nmsv");
    for (property, expected) in [(None, Some(120.0)), (Some("0"), None), (Some("90"), Some(90.0))] {
        let mut info = mxprj::sound_info::SoundInfo::default();
        if let Some(value) = property {
            info.set_prop("\\@tempo", value);
        } else {
            info.props.retain(|(key, _)| key != "\\@tempo");
        }
        let mut serialized = info.to_bytes();
        // Header, six empty length-prefixed strings, and the date.
        serialized[40..44].copy_from_slice(&1200_u32.to_le_bytes());
        let info = mxprj::sound_info::SoundInfo::parse(&serialized).unwrap();
        let bytes = mxprj::container::new_file(*b"SLOT", b"archive", "test", &info, &mut || [0; 16]);
        std::fs::write(&path, bytes).unwrap();
        assert_eq!(read_content(&path).unwrap().metadata.tempo, expected);
    }
}

#[test]
fn native_presets_preserve_unqualified_attributes_without_guessing_types() {
    let t = tempfile::tempdir().unwrap();
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Legacy preset".into();
    info.set_tags(&[], &["Synthetic".into()]);
    let wide = |s: &str| {
        let chars: Vec<_> = s.encode_utf16().collect();
        (chars.len() as u32).to_le_bytes().into_iter().chain(chars.into_iter().flat_map(u16::to_le_bytes)).collect::<Vec<_>>()
    };
    let mut serialized = info.to_bytes();
    let tagged = wide("\\.Synthetic");
    let at = serialized.windows(tagged.len()).position(|w| w == tagged).unwrap();
    serialized.splice(at..at + tagged.len(), wide("Synthetic"));
    let legacy = mxprj::sound_info::SoundInfo::parse(&serialized).unwrap();
    let path = t.path().join("legacy.nmsv");
    std::fs::write(&path, mxprj::container::new_file(*b"SLOT", b"preset state", "test", &legacy, &mut || [0; 16])).unwrap();
    let read = read_content(&path).unwrap();
    assert!(read.warnings.is_empty());
    assert_eq!(read.metadata.legacy_attributes, ["Synthetic"]);
    assert!(read.metadata.types.is_empty() && read.metadata.characters.is_empty());
}

#[test]
fn legacy_labels_classify_only_verified_types_and_modes() {
    let attrs = ["Acoustic Drum Kit", "Drums", "KontaktInstrument", "Sample-based", "Bass", "Organ", "Sample-based"];
    let mut metadata = ContentMetadata { legacy_attributes: attrs.map(str::to_owned).into(), ..Default::default() };
    metadata.fill_known_legacy_tags();
    assert_eq!(metadata.types, [vec!["Drums", "Acoustic Drum Kit"]]);
    assert_eq!(metadata.characters, ["Sample-based"]);

    metadata.legacy_attributes = ["Bass", "Analog Bass", "Synthetic"].map(str::to_owned).into();
    metadata.types.clear();
    metadata.fill_known_legacy_tags();
    assert_eq!(metadata.types, [vec!["Bass", "Analog Bass"]]);
    assert_eq!(metadata.characters, ["Sample-based"], "a populated field must be preserved");

    metadata.legacy_attributes = vec!["Drums".into(), "Synthetic".into()];
    metadata.characters.clear();
    metadata.fill_known_legacy_tags();
    assert_eq!(metadata.types, [vec!["Bass", "Analog Bass"]]);
    assert_eq!(metadata.characters, ["Synthetic"]);
}

#[test]
fn native_preset_can_skip_a_sized_opaque_sibling_before_tags() {
    let t = tempfile::tempdir().unwrap();
    let mut info = mxprj::sound_info::SoundInfo::default();
    info.name = "Tagged after opaque state".into();
    info.set_tags(&[vec!["Kits".into()]], &[]);
    let mut preset = mxprj::container::new_file(*b"SLOT", b"opaque", "test", &info, &mut || [0; 16]);
    let root_frame_len = u64::from_le_bytes(preset[40..48].try_into().unwrap()) as usize;
    let entry = 40 + root_frame_len + 8;
    let first_item_len = u64::from_le_bytes(preset[entry + 12..entry + 20].try_into().unwrap()) as usize;
    let mut opaque = preset[entry..entry + 12 + first_item_len].to_vec();
    opaque[4..8].copy_from_slice(b"TEST");
    opaque[12 + 48..12 + 52].copy_from_slice(b"TEST");
    let n = u32::from_le_bytes(preset[entry - 4..entry].try_into().unwrap());
    preset[entry - 4..entry].copy_from_slice(&(n + 1).to_le_bytes());
    preset.splice(entry..entry, opaque);
    let size = preset.len() as u64;
    preset[..8].copy_from_slice(&size.to_le_bytes());
    let path = t.path().join("kit.nbkt");
    std::fs::write(&path, preset).unwrap();
    let r = read_content(&path).unwrap();
    assert_eq!(r.metadata.types, [vec!["Kits"]]);
    assert!(r.warnings.is_empty());
}

#[test]
fn nks_bank_chain_preserves_missing_positions() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("preset.nksf");
    for (raw, expected) in [
        (["Library", "", "Sub-bank"], vec!["Library", "", "Sub-bank"]),
        (["", "Bank", "Sub-bank"], vec!["", "Bank", "Sub-bank"]),
        (["Library", "Bank", ""], vec!["Library", "Bank"]),
    ] {
        let mut b = 1u32.to_le_bytes().to_vec();
        b.push(0x81);
        str_(&mut b, "bankchain");
        b.push(0x93);
        for part in raw {
            str_(&mut b, part);
        }
        std::fs::write(&p, riff(vec![(b"NISI", b)], b"NIKS")).unwrap();
        assert_eq!(read_content(&p).unwrap().metadata.bank, expected);
    }
}

#[test]
fn factory_ensemble_returns_visible_snapshots_with_distinct_selectors() {
    fn item(domain: &[u8; 4], id: u32, selector: u8, data: &[u8], children: Vec<Vec<u8>>) -> Vec<u8> {
        let mut frame = Vec::from((44u64 + data.len() as u64).to_le_bytes());
        frame.extend(domain);
        frame.extend(id.to_le_bytes());
        frame.extend(1u32.to_le_bytes());
        frame.extend(24u64.to_le_bytes());
        frame.extend(b"DSIN");
        frame.extend(1u32.to_le_bytes().repeat(3));
        frame.extend(data);
        let mut out = vec![0; 8];
        out.extend(1u32.to_le_bytes());
        out.extend(b"hsin");
        out.extend(1u32.to_le_bytes());
        out.extend(0u32.to_le_bytes());
        out.extend([selector; 16]);
        out.extend(frame);
        out.extend(1u32.to_le_bytes());
        out.extend((children.len() as u32).to_le_bytes());
        for (i, child) in children.into_iter().enumerate() {
            out.extend((100 + i as u32).to_le_bytes());
            out.extend(&child[48..56]);
            out.extend(child);
        }
        let len = out.len() as u64;
        out[..8].copy_from_slice(&len.to_le_bytes());
        out
    }
    let snapshot = |id, visibility, kind| {
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.name = "Echo".into();
        info.bank = vec!["Reaktor".into(), "Test bank".into()];
        if id == 0x78 {
            info.name.clear();
            info.bank = vec![String::new(), "Explicit bank".into()];
        }
        let category = if kind == "1" { ["Kits", "Analog Kit"] } else { ["Delay", "Modulated/FX Delay"] };
        info.set_tags(&[category.map(String::from).into()], &[]);
        info.set_prop("\\@visib", visibility);
        info.set_prop("\\@devicetypeflags", kind);
        let mut data = Vec::from(1u32.to_le_bytes());
        data.extend(info.to_bytes());
        item(b"DSIN", 101, id, &[], vec![item(b"DSIN", 108, 1, &data, vec![])])
    };
    let tree = |programs, layers: &[u32]| {
        let mut group = item(b"DSIN", 103, 1, &[], programs);
        for &id in layers {
            group = item(b"RTKR", id, 1, &[], vec![group]);
        }
        item(b"DSIN", 118, 1, &[], vec![group])
    };
    let ensemble = |programs| tree(programs, &[2, 1, 4, 5]);
    let wrapped = tree(vec![snapshot(0x12, "0", "1"), snapshot(0x34, "1", "1")], &[2, 1, 3, 4, 5]);
    let dir = tempfile::tempdir().unwrap();
    let wrapped_path = dir.path().join("Wrapped.ens");
    std::fs::write(&wrapped_path, wrapped).unwrap();
    let wrapped_rows = read_reaktor_ensemble(&wrapped_path).unwrap();
    assert_eq!(wrapped_rows.len(), 1);
    assert_eq!(wrapped_rows[0].reference.selector, [0x12; 16]);
    wrapped_rows[0].reference.validate(&wrapped_path).unwrap();
    let bytes = ensemble(vec![snapshot(0x12, "0", "1"), snapshot(0x34, "0", "2"), snapshot(0x56, "1", "1"), snapshot(0x78, "0", "2")]);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Synthetic.rkplr");
    std::fs::write(&path, &bytes).unwrap();
    let rows = read_reaktor_ensemble(&path).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2].metadata.name.as_deref(), Some("Snapshot 1.4"));
    assert_eq!(rows[2].metadata.bank, ["Reaktor", "Explicit bank"]);
    assert_eq!(rows[2].metadata.kind, Some(ContentKind::Effect));
    assert_eq!(rows[2].reference.selector, [0x78; 16]);
    rows[2].reference.validate(&path).unwrap();
    assert_eq!(rows[0].metadata.name, rows[1].metadata.name);
    assert_eq!(rows[0].metadata.bank, ["Reaktor", "Test bank"]);
    assert_eq!(rows[0].metadata.kind, Some(ContentKind::Instrument));
    assert_eq!(rows[1].metadata.kind, Some(ContentKind::Effect));
    assert_eq!(rows[0].metadata.types, [vec!["Drums", "Kit"]]);
    assert_eq!(rows[0].metadata.characters, ["Analog"]);
    assert_eq!(rows[1].metadata.types, [vec!["Delay", "Modulated"]]);
    assert_eq!((rows[1].reference.bank, rows[1].reference.program), (0, 1));
    assert_eq!(rows[0].reference.selector, [0x12; 16]);
    assert_eq!(rows[0].metadata.uuid.as_deref(), Some("21212121-2121-2121-2121-212121212121"));
    assert_ne!(rows[0].reference.selector, rows[1].reference.selector);
    rows[1].reference.validate(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 1]).unwrap();
    assert!(read_reaktor_ensemble(&path).is_err());
    assert!(rows[1].reference.validate(&path).is_ok());
    // With no tagged siblings, only a verified ensemble identity may fill the
    // missing product. A renamed file retains both the classification and UUID.
    let mut incomplete = ensemble(vec![snapshot(0x78, "0", "2")]);
    std::fs::write(&path, &incomplete).unwrap();
    let unknown = read_reaktor_ensemble(&path).unwrap().remove(0);
    assert_eq!(unknown.metadata.bank, ["", "Explicit bank"]);
    incomplete[24..40].copy_from_slice(&0x894ec885_a7a0_45b2_8735_9cb2825eaf3au128.to_be_bytes());
    std::fs::write(&path, &incomplete).unwrap();
    let prism_fx = read_reaktor_ensemble(&path).unwrap().remove(0);
    assert_eq!(prism_fx.metadata.bank, ["Prism", "Explicit bank"]);
    assert_eq!(prism_fx.metadata.uuid, unknown.metadata.uuid);
    assert_eq!(prism_fx.metadata.kind, Some(ContentKind::Effect));
    std::fs::write(&path, b"unsupported").unwrap();
    assert!(read_reaktor_ensemble(&path).is_err());
    assert!(rows[1].reference.validate(&path).is_err());
}
