//! Older sample GEOBs encode the library and sample family as two banks, in
//! either order. GB.Type and GB.SubType then describe paths under that family.
use super::xml_fields::{attribute, children, properties, skip, text};
use super::{ContentKind, ContentMetadata};
use quick_xml::{Reader, events::Event};

pub(super) fn read(bytes: &[u8]) -> Result<ContentMetadata, String> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(true);
    let mut info = ContentMetadata::default();
    let mut banks = Vec::new();
    let mut types = Vec::new();
    let mut subtypes = Vec::new();
    let mut seen_root = false;
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(root) if !seen_root && root.name().as_ref() == b"soundinfo" => {
                seen_root = true;
                children(&mut reader, root.name(), |reader, name| match name.as_ref() {
                    b"properties" => properties(reader, name, &mut info),
                    b"banks" => children(reader, name, |reader, name| {
                        if name.as_ref() != b"bank" {
                            return skip(reader, name);
                        }
                        if banks.len() >= 3 {
                            return Err("sample XML bank count limit".into());
                        }
                        banks.extend(text(reader, name)?);
                        Ok(())
                    }),
                    b"attributes" => children(reader, name, |reader, name| {
                        if name.as_ref() != b"attribute" {
                            return skip(reader, name);
                        }
                        if let Some((value, facet)) = attribute(reader, name)? {
                            // The shared Type is repeated in each output path.
                            if value.len() > 1024 || types.len() + subtypes.len() >= 256 {
                                return Err("sample XML attribute limit".into());
                            }
                            match facet.as_str() {
                                "GB.Type" => types.push(value),
                                "GB.SubType" => subtypes.push(value),
                                _ => {}
                            }
                        }
                        Ok(())
                    }),
                    _ => skip(reader, name),
                })?;
            }
            Event::Decl(_) | Event::Comment(_) => {}
            Event::Eof if seen_root => break,
            _ => return Err("invalid sample SoundInfo XML".into()),
        }
    }
    let family_kind = |s: &str| match s {
        "Drums" | "One Shots" => Some(ContentKind::OneShot),
        "Loops" => Some(ContentKind::Loop),
        _ => None,
    };
    let [a, b] = banks.as_slice() else { return Ok(ContentMetadata::default()) };
    let (family, library, kind) = match (family_kind(a), family_kind(b)) {
        (Some(kind), None) => (a, b, kind),
        (None, Some(kind)) => (b, a, kind),
        _ => return Ok(ContentMetadata::default()),
    };
    info.kind = Some(kind);
    info.bank.push(library.clone());
    // Each legacy attribute is an independent label. A single Type supplies
    // an unambiguous parent for the SubTypes. Multiple Types do not.
    if let [ty] = types.as_slice()
        && !subtypes.is_empty()
    {
        info.types = subtypes.into_iter().map(|sub| vec![family.clone(), ty.clone(), sub]).collect();
    } else {
        info.types = types.into_iter().map(|ty| vec![family.clone(), ty]).collect();
    }
    Ok(info)
}
