use super::nicnt_artwork;

fn png(label: u8, dimension: u32) -> Vec<u8> {
    let mut image = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    image.extend(dimension.to_be_bytes());
    image.extend(1u32.to_be_bytes());
    image.extend([8, 2, 0, 0, 0, 0, 0, 0, label]);
    image.extend(b"\0\0\0\0IEND\xaeB`\x82");
    image
}

fn archive(hints: &str, records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut bytes = vec![0; 513_152 + (records.len() + 1) * 640];
    let metadata = b"/\\ NI FC MTD  /\\";
    let directory = b"/\\ NI FC TOC  /\\";
    bytes[..16].copy_from_slice(metadata);
    let xml = format!("<ProductHints><Product>{hints}</Product></ProductHints>");
    bytes[256..256 + xml.len()].copy_from_slice(xml.as_bytes());
    bytes[512_256..512_272].copy_from_slice(metadata);
    bytes[512_512..512_520].copy_from_slice(&1u64.to_le_bytes());
    bytes[512_520..512_528].fill(0xf0);
    bytes[512_528..512_536].copy_from_slice(&(records.len() as u64).to_le_bytes());
    let total = records.iter().map(|(_, data)| data.len() as u64).sum::<u64>();
    bytes[512_536..512_544].copy_from_slice(&total.to_le_bytes());
    bytes[512_544..512_560].copy_from_slice(directory);
    let mut offset = 0u64;
    for (index, (path, data)) in records.iter().enumerate() {
        let record = 513_152 + index * 640;
        bytes[record..record + 8].copy_from_slice(&offset.to_le_bytes());
        bytes[record + 8..record + 16].copy_from_slice(&(index as u64 + 1).to_le_bytes());
        for (pair, ch) in bytes[record + 32..record + 640].chunks_exact_mut(2).zip(path.encode_utf16()) {
            pair.copy_from_slice(&ch.to_le_bytes());
        }
        bytes.extend(*data);
        offset += data.len() as u64;
    }
    let footer = 513_152 + records.len() * 640;
    bytes[footer..footer + 8].copy_from_slice(&offset.to_le_bytes());
    bytes[footer + 8..footer + 16].fill(0xf1);
    bytes[footer + 32..footer + 48].copy_from_slice(directory);
    bytes
}

#[test]
fn framed_roles_belong_to_registered_product_and_its_display_name() {
    let mst = png(1, 134);
    let vb = png(2, 96);
    let logo = png(3, 240);
    let track = png(4, 190);
    let bytes = archive(
        "<Name>Atlas</Name><InternalName>Atlas R2</InternalName><RegKey>Atlas R2</RegKey>",
        &[
            (".PAResources|image|Another|MST_logo.png", &track),
            (".PAResources|image|Atlas|Unrelated|MST_logo.png", &track),
            (".PAResources|image|Atlas|VB_artwork.png", &vb),
            (".PAResources|image|Atlas|MST_logo.png", &logo),
            (".PAResources|image|Atlas|MST_artwork.png", &mst),
        ],
    );
    let art = nicnt_artwork(&bytes, "ATLAS R2").unwrap();
    assert_eq!(art.name, "Atlas");
    assert_eq!(art.thumbnail, [Some(mst.as_slice()), Some(vb.as_slice())]);
    assert_eq!(art.logo, [Some(logo.as_slice()), None]);
    assert!(nicnt_artwork(&bytes, "Atlas").is_none());
    assert!(nicnt_artwork(&bytes, "Another").is_none());
}

#[test]
fn isolated_bad_asset_keeps_the_other_role() {
    let tile = png(1, 134);
    let logo = png(2, 240);
    let mut bytes = archive(
        "<Name>Atlas</Name>",
        &[(".PAResources|image|Atlas|MST_artwork.png", &tile), (".PAResources|image|Atlas|MST_logo.png", &logo)],
    );
    bytes.pop();
    let art = nicnt_artwork(&bytes, "Atlas").unwrap();
    assert_eq!(art.thumbnail, [Some(tile.as_slice()), None]);
    assert_eq!(art.logo, [None; 2]);
    for size in [0, 256, 512_559, 513_152, 513_152 + 1_280 + 40] {
        assert!(nicnt_artwork(&bytes[..size], "Atlas").is_none(), "truncated at {size}");
    }
}

#[test]
fn oversized_or_duplicate_resources_cannot_override_verified_roles() {
    let oversized = png(1, 16384);
    let vb = png(2, 96);
    let logo = png(3, 240);
    let bytes = archive(
        "<Name>Atlas</Name>",
        &[
            (".PAResources|image|Atlas|MST_artwork.png", &oversized),
            (".PAResources|image|Atlas|VB_artwork.png", &vb),
            (".PAResources|image|Atlas|MST_logo.png", &logo),
            (".PAResources|image|Atlas|MST_logo.png", &logo),
        ],
    );
    let art = nicnt_artwork(&bytes, "Atlas").unwrap();
    assert_eq!(art.thumbnail, [None, Some(vb.as_slice())]);
    assert_eq!(art.logo, [None; 2]);

    let bytes = archive("<Name>Atlas</Name><Name>Another</Name>", &[]);
    assert!(nicnt_artwork(&bytes, "Atlas").is_none());
}
