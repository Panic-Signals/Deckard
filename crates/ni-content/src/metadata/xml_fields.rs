//! Shared elements of the legacy SoundInfo XML descriptions.
use super::ContentMetadata;
use quick_xml::{Reader, events::Event, name::QName};

pub(super) fn children(
    reader: &mut Reader<&[u8]>,
    parent: QName<'_>,
    mut visit: impl FnMut(&mut Reader<&[u8]>, QName<'_>) -> Result<(), String>,
) -> Result<(), String> {
    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            Event::Start(e) => visit(reader, e.name())?,
            Event::End(e) if e.name() == parent => return Ok(()),
            Event::Empty(_) | Event::Comment(_) => {}
            _ => return Err("invalid SoundInfo XML element".into()),
        }
    }
}

pub(super) fn skip(reader: &mut Reader<&[u8]>, name: QName<'_>) -> Result<(), String> {
    reader.read_to_end(name).map(|_| ()).map_err(|e| e.to_string())
}

pub(super) fn text(reader: &mut Reader<&[u8]>, name: QName<'_>) -> Result<Option<String>, String> {
    let text = reader.read_text(name).map_err(|e| e.to_string())?;
    let text = text.decode().map_err(|e| e.to_string())?;
    if text.contains('<') {
        return Err("SoundInfo XML field is not plain text".into());
    }
    let value = quick_xml::escape::unescape(&text).map_err(|e| e.to_string())?;
    Ok((!value.trim().is_empty()).then(|| value.trim().to_string()))
}

pub(super) fn attribute(reader: &mut Reader<&[u8]>, name: QName<'_>) -> Result<Option<(String, String)>, String> {
    let (mut value, mut path) = (None, None);
    children(reader, name, |reader, name| {
        match name.as_ref() {
            b"value" => value = text(reader, name)?,
            b"user-set" => path = text(reader, name)?,
            _ => skip(reader, name)?,
        }
        Ok(())
    })?;
    Ok(value.zip(path))
}

pub(super) fn properties(reader: &mut Reader<&[u8]>, name: QName<'_>, info: &mut ContentMetadata) -> Result<(), String> {
    children(reader, name, |reader, tag| match tag.as_ref() {
        b"name" => {
            info.name = text(reader, tag)?;
            Ok(())
        }
        b"author" => {
            info.author = text(reader, tag)?;
            Ok(())
        }
        b"vendor" => {
            info.vendor = text(reader, tag)?;
            Ok(())
        }
        _ => skip(reader, tag),
    })
}
