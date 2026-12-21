use super::*;
use std::io::{Read, Seek, SeekFrom};
fn bytes<R: Read + Seek>(r: &mut R, at: u64, n: usize) -> Result<Vec<u8>, ReadError> {
    r.seek(SeekFrom::Start(at))?;
    let mut b = vec![0; n];
    r.read_exact(&mut b)?;
    Ok(b)
}
pub(super) fn reaktor_snapshot<R: Read + Seek>(r: &mut R, len: u64, out: &mut MetadataRead) -> Result<(), ReadError> {
    native_sound(r, len, out)?;
    if let Ok(locator) = reaktor_snapshot_reference(&bytes(r, 0, len.min(4096) as usize)?) {
        let file = locator.rsplit(['/', '\\']).next().unwrap_or_default();
        if let Some((name, ext)) = file.rsplit_once('.')
            && !name.is_empty()
            && ["ens", "rkplr"].iter().any(|e| ext.eq_ignore_ascii_case(e))
        {
            out.metadata.preset_product = Some(name.into());
        }
    }
    Ok(())
}
fn terminal_wave_id3(id: &[u8], next: u64, len: u64) -> bool {
    next == len && id.eq_ignore_ascii_case(b"ID3 ")
}

// Some WAVE writers omit a pad after odd-sized PCM data and resume word
// alignment at a later chunk. Inspect only the two possible header boundaries.
fn wave_next<R: Read + Seek>(r: &mut R, next: u64, size: usize, end: u64, len: u64, has_data: bool) -> Result<u64, ReadError> {
    let pad = size & 1;
    let standard = next + pad as u64;
    if (pad == 0 && next.is_multiple_of(2)) || end - next < 8 {
        return Ok(standard);
    }
    let headers = bytes(r, next, (end - next).min(9) as usize)?;
    let fits = |offset: usize| {
        headers.get(offset..offset + 8).is_some_and(|h| {
            let chunk_end = next + offset as u64 + 8 + u64::from(u32::from_le_bytes(h[4..8].try_into().unwrap()));
            h[..4].iter().all(|c| (b' '..=b'~').contains(c))
                && (chunk_end <= end || (has_data && terminal_wave_id3(&h[..4], chunk_end, len)))
        })
    };
    let other = 1 - pad;
    // At an unpadded smpl header, the low size byte can appear to complete
    // a printable FourCC for a zero-length chunk at the padded offset.
    let unpadded_smpl = pad == 1 && headers.starts_with(b"smpl") && headers.get(5..9) == Some(&[0; 4]);
    if (!fits(pad) || unpadded_smpl) && (other == 0 || headers[0] == 0) && fits(other) { Ok(next + other as u64) } else { Ok(standard) }
}

fn recovered_wave_id3(tag: &[u8], out: &mut MetadataRead) -> Result<(), String> {
    let size = tag.get(6..10).ok_or("truncated ID3 tag")?;
    if 10 + id3::sync(size)? != tag.len() {
        return Err("invalid terminal ID3 size".into());
    }
    let mut recovered = MetadataRead::default();
    id3::parse(tag, &mut recovered)?;
    if recovered.warnings.is_empty() {
        out.metadata.fill(recovered.metadata);
    }
    out.warnings.extend(recovered.warnings);
    Ok(())
}

pub(super) fn chunks<R: Read + Seek>(r: &mut R, len: u64, out: &mut MetadataRead) -> Result<(), ReadError> {
    if len < 12 {
        return Err("truncated container header".into());
    }
    let container = bytes(r, 0, 12)?;
    let big = &container[..4] == b"FORM";
    if !big && &container[..4] != b"RIFF" {
        return Err("not a RIFF/AIFF container".into());
    }
    let number = |b: &[u8]| if big { u32::from_be_bytes(b.try_into().unwrap()) } else { u32::from_le_bytes(b.try_into().unwrap()) };
    let wave = !big && &container[8..12] == b"WAVE";
    let declared_end = 8 + number(&container[4..8]) as u64;
    if (declared_end > len && !wave) || declared_end < 12 {
        return Err("truncated container".into());
    }
    // WAVE lengths can be stale. Require chunks to fit both extents, with
    // one exception for a complete terminal ID3 chunk after the audio data.
    let end = declared_end.min(len);
    let mut at = 12;
    let mut total = 0;
    let mut count = 0;
    let mut has_wave_data = false;
    while at < end {
        count += 1;
        if count > 100000 {
            return Err("container chunk limit".into());
        }
        if end - at < 8 {
            return Err("truncated chunk header".into());
        }
        let h = bytes(r, at, 8)?;
        let n = number(&h[4..]) as usize;
        at += 8;
        let next = at.checked_add(n as u64).ok_or("chunk overflow")?;
        let recover = next > end && has_wave_data && terminal_wave_id3(&h[..4], next, len);
        if next > end && !recover {
            return Err("truncated chunk".into());
        }
        has_wave_data |= wave && &h[..4] == b"data" && n > 0;
        let plid = &h[..4] == b"PLID" && &container[8..12] == b"NIKS";
        if h[..4].eq_ignore_ascii_case(b"ID3 ") || &h[..4] == b"NISI" || plid {
            if n > BLOCK || total + n > TOTAL {
                out.warnings.push("metadata size limit".into());
            } else {
                total += n;
                let b = bytes(r, at, n)?;
                let result = if plid {
                    b.get(4..).ok_or_else(|| "truncated PLID".into()).and_then(|b| nks::read_plugin_name(b, &mut out.metadata))
                } else if &h[..4] == b"NISI" {
                    b.get(4..).ok_or_else(|| "truncated NISI".into()).and_then(from_nks).map(|m| out.metadata.fill(m))
                } else if recover {
                    recovered_wave_id3(&b, out)
                } else {
                    id3::parse(&b, out)
                };
                if let Err(e) = result {
                    out.warnings.push(e);
                }
            }
        }
        if next >= end {
            break;
        }
        at = if wave { wave_next(r, next, n, end, len, has_wave_data)? } else { next + (n & 1) as u64 };
    }
    Ok(())
}
pub(super) fn mp3<R: Read + Seek>(r: &mut R, len: u64, out: &mut MetadataRead) -> Result<(), ReadError> {
    if len < 10 {
        return Ok(());
    }
    let h = bytes(r, 0, 10)?;
    if &h[..3] != b"ID3" {
        return Ok(());
    }
    let n = id3::sync(&h[6..10])? + 10;
    if n > BLOCK {
        return Err("metadata size limit".into());
    }
    if n as u64 > len {
        return Err("truncated ID3 tag".into());
    }
    id3::parse(&bytes(r, 0, n)?, out)?;
    Ok(())
}
/// Follow item/frame headers and seek over all non-description payloads.
pub(super) fn maschine<R: Read + Seek>(r: &mut R, len: u64, out: &mut MetadataRead) -> Result<(), ReadError> {
    let mut budget = 10000;
    item(r, 0, len, 0, &mut budget, false, out).map(|_| ())
}

/// Some versions of these preset formats do not use an NI Sound container.
pub(super) fn native_sound<R: Read + Seek>(r: &mut R, len: u64, out: &mut MetadataRead) -> Result<(), ReadError> {
    if len >= 16 && bytes(r, 12, 4)? == b"hsin" {
        let mut budget = 10000;
        item(r, 0, len, 0, &mut budget, true, out)?;
    }
    Ok(())
}
fn item<R: Read + Seek>(
    r: &mut R,
    start: u64,
    limit: u64,
    depth: usize,
    budget: &mut usize,
    preset: bool,
    out: &mut MetadataRead,
) -> Result<u64, ReadError> {
    if depth > 64 || *budget == 0 {
        return Err("Maschine container nesting/node limit".into());
    }
    *budget -= 1;
    if limit - start < 68 {
        return Err("truncated Maschine item".into());
    }
    let h = bytes(r, start, 40)?;
    if &h[12..16] != b"hsin" {
        return Err("invalid Maschine item".into());
    }
    let size = u64::from_le_bytes(h[..8].try_into().unwrap());
    let end = start.checked_add(size).filter(|e| *e <= limit && size >= 68).ok_or("invalid item size")?;
    let frame = bytes(r, start + 40, 20)?;
    let frame_end = (start + 40).checked_add(u64::from_le_bytes(frame[..8].try_into().unwrap())).ok_or("frame size overflow")?;
    if frame_end > end || frame_end < start + 60 {
        return Err("invalid frame size".into());
    }
    let mut at = start + 40;
    let mut parents = Vec::new();
    for _ in 0..64 {
        if end - at < 20 {
            return Err("truncated Maschine frame".into());
        }
        let h = bytes(r, at, 20)?;
        let id = u32::from_le_bytes(h[12..16].try_into().unwrap());
        // The Kontakt/Battery preset wraps the DSIN base chain in a 4KIN/3 frame.
        let kontakt_wrapper = at == start + 40 && &h[8..12] == b"4KIN" && id == 3;
        if &h[8..12] != b"DSIN" && !kontakt_wrapper {
            // Native presets can put opaque resources beside the description.
            // Their declared item size was checked above. Do not search their state.
            if preset && depth > 0 && at == start + 40 {
                return Ok(end);
            }
            return Err("invalid Maschine frame".into());
        }
        let n = u64::from_le_bytes(h[..8].try_into().unwrap());
        let fe = at
            .checked_add(n)
            .filter(|e| *e <= parents.last().map(|(_, e)| *e).unwrap_or(frame_end) && n >= 20)
            .ok_or("invalid nested frame size")?;
        at += 20;
        if id == 1 {
            at = fe;
            for (id, parent_end) in parents.into_iter().rev() {
                if id == 108 {
                    let n = (parent_end - at) as usize;
                    if n > BLOCK {
                        return Err("metadata size limit".into());
                    }
                    let b = bytes(r, at, n)?;
                    out.metadata.fill(from_nisound(b.get(4..).ok_or("truncated SoundInfo")?, preset)?);
                    return Ok(end);
                }
                at = parent_end;
            }
            break;
        }
        parents.push((id, fe));
    }
    if end - frame_end < 8 {
        return Err("truncated child list".into());
    }
    let list = bytes(r, frame_end, 8)?;
    let n = u32::from_le_bytes(list[4..].try_into().unwrap());
    let mut at = frame_end + 8;
    for _ in 0..n {
        if at + 12 > end {
            return Err("truncated child list".into());
        }
        at = item(r, at + 12, end, depth + 1, budget, preset, out)?;
        if out.metadata.name.is_some() {
            return Ok(end);
        }
    }
    Ok(end)
}
