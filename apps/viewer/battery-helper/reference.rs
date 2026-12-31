pub const HEADER_LEN: usize = 266;
pub const MARKERS: [(usize, &[u8]); 4] = [(12, b"hsin"), (202, b"4KIN\x03\0\0\0"), (222, b"hsin"), (258, b"4KIN\x03\0\0\0")];
// Accepted by the supplied layout only. The output path is supplied by the
// platform that will open the kit, so Wine gets its DOS path.
pub fn encode(header: &[u8], path: &[u8], output: &mut [u8]) -> Option<usize> {
    let absolute = match path {
        [drive, b':', b'\\' | b'/', ..] => drive.is_ascii_alphabetic(),
        [b'/', ..] | [b'\\', b'\\', ..] => true,
        _ => false,
    };
    if header.len() < HEADER_LEN
        || MARKERS.iter().any(|&(offset, marker)| header.get(offset..offset + marker.len()) != Some(marker))
        || !absolute
        || path.contains(&0)
        || core::str::from_utf8(path).is_err()
    {
        return None;
    }
    let len = u32::try_from(path.len()).ok()?;
    let end = 16usize.checked_add(path.len())?;
    let total = end.checked_add(16)?;
    let output = output.get_mut(..total)?;
    for (field, value) in output[..16].chunks_exact_mut(4).zip([1u32, 1, 2, len]) {
        field.copy_from_slice(&value.to_le_bytes());
    }
    output[16..end].copy_from_slice(path);
    output[end..].copy_from_slice(&header[234..250]);
    Some(total)
}

pub fn accepted(handled: i64, result: i32) -> bool {
    handled != 0 && result == 1
}

#[cfg(test)]
#[path = "reference_tests.rs"]
mod tests;
