use deckard_ni_content::metadata::{ContentMetadata, read_content};
use mxprj::sound_info::SoundInfo;

fn chunk(id: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend((bytes.len() as u32).to_le_bytes());
    out.extend(bytes);
    out
}

fn description() -> Vec<u8> {
    let mut info = SoundInfo::default();
    info.bank = vec!["Studio".into()];
    info.set_tags(&[vec!["Loops".into(), "Bass".into()]], &["Monophonic".into()]);
    tagged(b"com.native-instruments.nisound.soundinfo", &info.to_bytes())
}

fn tagged(descriptor: &[u8], data: &[u8]) -> Vec<u8> {
    let mut object = vec![0, 0, 0];
    object.extend(descriptor);
    object.push(0);
    object.extend(data);
    let mut frame = b"GEOB".to_vec();
    frame.extend((object.len() as u32).to_be_bytes());
    frame.extend([0, 0]);
    frame.extend(object);
    let mut tag = b"ID3\x03\0\0".to_vec();
    tag.extend([0, (frame.len() >> 14) as u8, ((frame.len() >> 7) & 127) as u8, (frame.len() & 127) as u8]);
    tag.extend(frame);
    chunk(b"ID3 ", &tag)
}

fn read_wave(body: &[u8], declared: usize) -> deckard_ni_content::metadata::MetadataRead {
    let mut wav = b"RIFF".to_vec();
    wav.extend(((declared + 4) as u32).to_le_bytes());
    wav.extend(b"WAVE");
    wav.extend(body);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.wav");
    std::fs::write(&path, wav).unwrap();
    read_content(&path).unwrap()
}

fn assert_tagged(metadata: ContentMetadata) {
    assert_eq!(metadata.bank, ["Studio"]);
    assert_eq!(metadata.types, [vec!["Loops", "Bass"]]);
    assert_eq!(metadata.characters, ["Monophonic"]);
}

#[test]
fn wave_with_overstated_riff_size_retains_complete_metadata_chunks() {
    let body = [chunk(b"data", &[0; 8]), description()].concat();
    assert_tagged(read_wave(&body, body.len() + 312).metadata);
}

#[test]
fn wave_with_understated_riff_size_recovers_terminal_metadata() {
    let body = [chunk(b"data", &[0; 8]), description()].concat();
    for missing in [1, 68] {
        let read = read_wave(&body, body.len() - missing);
        assert!(read.warnings.is_empty(), "{:?}", read.warnings);
        assert_tagged(read.metadata);
    }
}

#[test]
fn wave_with_understated_riff_size_recovers_aligned_metadata_after_unpadded_inst() {
    let body = [chunk(b"data", &[0; 8]), chunk(b"inst", &[0; 7]), chunk(b"acid", &[0; 24]), vec![0], description()].concat();
    assert_tagged(read_wave(&body, body.len() - 1).metadata);
}

#[test]
fn wave_with_unpadded_data_can_resume_word_alignment_at_a_later_boundary() {
    let body = [chunk(b"data", &[0; 3]), chunk(b"LIST", b"INFO"), vec![0], description()].concat();
    assert_tagged(read_wave(&body, body.len()).metadata);
}

#[test]
fn wave_with_unpadded_data_can_recover_smpl_when_shifted_bytes_look_like_a_header() {
    let body = [chunk(b"data", &[0; 3]), chunk(b"smpl", &[0; 60]), vec![0], description()].concat();
    assert_tagged(read_wave(&body, body.len()).metadata);
}

#[test]
fn wave_requires_a_complete_terminal_tag_after_audio_for_riff_size_recovery() {
    let body = description();
    let truncated = read_wave(&body[..body.len() - 12], body.len());
    assert_eq!(truncated.metadata, ContentMetadata::default());
    assert!(!truncated.warnings.is_empty());
    assert_eq!(read_wave(&body, body.len() - 12).metadata, ContentMetadata::default());
    let data = chunk(b"data", &body);
    assert_eq!(read_wave(&data, data.len()).metadata, ContentMetadata::default());
    let data = chunk(b"data", &[0; 8]);
    let terminal = [data.as_slice(), body.as_slice()].concat();
    assert_eq!(read_wave(&terminal, data.len()).metadata, ContentMetadata::default());
    assert_eq!(read_wave(&terminal[..terminal.len() - 1], terminal.len() - 12).metadata, ContentMetadata::default());
    let body = [chunk(b"data", &[0; 8]), body, chunk(b"JUNK", &[0; 8])].concat();
    assert_eq!(read_wave(&body, body.len() - 24).metadata, ContentMetadata::default());
}

#[test]
fn wave_does_not_keep_partial_metadata_from_a_malformed_terminal_tag() {
    let mut tag = description()[8..].to_vec();
    let mut frames = tag.split_off(10);
    frames.extend(b"GEOB\0\0\x01\0\0\0");
    tag[8] = (frames.len() >> 7) as u8;
    tag[9] = (frames.len() & 127) as u8;
    tag.extend(frames);
    let body = [chunk(b"data", &[0; 8]), chunk(b"ID3 ", &tag)].concat();
    let read = read_wave(&body, body.len() - 1);
    assert_eq!(read.metadata, ContentMetadata::default());
    assert!(!read.warnings.is_empty());
}

#[test]
fn legacy_xml_sample_recovers_library_and_qualified_tags() {
    let xml = br#"<soundinfo version="400"><properties><name>Test &amp; Take</name></properties>
        <banks><bank>Drums</bank><bank>Studio</bank></banks>
        <attributes><attribute><user-set>GB.SubType</user-set><value>Analog</value></attribute>
        <attribute><value>Kick</value><user-set>GB.Type</user-set></attribute></attributes></soundinfo>"#;
    let body = tagged(b"com.native-instruments.soundinfo", xml);
    let read = read_wave(&body, body.len());
    assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    let mut m = read.metadata;
    assert_eq!(m.name.as_deref(), Some("Test & Take"));
    assert_eq!(m.bank, ["Studio"]);
    m.normalize_factory_sample_tags(deckard_ni_content::metadata::ContentKind::OneShot);
    assert_eq!(m.types, [vec!["Drums", "Kick"]]);
    assert_eq!(m.characters, ["Analog"]);
}

#[test]
fn legacy_xml_does_not_enrich_a_newer_sample_description() {
    let xml = br#"<soundinfo version="400"><properties><name>Stale name</name></properties>
        <banks><bank>Archive</bank><bank>Drums</bank></banks></soundinfo>"#;
    let old = tagged(b"com.native-instruments.soundinfo", xml);
    let new = description();
    // In a single ID3 tag, either GEOB can appear first.
    for frames in [[&old[18..], &new[18..]], [&new[18..], &old[18..]]] {
        let frames = frames.concat();
        let mut tag = b"ID3\x03\0\0".to_vec();
        tag.extend([0, 0, (frames.len() >> 7) as u8, (frames.len() & 127) as u8]);
        tag.extend(frames);
        let body = chunk(b"ID3 ", &tag);
        let m = read_wave(&body, body.len()).metadata;
        assert!(m.name.is_none());
        assert_tagged(m);
    }
}

#[test]
fn legacy_xml_bounds_repeated_taxonomy_paths() {
    let attribute = "<attribute><user-set>GB.SubType</user-set><value>Analog</value></attribute>";
    let xml = format!(
        "<soundinfo><banks><bank>Drums</bank><bank>Test</bank></banks><attributes>
        <attribute><user-set>GB.Type</user-set><value>Kick</value></attribute>{}</attributes></soundinfo>",
        attribute.repeat(300)
    );
    let body = tagged(b"com.native-instruments.soundinfo", xml.as_bytes());
    let read = read_wave(&body, body.len());
    assert_eq!(read.metadata, ContentMetadata::default());
    assert!(!read.warnings.is_empty());
}
