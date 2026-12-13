/// Read the embedded ensemble locator from a Reaktor snapshot header.
pub fn reaktor_snapshot_reference(raw: &[u8]) -> Result<String, String> {
    if raw.get(12..16) != Some(b"hsin") {
        return Err("not a Reaktor NISound snapshot".into());
    }
    let marker: Vec<u8> = "file://".encode_utf16().flat_map(u16::to_le_bytes).collect();
    // The locator precedes the sound metadata; never inspect the compressed snapshot.
    let head = &raw[..raw.len().min(4096)];
    let at = head.windows(marker.len()).position(|w| w == marker).ok_or("Reaktor snapshot has no ensemble reference")?;
    let len = at
        .checked_sub(4)
        .and_then(|i| head.get(i..at))
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize)
        .filter(|n| (7..=2048).contains(n))
        .ok_or("invalid Reaktor ensemble reference length")?;
    let bytes = head.get(at..at + len * 2).ok_or("truncated Reaktor ensemble reference")?;
    let units: Vec<_> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    let text = String::from_utf16(&units).map_err(|_| "invalid Reaktor ensemble reference")?;
    decode_uri(&text[7..])
}

fn decode_uri(s: &str) -> Result<String, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s.as_bytes()[i] == b'%' {
            let pair = s.as_bytes().get(i + 1..i + 3).ok_or("invalid escape in ensemble reference")?;
            let hex = std::str::from_utf8(pair).map_err(|_| "invalid escape in ensemble reference")?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| "invalid escape in ensemble reference")?);
            i += 3;
        } else {
            out.push(s.as_bytes()[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "invalid UTF-8 ensemble path".into())
}
