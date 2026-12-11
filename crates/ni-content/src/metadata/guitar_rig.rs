//! Reads the Guitar Rig rack's XML description resource and skips rack state.
use super::xml_fields::{self, children, skip, text};
use super::{BLOCK, ContentKind, ContentMetadata, MetadataRead};
use quick_xml::{Reader, events::Event, name::QName};
use std::{
    collections::BTreeSet,
    io::{Read, Seek, SeekFrom},
};

pub(super) fn read<R: Read + Seek>(r: &mut R, len: u64, out: &mut MetadataRead) -> Result<(), String> {
    let root = item_end(r, 0, len)?;
    let (_, list) = frame(r, 40, root)?;
    let header = fixed::<8>(r, list, root)?;
    let count = u32_at(&header, 4);
    if count > 256 {
        return Err("Guitar Rig resource count limit".into());
    }
    let mut at = list + 8;
    for _ in 0..count {
        let entry = fixed::<12>(r, at, root)?;
        let child = at + 12;
        at = item_end(r, child, root)?;
        if &entry[4..8] != b"DSIN" || u32_at(&entry, 8) != 104 {
            continue;
        }
        let (kind, end) = frame(r, child + 40, at)?;
        let (base_kind, payload) = frame(r, child + 60, end)?;
        if kind != 104 || base_kind != 1 {
            return Err("invalid Guitar Rig description frame".into());
        }

        // Two u32 fields before the XML resource. Its size excludes the u64 size field,
        // and includes the FourCC, version and text length before the UTF-8 XML.
        let chunk = span_end(payload, 8, end)?;
        let header = fixed::<20>(r, chunk, end)?;
        let n = u32_at(&header, 16) as usize;
        if &header[8..12] != b" LMX" || u32_at(&header, 12) != 1 || u64_at(&header, 0) != 12 + n as u64 {
            return Err("invalid Guitar Rig XML resource".into());
        }
        if n > BLOCK {
            return Err("Guitar Rig XML metadata size limit".into());
        }
        span_end(chunk + 20, n as u64, end)?;
        let mut xml = vec![0; n];
        r.read_exact(&mut xml).map_err(|e| e.to_string())?;
        out.metadata = xml_description(&xml)?;
        return Ok(());
    }
    Ok(())
}

fn item_end<R: Read + Seek>(r: &mut R, at: u64, limit: u64) -> Result<u64, String> {
    let header = fixed::<40>(r, at, limit)?;
    let n = u64_at(&header, 0);
    if &header[12..16] != b"hsin" || n < 60 {
        return Err("invalid Guitar Rig item".into());
    }
    span_end(at, n, limit)
}

fn frame<R: Read + Seek>(r: &mut R, at: u64, limit: u64) -> Result<(u32, u64), String> {
    let header = fixed::<20>(r, at, limit)?;
    let n = u64_at(&header, 0);
    if &header[8..12] != b"DSIN" || n < 20 {
        return Err("invalid Guitar Rig frame".into());
    }
    Ok((u32_at(&header, 12), span_end(at, n, limit)?))
}

fn span_end(at: u64, n: u64, limit: u64) -> Result<u64, String> {
    at.checked_add(n).filter(|end| *end <= limit).ok_or_else(|| "truncated Guitar Rig resource".into())
}

fn fixed<const N: usize>(r: &mut (impl Read + Seek), at: u64, limit: u64) -> Result<[u8; N], String> {
    span_end(at, N as u64, limit)?;
    r.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    let mut bytes = [0; N];
    r.read_exact(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn xml_description(bytes: &[u8]) -> Result<ContentMetadata, String> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);
    let mut result = None;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(root)
                if result.is_none() && matches!(root.name().as_ref(), b"guitarrig6-database-info" | b"guitarrig7-database-info") =>
            {
                let mut info = None;
                children(&mut reader, root.name(), |reader, name| match name.as_ref() {
                    b"soundinfo" if info.is_none() => {
                        info = Some(soundinfo(reader, name)?);
                        Ok(())
                    }
                    b"soundinfo" => Err("duplicate Guitar Rig SoundInfo".into()),
                    _ => skip(reader, name),
                })?;
                let mut info = info.ok_or("missing Guitar Rig SoundInfo")?;
                if root.name().as_ref() == b"guitarrig6-database-info" {
                    info.preset_product = Some("Guitar Rig 6".into());
                    // The legacy XML bank describes the rack library, such as Guitar Rig 4.
                    // The scanner derives the expansion bank from the installation.
                    info.bank.clear();
                }
                result = Some(info);
            }
            Event::Decl(_) | Event::Comment(_) => {}
            Event::Eof => return result.ok_or_else(|| "missing Guitar Rig XML description".into()),
            _ => return Err("invalid Guitar Rig XML description".into()),
        }
    }
}

fn soundinfo(reader: &mut Reader<&[u8]>, name: QName<'_>) -> Result<ContentMetadata, String> {
    let mut info = ContentMetadata { kind: Some(ContentKind::Effect), ..Default::default() };
    let mut types = BTreeSet::new();
    let mut characters = BTreeSet::new();
    children(reader, name, |reader, name| match name.as_ref() {
        b"properties" => xml_fields::properties(reader, name, &mut info),
        b"banks" => children(reader, name, |reader, name| {
            if name.as_ref() == b"bank" {
                info.bank.extend(text(reader, name)?);
                Ok(())
            } else {
                skip(reader, name)
            }
        }),
        b"attributes" => children(reader, name, |reader, name| {
            if name.as_ref() == b"attribute" { attribute(reader, name, &mut types, &mut characters) } else { skip(reader, name) }
        }),
        _ => skip(reader, name),
    })?;
    let mut sorted = types.into_iter().peekable();
    while let Some(kind) = sorted.next() {
        if !sorted.peek().is_some_and(|next| next.starts_with(&kind)) {
            info.types.push(kind);
        }
    }
    info.characters = characters.into_iter().collect();
    Ok(info)
}

fn attribute(
    reader: &mut Reader<&[u8]>,
    name: QName<'_>,
    types: &mut BTreeSet<Vec<String>>,
    characters: &mut BTreeSet<String>,
) -> Result<(), String> {
    if let Some((value, path)) = xml_fields::attribute(reader, name)? {
        // One attribute can assign the same leaf label to several paths in distinct facets.
        for path in path.split("\t+\t") {
            let mut segments = path.split('\t');
            let facet = segments.next();
            let levels: Vec<_> = segments.map(str::trim).collect();
            if levels.last() != Some(&value.as_str()) || levels.iter().any(|s| s.is_empty()) {
                continue;
            }
            match facet {
                Some("RP://FX Types") => {
                    types.insert(levels.into_iter().map(str::to_owned).collect());
                }
                Some("RP://Characters") => {
                    types.insert(vec!["Multi-FX".into(), value.clone()]);
                }
                Some("RP://Input Sources") => {
                    characters.insert(value.clone());
                }
                _ => {}
            }
        }
    }
    Ok(())
}
