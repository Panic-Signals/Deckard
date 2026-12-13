use quick_xml::{Reader, events::Event};

const METADATA_MARKER: &[u8] = b"/\\ NI FC MTD  /\\";
const DIRECTORY_MARKER: &[u8] = b"/\\ NI FC TOC  /\\";
const XML_START: usize = 256;
const XML_LIMIT: usize = XML_START + 64 * 1024;
const SECOND_METADATA: usize = 512_256;
const HEADER: usize = 512_512;
const DIRECTORY: usize = 513_152;
const RECORD_SIZE: usize = 640;

/// Bound the amount read from an installed resource archive.
pub const MAX_NICNT_BYTES: usize = 16 * 1024 * 1024;

/// Browser resources claimed by the selected registration. Each pair is ordered MST, VB.
#[derive(Debug)]
pub struct NicntArtwork<'a> {
    pub name: String,
    pub thumbnail: [Option<&'a [u8]>; 2],
    pub logo: [Option<&'a [u8]>; 2],
}

/// Read the resource table in NI FC MTD/TOC archives. The record offset and its
/// successor frame each payload. The archive's ProductHints ties its resource
/// directory name to the selected Native Access registration.
pub fn nicnt_artwork<'a>(bytes: &'a [u8], registered_name: &str) -> Option<NicntArtwork<'a>> {
    if bytes.len() > MAX_NICNT_BYTES
        || !bytes.starts_with(METADATA_MARKER)
        || !bytes.get(SECOND_METADATA..)?.starts_with(METADATA_MARKER)
        || word(bytes, HEADER)? != 1
        || bytes.get(HEADER + 8..HEADER + 16)? != [0xf0; 8]
        || !bytes.get(HEADER + 32..)?.starts_with(DIRECTORY_MARKER)
    {
        return None;
    }
    let count = word(bytes, HEADER + 16)?;
    let payload_length = word(bytes, HEADER + 24)?;
    let footer = count.checked_mul(RECORD_SIZE)?.checked_add(DIRECTORY)?;
    let payload_start = footer.checked_add(RECORD_SIZE)?;
    if payload_start.checked_add(payload_length)? > MAX_NICNT_BYTES {
        return None;
    }
    let footer = bytes.get(footer..payload_start)?;
    if word(footer, 0)? != payload_length || footer[8..16] != [0xf1; 8] || !footer[32..].starts_with(DIRECTORY_MARKER) {
        return None;
    }

    let name = product_name(bytes.get(XML_START..XML_LIMIT)?, registered_name)?;
    let name_key = name.to_lowercase();
    let mut assets = [None; 4];
    let mut seen = [false; 4];
    let mut start = word(bytes, DIRECTORY)?;
    if start != 0 {
        return None;
    }
    for index in 0..count {
        let record = DIRECTORY + index * RECORD_SIZE;
        let end = word(bytes, record + RECORD_SIZE)?;
        if word(bytes, record + 8)? != index + 1 || start > end || end > payload_length {
            return None;
        }
        let resource = bytes.get(payload_start + start..payload_start + end);
        start = end;
        let Some(role) = role(&bytes[record + 32..record + RECORD_SIZE], &name_key) else { continue };
        assets[role] = if seen[role] { None } else { resource.filter(|png| bounded_png(png)) };
        seen[role] = true;
    }
    let [mst_thumbnail, vb_thumbnail, mst_logo, vb_logo] = assets;
    Some(NicntArtwork { name, thumbnail: [mst_thumbnail, vb_thumbnail], logo: [mst_logo, vb_logo] })
}

fn word(bytes: &[u8], offset: usize) -> Option<usize> {
    u64::from_le_bytes(bytes.get(offset..offset + 8)?.try_into().ok()?).try_into().ok()
}

fn product_name(bytes: &[u8], registered_name: &str) -> Option<String> {
    let xml = bytes.split(|&byte| byte == 0).next()?;
    let mut reader = Reader::from_reader(xml);
    let mut name = None;
    let mut reg_key = None;
    let mut depth = 0;
    let mut saw_product = false;
    loop {
        match reader.read_event().ok()? {
            Event::Start(e) if depth == 0 && !saw_product && e.name().as_ref() == b"ProductHints" => depth += 1,
            Event::Start(e) if depth == 1 && !saw_product && e.name().as_ref() == b"Product" => {
                saw_product = true;
                depth += 1;
            }
            Event::Start(e) if depth == 2 => {
                let tag = e.name();
                let field = match tag.as_ref() {
                    b"Name" => Some(&mut name),
                    b"RegKey" => Some(&mut reg_key),
                    _ => None,
                };
                if let Some(field) = field {
                    let value = reader.read_text(tag).ok()?.decode().ok()?.into_owned();
                    let value = quick_xml::escape::unescape(&value).ok()?;
                    let value = value.trim();
                    if value.is_empty() || value.contains(['<', '|']) || field.replace(value.to_owned()).is_some() {
                        return None;
                    }
                } else {
                    reader.read_to_end(tag).ok()?;
                }
            }
            Event::Empty(e) if depth == 2 && !matches!(e.name().as_ref(), b"Name" | b"RegKey") => {}
            Event::End(_) if depth > 0 => depth -= 1,
            Event::Text(e) if e.decode().ok()?.trim().is_empty() => {}
            Event::Decl(_) | Event::Comment(_) => {}
            Event::Eof if saw_product && depth == 0 => break,
            _ => return None,
        }
    }
    let name = name?;
    let registration = reg_key.as_deref().unwrap_or(&name);
    (registration.to_lowercase() == registered_name.trim().to_lowercase()).then_some(name)
}

fn role(bytes: &[u8], name_key: &str) -> Option<usize> {
    let units: Vec<_> = bytes.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
    let name = String::from_utf16(&units[..units.iter().position(|&n| n == 0)?]).ok()?;
    let mut path = name.split('|');
    if path.next()? != ".PAResources" || path.next()? != "image" || path.next()?.to_lowercase() != name_key {
        return None;
    }
    let file = path.next()?;
    if path.next().is_some() {
        return None;
    }
    ["MST_artwork.png", "VB_artwork.png", "MST_logo.png", "VB_logo.png"].iter().position(|name| file.eq_ignore_ascii_case(name))
}

fn bounded_png(bytes: &[u8]) -> bool {
    const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR";
    const PNG_END: &[u8] = b"\0\0\0\0IEND\xaeB`\x82";
    if bytes.len() < 45 || bytes.len() > 4 * 1024 * 1024 || !bytes.starts_with(PNG_HEADER) || !bytes.ends_with(PNG_END) {
        return false;
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    (1..=2048).contains(&width) && (1..=2048).contains(&height)
}
