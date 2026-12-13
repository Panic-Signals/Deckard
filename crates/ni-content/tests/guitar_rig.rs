use deckard_ni_content::metadata::{ContentKind, read_content};

fn frame(id: u32, body: &[u8]) -> Vec<u8> {
    let mut bytes = (20 + body.len() as u64).to_le_bytes().to_vec();
    bytes.extend_from_slice(b"DSIN");
    bytes.extend_from_slice(&id.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(body);
    bytes
}

fn item(frame: &[u8], children: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut bytes = vec![0; 40];
    bytes[12..16].copy_from_slice(b"hsin");
    bytes.extend_from_slice(frame);
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&(children.len() as u32).to_le_bytes());
    for (kind, child) in children {
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(b"DSIN");
        bytes.extend_from_slice(&kind.to_le_bytes());
        bytes.extend_from_slice(child);
    }
    let len = bytes.len() as u64;
    bytes[..8].copy_from_slice(&len.to_le_bytes());
    bytes
}

fn description(xml: &[u8], declared_len: u32) -> Vec<u8> {
    let mut data = frame(1, &[0; 4]);
    data.extend_from_slice(&[0; 8]);
    data.extend_from_slice(&(12 + u64::from(declared_len)).to_le_bytes());
    data.extend_from_slice(b" LMX");
    data.extend_from_slice(&1u32.to_le_bytes());
    data.extend_from_slice(&declared_len.to_le_bytes());
    data.extend_from_slice(xml);
    data.extend_from_slice(&[0; 4]);
    item(&frame(104, &data), &[])
}

const DESCRIPTION: &[u8] = b"<?xml version=\"1.0\"?>
<guitarrig7-database-info>
  <soundinfo version=\"400\">
    <properties><name>Test &amp; Rig</name><author>Tester</author></properties>
    <banks><bank>Demo</bank></banks>
    <attributes>
      <attribute><value>FX Types</value><user-set>RP://FX Types</user-set></attribute>
      <attribute><value>Amps &amp; Cabinets</value><user-set>RP://FX Types\tAmps &amp; Cabinets</user-set></attribute>
      <attribute><value>Creative</value><user-set>RP://Characters\tCreative\t+\tRP://FX Types\tAmps &amp; Cabinets\tCreative</user-set></attribute>
      <attribute><value>Guitar</value><user-set>RP://Input Sources\tGuitar</user-set></attribute>
      <attribute><value>Rock</value><user-set>RP://Genres\tRock</user-set></attribute>
      <attribute><value>Stale</value><user-set>RP://FX Types\tMismatch</user-set></attribute>
    </attributes>
  </soundinfo>
</guitarrig7-database-info>";

#[test]
fn guitar_rig_rack_xml_contains_typed_facets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Test.NGRR");
    let rack = item(&frame(118, &frame(1, &[])), &[(104, description(DESCRIPTION, DESCRIPTION.len() as u32))]);
    std::fs::write(&path, rack).unwrap();

    let read = read_content(&path).unwrap();
    assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    assert_eq!(read.metadata.kind, Some(ContentKind::Effect));
    assert_eq!(read.metadata.name.as_deref(), Some("Test & Rig"));
    assert_eq!(read.metadata.author.as_deref(), Some("Tester"));
    assert_eq!(read.metadata.bank, ["Demo"]);
    assert_eq!(read.metadata.types, [vec!["Amps & Cabinets", "Creative"], vec!["Multi-FX", "Creative"]]);
    assert_eq!(read.metadata.characters, ["Guitar"]);
}

#[test]
fn guitar_rig_6_rack_reports_effect_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Legacy.ngrr");
    let xml = String::from_utf8_lossy(DESCRIPTION)
        .replace("guitarrig7-", "guitarrig6-")
        .replace("<bank>Demo</bank>", "<bank>Guitar Rig 4</bank>");
    let rack = item(&frame(118, &frame(1, &[])), &[(104, description(xml.as_bytes(), xml.len() as u32))]);
    std::fs::write(&path, rack).unwrap();

    let read = read_content(&path).unwrap();
    assert!(read.warnings.is_empty(), "{:?}", read.warnings);
    assert_eq!(read.metadata.preset_product.as_deref(), Some("Guitar Rig 6"));
    assert_eq!(read.metadata.kind, Some(ContentKind::Effect));
    assert_eq!(read.metadata.name.as_deref(), Some("Test & Rig"));
    assert_eq!(read.metadata.author.as_deref(), Some("Tester"));
    assert!(read.metadata.bank.is_empty());
    assert_eq!(read.metadata.types, [vec!["Amps & Cabinets", "Creative"], vec!["Multi-FX", "Creative"]]);
    assert_eq!(read.metadata.characters, ["Guitar"]);
}

#[test]
fn guitar_rig_uses_only_declared_metadata_and_rejects_truncated_xml() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Test.ngrr");
    let rack = item(&frame(118, &frame(1, &[])), &[(115, description(DESCRIPTION, DESCRIPTION.len() as u32))]);
    std::fs::write(&path, rack).unwrap();
    assert!(read_content(&path).unwrap().metadata.types.is_empty());

    let rack = item(&frame(118, &frame(1, &[])), &[(104, description(DESCRIPTION, DESCRIPTION.len() as u32 + 100))]);
    std::fs::write(&path, rack).unwrap();
    let read = read_content(&path).unwrap();
    assert!(!read.warnings.is_empty());
    assert!(read.metadata.types.is_empty());
}
