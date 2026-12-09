//! A Reaktor `.nrkt` snapshot names an ensemble; it isn't Reaktor's state, and Reaktor
//! given its bytes as state ignores them (nor does it open an `.nrkt` by path). So:
//! find the ensemble ([`reference`], [`resolve`]), have Reaktor open it (by path, as
//! `.ens` presets load: `nks::reaktor_ens`) and save its state, and put the snapshot in
//! that state where Reaktor's own snapshot of the ensemble is ([`Frame`]). The slot is
//! named after the ensemble ("Monark", not "Reaktor 6").
//!
//! Reaktor's state (Reaktor 6, `4RIN` 17 / `CSAR` 6): a header (the ensemble's path, then,
//! for a library's ensemble, the library's name, and the folder), then the host frame,
//! `[u32 length]` and the rest of the state: a prefix (the host's settings, ending in a
//! `BEER` block with the bank and snapshot each instrument last recalled), the ensemble's
//! snapshot as a NISound item (`[u32 length]` then the item), and a tail (the ensemble's
//! MIDI and parameter tables). Every ensemble seen (Monark, Kontour, Prism, Form, Aralsk-7,
//! Kaleidon, Sound School Analog, SubHarmonic) is laid out so.
use std::path::{Path, PathBuf};

/// `raw` (an `.nrkt`'s bytes) as Reaktor's state, and the ensemble's name. `ensemble_state`
/// gives Reaktor's own state with the ensemble at a path opened ([`Frame`]).
pub(crate) fn wrap(raw: &[u8], ensemble_state: impl FnOnce(&Path) -> Result<Vec<u8>, String>) -> Result<(String, Vec<u8>), String> {
    let reference = reference(raw)?;
    let ensemble = resolve(&reference, &content_roots())?;
    let name = ensemble.file_stem().and_then(|s| s.to_str()).ok_or("invalid Reaktor ensemble name")?.to_owned();
    let frame = Frame::parse(&ensemble_state(&ensemble)?)?;
    let raw = instrument_snapshot_as_ensemble(raw, frame.context.as_deref())?;
    Ok((name, frame.with(&raw)))
}

/// Reaktor's state with an ensemble open, around its snapshot: the snapshot goes between
/// `prefix` and `tail`. `context` is the non-musical single-instrument context of its
/// snapshot's program, which an instrument-only snapshot is framed with: `None` for an
/// ensemble whose program is laid out otherwise (several instruments, as Kontour's and
/// Aralsk-7's), which takes whole snapshots only.
#[derive(Debug)]
struct Frame {
    /// The header, up to the host frame's length.
    header: Vec<u8>,
    prefix: Vec<u8>,
    tail: Vec<u8>,
    context: Option<Vec<u8>>,
}

impl Frame {
    fn parse(state: &[u8]) -> Result<Frame, String> {
        let bad = || "Reaktor saved a state DECKARD doesn't know".to_string();
        let u32_at = |b: &[u8], at: usize| b.get(at..at + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize);
        let u64_at = |b: &[u8], at: usize| b.get(at..at + 8).map(|v| u64::from_le_bytes(v.try_into().unwrap()) as usize);
        if state.get(1..5) != Some(b"4RIN") || state.get(11..15) != Some(b"CSAR") {
            return Err(bad());
        }
        // The header's strings vary (a user's own ensemble has no library name): it ends
        // at the host frame's length, the first `u32` that counts the rest of the state.
        let at = (24..state.len().saturating_sub(4)).find(|&at| u32_at(state, at) == Some(state.len() - at - 4)).ok_or_else(bad)?;
        let payload = &state[at + 4..];
        // The `BEER` block: [14][bank][snapshot][?][count], then `count` records of
        // [deadbeef][instrument][bank][snapshot][?], one per instrument; the snapshot item
        // follows at once.
        const RECORD: usize = 20;
        let beer = payload.windows(4).position(|w| w == b"BEER").ok_or_else(bad)?;
        let count = u32_at(payload, beer + 20).filter(|&n| n <= payload.len() / RECORD).ok_or_else(bad)?;
        let records = beer + 24;
        let p = records + count * RECORD;
        if (0..count).any(|r| payload.get(records + r * RECORD..records + r * RECORD + 4) != Some(&[0xde, 0xad, 0xbe, 0xef][..])) {
            return Err(bad());
        }
        // (Empty, length 0, in a state Reaktor saved with the ensemble at its stored snapshot.)
        let n = u32_at(payload, p).ok_or_else(bad)?;
        let snapshot = payload
            .get(p + 4..p + 4 + n)
            .filter(|s| n == 0 || (u64_at(s, 0) == Some(n) && s.get(12..16) == Some(b"hsin")))
            .ok_or_else(bad)?;
        let mut prefix = payload[..p].to_vec();
        // The bank and snapshot recalled last, the ensemble's and each instrument's: left
        // in, Reaktor recalls those stored snapshots over the one given.
        for field in std::iter::once(beer + 8).chain((0..count).map(|r| records + r * RECORD + 8)) {
            prefix[field..field + 8].fill(0);
        }
        Ok(Frame {
            header: state[..at].to_vec(),
            prefix,
            tail: payload[p + 4 + n..].to_vec(),
            context: single_instrument_context(snapshot),
        })
    }

    /// Reaktor's state with `snapshot` (a NISound item, mode 0) in place of its own.
    fn with(&self, snapshot: &[u8]) -> Vec<u8> {
        let len = self.prefix.len() + 4 + snapshot.len() + self.tail.len();
        let mut out = self.header.clone();
        out.extend_from_slice(&(len as u32).to_le_bytes());
        out.extend_from_slice(&self.prefix);
        out.extend_from_slice(&(snapshot.len() as u32).to_le_bytes());
        out.extend_from_slice(snapshot);
        out.extend_from_slice(&self.tail);
        out
    }
}

/// The context an instrument-only snapshot is framed with, from the ensemble's own
/// `snapshot` if its program is one instrument's (mode 0): [633][0][0][1][1][1][map
/// length], the instrument map, the context, then [u32 length] and the musical snapshot
/// to its end. `None` for any other layout.
fn single_instrument_context(snapshot: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |b: &[u8], at: usize| b.get(at..at + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize);
    let m = snapshot.windows(8).position(|w| w == b"DSINm\0\0\0")?;
    if u32_at(snapshot, m + 112) != Some(633) || u32_at(snapshot, m + 116) != Some(0) {
        return None;
    }
    let program = u32_at(snapshot, m + 120).and_then(|n| snapshot.get(m + 124..m + 124 + n))?;
    let from = u32_at(program, 24)?.checked_add(28)?;
    let to = (from..program.len().saturating_sub(4)).find(|&c| u32_at(program, c).is_some_and(|n| c + 4 + n == program.len()))?;
    Some(program[from..to].to_vec())
}

/// An instrument-only snapshot (mode 5) omits the ensemble's instrument table, and Reaktor's
/// state takes mode 0: every map and value byte kept, the snapshot framed as a
/// single-instrument ensemble's program with `context` ([`Frame`]; without one, only a
/// whole snapshot, mode 0, is taken).
fn instrument_snapshot_as_ensemble(raw: &[u8], context: Option<&[u8]>) -> Result<Vec<u8>, String> {
    let u32_at = |at| raw.get(at..at + 4).map(|v| u32::from_le_bytes(v.try_into().unwrap()) as usize);
    let u64_at = |at| raw.get(at..at + 8).map(|v| u64::from_le_bytes(v.try_into().unwrap()) as usize);
    let Some(m) = raw.windows(8).position(|w| w == b"DSINm\0\0\0") else { return Err("Reaktor snapshot has no musical state".into()) };
    let mode = u32_at(m + 116).ok_or("truncated Reaktor musical state")?;
    let body_size = u32_at(m + 120).ok_or("truncated Reaktor musical state")?;
    raw.get(m + 124..m + 124 + body_size).ok_or("truncated Reaktor musical state")?;
    if mode == 0 {
        return Ok(raw.to_vec());
    }
    if mode != 5 {
        return Err(format!("unsupported Reaktor snapshot mode: {mode}"));
    }
    let context = context.ok_or("this ensemble takes whole snapshots only, not an instrument's")?;
    if u32_at(m + 112) != Some(633) || u32_at(m + 124) != Some(633) || u32_at(m + 128) != Some(5) {
        return Err("unsupported Reaktor instrument snapshot version".into());
    }
    let count = u32_at(m + 132).ok_or("truncated instrument snapshot")?;
    let map_len = count.checked_mul(8).and_then(|n| n.checked_add(16)).ok_or("invalid instrument map size")?;
    let body_len = u32_at(m + 120).ok_or("truncated instrument snapshot")?;
    let body = raw.get(m + 124..m + 124 + body_len).ok_or("truncated instrument snapshot body")?;
    let mapping = body.get(..map_len).ok_or("truncated instrument snapshot map")?;
    let snapshot = &body[map_len..];
    let mut program = Vec::new();
    for value in [633u32, 0, 0, 1, 1, 1, map_len as u32] {
        program.extend_from_slice(&value.to_le_bytes());
    }
    program.extend_from_slice(mapping);
    program.extend_from_slice(context);
    program.extend_from_slice(&(snapshot.len() as u32).to_le_bytes());
    program.extend_from_slice(snapshot);
    let mut payload = Vec::new();
    for value in [633u32, 0, program.len() as u32] {
        payload.extend_from_slice(&value.to_le_bytes());
    }
    payload.extend_from_slice(&program);
    let old_len = u64_at(m + 104).ok_or("truncated Reaktor payload size")?;
    if old_len != 12 + body_len {
        return Err("inconsistent Reaktor payload lengths".into());
    }
    let end = m + 112 + old_len;
    let tail = raw.get(end..).ok_or("truncated Reaktor payload")?;
    let mut out = raw[..m + 104].to_vec();
    out.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(tail);
    let delta = out.len() as i64 - raw.len() as i64;
    // Resource root lengths include their child resources; DSINe/t's local
    // metadata lengths do not. Only DSINm's local data length changes too.
    for tag in [b"DSINe\0\0\0", b"DSINt\0\0\0", b"DSINm\0\0\0"] {
        let at = raw.windows(8).position(|w| w == tag).ok_or("missing Reaktor state resource")? + 8;
        let old = u64_at(at).filter(|n| *n <= raw.len().saturating_sub(at)).ok_or("invalid Reaktor resource size")?;
        let len = old.checked_add_signed(delta as isize).ok_or("invalid Reaktor resource size")?;
        out[at..at + 8].copy_from_slice(&(len as u64).to_le_bytes());
        if tag == b"DSINm\0\0\0" {
            let old = u64_at(at + 40).filter(|n| *n <= raw.len().saturating_sub(at + 40)).ok_or("invalid Reaktor musical resource size")?;
            let len = old.checked_add_signed(delta as isize).ok_or("invalid Reaktor musical resource size")?;
            out[at + 40..at + 48].copy_from_slice(&(len as u64).to_le_bytes());
        }
    }
    let len = out.len() as u64;
    out[..8].copy_from_slice(&len.to_le_bytes());
    // The DSINs instrument-only flag is the last byte of its local metadata.
    let s = raw.windows(8).position(|w| w == b"DSINs\0\0\0").ok_or("missing Reaktor snapshot scope")?;
    let local_len = s.checked_sub(8).and_then(u64_at).ok_or("invalid Reaktor snapshot scope")?;
    if local_len != 121 {
        return Err("unsupported Reaktor snapshot scope descriptor".into());
    }
    *out.get_mut(s + 117).ok_or("truncated Reaktor snapshot scope")? = 0;
    Ok(out)
}

fn reference(raw: &[u8]) -> Result<String, String> {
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

fn resolve(reference: &str, roots: &[PathBuf]) -> Result<PathBuf, String> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from);
    resolve_from(reference, roots, home.as_deref())
}

/// [`resolve`], the user's own folders under `home`.
fn resolve_from(reference: &str, roots: &[PathBuf], home: Option<&Path>) -> Result<PathBuf, String> {
    let reference = reference.strip_prefix("localhost/").unwrap_or(reference);
    let path = PathBuf::from(reference.replace('\\', "/"));
    if path.is_absolute() && path.is_file() {
        return Ok(path);
    }
    let mut matches = Vec::new();
    for root in roots {
        let candidate = root.join(&path);
        if candidate.is_file() && !matches.contains(&candidate) {
            matches.push(candidate);
        }
    }
    // A moved user ensemble may retain its previous absolute locator. Relocate by
    // exact filename under registered content roots, refusing ambiguous matches.
    if matches.is_empty()
        && let Some(file) = path.file_name()
    {
        for root in roots {
            let candidate = root.join(file);
            if candidate.is_file() && !matches.contains(&candidate) {
                matches.push(candidate);
            }
        }
    }
    // A user's ensemble that was moved, found by name both in a library and in the user's
    // own folders (Aralsk-7 saved over to Reaktor's Ensembles folder): it was the user's,
    // so it's the user's copy.
    if matches.len() > 1
        && let Some(home) = home
        && path.starts_with(home)
    {
        let own: Vec<PathBuf> = matches.iter().filter(|m| m.starts_with(home)).cloned().collect();
        if own.len() == 1 {
            matches = own;
        }
    }
    match matches.as_slice() {
        [path] => Ok(path.clone()),
        [] => Err(format!("Reaktor ensemble not found: {reference}")),
        _ => Err(format!("ambiguous Reaktor ensemble reference: {reference}")),
    }
}

fn content_roots() -> Vec<PathBuf> {
    let mut roots = registered_roots();
    let public = PathBuf::from(std::env::var_os("PUBLIC").unwrap_or_else(|| "C:/Users/Public".into())).join("Documents");
    // Defaults supplement registry entries, including user ensembles with absolute locators.
    roots.push(public.join("Reaktor Factory Library"));
    if let Some(user) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        let ni = PathBuf::from(user).join("Documents/Native Instruments");
        roots.push(ni.join("Reaktor 6/Ensembles"));
        roots.push(ni.join("User Content/Reaktor"));
    }
    roots.sort();
    roots.dedup();
    roots
}

/// NI's registered content folders (`ContentDir` under each product's key).
fn registered_roots() -> Vec<PathBuf> {
    use windows_sys::Win32::System::Registry::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    let mut roots = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let mut base = std::ptr::null_mut();
        if unsafe { RegOpenKeyExW(hive, wide("SOFTWARE\\Native Instruments").as_ptr(), 0, KEY_READ, &mut base) } != 0 {
            continue;
        }
        let mut index = 0;
        loop {
            let mut name = [0u16; 512];
            let mut len = name.len() as u32;
            let result = unsafe {
                RegEnumKeyExW(
                    base,
                    index,
                    name.as_mut_ptr(),
                    &mut len,
                    std::ptr::null(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if result == 259 {
                break;
            }
            index += 1;
            if result != 0 {
                continue;
            }
            let mut key = std::ptr::null_mut();
            if unsafe { RegOpenKeyExW(base, name.as_ptr(), 0, KEY_READ, &mut key) } != 0 {
                continue;
            }
            let mut path = [0u16; 4096];
            let mut size = (path.len() * 2) as u32;
            let result = unsafe {
                RegGetValueW(
                    key,
                    std::ptr::null(),
                    wide("ContentDir").as_ptr(),
                    RRF_RT_REG_SZ,
                    std::ptr::null_mut(),
                    path.as_mut_ptr().cast(),
                    &mut size,
                )
            };
            unsafe {
                RegCloseKey(key);
            }
            if result == 0 {
                let len = path.iter().position(|c| *c == 0).unwrap_or(path.len());
                if len > 0 {
                    roots.push(PathBuf::from(String::from_utf16_lossy(&path[..len])));
                }
            }
        }
        unsafe {
            RegCloseKey(base);
        }
    }
    roots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locators_decode_relative_and_absolute_paths() {
        for path in ["file://Prism.rkplr", "file://Synthesizers/Sound%20School%20Analog.ens", "file://localhost/C:/My%20Ensembles/Any.ens"]
        {
            let mut raw = vec![0; 24];
            raw[12..16].copy_from_slice(b"hsin");
            raw.extend_from_slice(&(path.encode_utf16().count() as u32).to_le_bytes());
            raw.extend(path.encode_utf16().flat_map(u16::to_le_bytes));
            assert_eq!(reference(&raw).unwrap(), path[7..].replace("%20", " "));
            raw.pop();
            assert!(reference(&raw).is_err());
        }
    }

    /// A Reaktor state in miniature: the header, the host's settings ending in their `BEER`
    /// block (bank and snapshot set, and two instruments' records), a mode-0 snapshot
    /// item, and a tail.
    fn state(context: &[u8], musical: &[u8]) -> Vec<u8> {
        state_with(context, musical, 2)
    }

    /// [`state`] with `records` instruments in the `BEER` block (Kontour's has 1, Aralsk-7's
    /// 3, Kaleidon's 11).
    fn state_with(context: &[u8], musical: &[u8], records: usize) -> Vec<u8> {
        state_in(context, musical, records, &[("C:/Ens/Any.ens", 4), ("Any", 8), ("C:/Ens", 4)])
    }

    /// [`state_with`] with the header's strings, each followed by that many zero bytes.
    fn state_in(context: &[u8], musical: &[u8], records: usize, header: &[(&str, usize)]) -> Vec<u8> {
        let mut program = Vec::new();
        for v in [633u32, 0, 0, 1, 1, 1, 24] {
            program.extend_from_slice(&v.to_le_bytes());
        }
        program.extend_from_slice(&[7; 24]);
        program.extend_from_slice(context);
        program.extend_from_slice(&(musical.len() as u32).to_le_bytes());
        program.extend_from_slice(musical);
        let mut item = vec![0; 8];
        item.extend_from_slice(&1u32.to_le_bytes());
        item.extend_from_slice(b"hsin");
        item.resize(40, 0);
        let m = item.len();
        item.extend_from_slice(b"DSINm\0\0\0");
        item.resize(m + 112, 0);
        for v in [633u32, 0, program.len() as u32] {
            item.extend_from_slice(&v.to_le_bytes());
        }
        item.extend_from_slice(&program);
        let n = item.len() as u64;
        item[..8].copy_from_slice(&n.to_le_bytes());
        let mut payload = vec![3; 40];
        payload.extend_from_slice(b"BEER");
        for v in [14u32, 5, 7, 0x2ef, records as u32] {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        for r in 0..records as u32 {
            payload.extend_from_slice(&[0xde, 0xad, 0xbe, 0xef]);
            for v in [r * 100, 2, 3, 1] {
                payload.extend_from_slice(&v.to_le_bytes());
            }
        }
        payload.extend_from_slice(&(item.len() as u32).to_le_bytes());
        payload.extend_from_slice(&item);
        payload.extend_from_slice(b"TAIL");
        let mut out = vec![1];
        out.extend_from_slice(b"4RIN");
        out.extend_from_slice(&17u32.to_le_bytes());
        out.extend_from_slice(&[0, 1]);
        out.extend_from_slice(b"CSAR");
        out.extend_from_slice(&6u32.to_le_bytes());
        out.push(0);
        out.extend_from_slice(&0u32.to_le_bytes());
        for &(text, after) in header {
            out.extend_from_slice(&(text.len() as u32).to_le_bytes());
            out.extend_from_slice(text.as_bytes());
            out.extend(std::iter::repeat_n(0, after));
        }
        out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        out.extend_from_slice(&payload);
        out
    }

    #[test]
    fn a_snapshot_goes_where_reaktors_own_was() {
        let context = (0..220).map(|i| i as u8).collect::<Vec<_>>();
        let own = state(&context, b"OWN MUSICAL STATE");
        let frame = Frame::parse(&own).unwrap();
        assert_eq!(frame.context, Some(context), "the context between the map and the snapshot");
        assert_eq!(frame.tail, b"TAIL");
        // The bank and snapshot it last recalled are cleared, the ensemble's and each
        // instrument's; the rest of the prefix is kept.
        let beer = frame.prefix.windows(4).position(|w| w == b"BEER").unwrap();
        assert_eq!(&frame.prefix[..beer], &[3; 40]);
        assert_recalled_cleared(&frame, 2);
        // Put back, Reaktor's own snapshot gives the state as it was, bar those fields.
        let n = u32::from_le_bytes(own[frame.header.len() + 4 + frame.prefix.len()..][..4].try_into().unwrap()) as usize;
        let at = frame.header.len() + 8 + frame.prefix.len();
        let rebuilt = frame.with(&own[at..at + n]);
        assert_eq!(rebuilt.len(), own.len());
        assert_eq!(Frame::parse(&rebuilt).unwrap().tail, b"TAIL");
        // Another snapshot: the lengths follow it.
        let other = frame.with(b"x");
        assert_eq!(&other[frame.header.len()..][..4], &((frame.prefix.len() + 4 + 1 + 4) as u32).to_le_bytes());
    }

    /// `frame`'s `BEER` block, of `records` instruments: no bank or snapshot recalled, the
    /// rest as it was.
    fn assert_recalled_cleared(frame: &Frame, records: usize) {
        let u32_at = |at: usize| u32::from_le_bytes(frame.prefix[at..at + 4].try_into().unwrap());
        let beer = frame.prefix.windows(4).position(|w| w == b"BEER").unwrap();
        assert_eq!(frame.prefix.len(), beer + 24 + 20 * records, "the snapshot follows the block");
        assert_eq!([u32_at(beer + 4), u32_at(beer + 8), u32_at(beer + 12), u32_at(beer + 16)], [14, 0, 0, 0x2ef]);
        for r in 0..records {
            let at = beer + 24 + 20 * r;
            assert_eq!(&frame.prefix[at..at + 4], &[0xde, 0xad, 0xbe, 0xef]);
            assert_eq!([u32_at(at + 4), u32_at(at + 8), u32_at(at + 12), u32_at(at + 16)], [r as u32 * 100, 0, 0, 1], "record {r}");
        }
    }

    /// However many instruments the block has records for (Kontour 1, Aralsk-7 3,
    /// Kaleidon 11), every one's recall is cleared and the snapshot found after them.
    #[test]
    fn every_instruments_recall_is_cleared() {
        for records in [0, 1, 3, 11] {
            let frame = Frame::parse(&state_with(&[0; 220], b"M", records)).unwrap();
            assert_recalled_cleared(&frame, records);
            assert_eq!(frame.tail, b"TAIL");
        }
    }

    /// Reaktor saves an ensemble at its stored snapshot (Aralsk-7's) with an empty
    /// snapshot slot: that state is taken too, and a snapshot goes in the slot.
    #[test]
    fn an_empty_snapshot_slot_is_taken() {
        let frame = Frame::parse(&state(&[0; 220], b"M")).unwrap();
        let empty = Frame::parse(&frame.with(&[])).unwrap();
        assert_eq!((empty.tail.as_slice(), &empty.context), (&b"TAIL"[..], &None));
        assert_eq!(Frame::parse(&empty.with(b"x")).map(|_| ()), Err("Reaktor saved a state DECKARD doesn't know".into()), "not an item");
    }

    /// A user's own ensemble (Aralsk-7 saved to Reaktor's Ensembles folder) has no
    /// library name in the header: the header is found all the same.
    #[test]
    fn a_users_own_ensembles_header_has_no_library_name() {
        let own = state_in(&[0; 220], b"M", 2, &[("C:/Users/me/Ensembles/Any.ens", 0), ("", 0), ("C:/Users/me/Ensembles", 4)]);
        let frame = Frame::parse(&own).unwrap();
        assert_eq!(frame.tail, b"TAIL");
        assert_eq!(frame.header, own[..frame.header.len()]);
        let rebuilt = frame.with(&own[frame.header.len() + 8 + frame.prefix.len()..own.len() - 4]);
        assert_eq!(rebuilt.len(), own.len(), "put back where it was");
    }

    #[test]
    fn a_state_it_doesnt_know_is_refused() {
        let own = state(&[0; 220], b"M");
        for cut in [0, 1, 20, 60, own.len() - 10] {
            assert!(Frame::parse(&own[..cut]).is_err());
        }
        let mut no_beer = own.clone();
        let b = no_beer.windows(4).position(|w| w == b"BEER").unwrap();
        no_beer[b] = b'X';
        assert!(Frame::parse(&no_beer).is_err());
        let mut no_marker = own.clone();
        no_marker[b + 24] = 0;
        assert!(Frame::parse(&no_marker).is_err(), "a record without its marker");
    }

    /// An ensemble whose program isn't laid out as a single instrument's (Kontour's starts
    /// `[633][0][902]…`, Aralsk-7's has two instruments) still takes a whole snapshot (mode
    /// 0); only an instrument's (mode 5), which needs that layout, is refused.
    #[test]
    fn an_ensemble_laid_out_otherwise_takes_whole_snapshots() {
        let own = state(&[0; 220], b"M");
        let m = own.windows(8).position(|w| w == b"DSINm\0\0\0").unwrap();
        // Its settings block shorter, and an instrument map longer than the program: no
        // context to find.
        let mut kontour = state_with(&[0; 220], b"M", 1);
        let k = kontour.windows(8).position(|w| w == b"DSINm\0\0\0").unwrap();
        kontour[k + 124 + 24..k + 124 + 28].copy_from_slice(&u32::MAX.to_le_bytes());
        let frame = Frame::parse(&kontour).unwrap();
        assert_eq!(frame.context, None);
        assert_eq!(frame.tail, b"TAIL");
        assert_recalled_cleared(&frame, 1);
        assert_eq!(instrument_snapshot_as_ensemble(&own, None).unwrap(), own, "a whole snapshot goes in as it is");
        let mut instrument = own.clone();
        instrument[m + 116..m + 120].copy_from_slice(&5u32.to_le_bytes());
        assert!(instrument_snapshot_as_ensemble(&instrument, None).unwrap_err().contains("whole snapshots only"));
    }

    /// A user's moved ensemble found by name in a library and in the user's own folder is
    /// the user's copy; a library's found in two libraries is still ambiguous.
    #[test]
    fn a_moved_users_ensemble_is_the_users_copy() {
        let tmp = std::env::temp_dir().join(format!("deckard-reaktor-resolve-{}", std::process::id()));
        let tmp = &tmp;
        let home = tmp.as_path().join("home");
        let (library, own) = (tmp.as_path().join("Library"), home.join("Ensembles"));
        for dir in [&library, &own, &tmp.as_path().join("Other")] {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("Any.ens"), b"ens").unwrap();
        }
        let gone = home.join("Old/Any.ens").to_string_lossy().replace('\\', "/");
        let roots = [library.clone(), own.clone()];
        assert_eq!(resolve_from(&gone, &roots, Some(&home)).unwrap(), own.join("Any.ens"));
        assert!(resolve_from(&gone, &roots, None).unwrap_err().contains("ambiguous"), "no home: no telling");
        let elsewhere = tmp.as_path().join("Gone/Any.ens").to_string_lossy().replace('\\', "/");
        let libraries = [library, tmp.as_path().join("Other")];
        assert!(resolve_from(&elsewhere, &libraries, Some(&home)).unwrap_err().contains("ambiguous"));
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn missing_ensemble_is_an_error_instead_of_a_silent_instrument() {
        assert!(resolve("Missing.ens", &[]).unwrap_err().contains("not found"));
        assert!(reference(b"not a snapshot").is_err());
        assert!(decode_uri("bad%QZ.ens").is_err());
    }

    #[test]
    #[ignore = "local Reaktor presets and live Reaktor 6 VST3"]
    fn local_presets_keep_their_musical_snapshot_and_cera_pages() {
        let base = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Documents/Native Instruments/User Content");
        for rel in [
            "Prism/PLUCK-Cera.nrkt",
            "Monark/BASS-A Train.nrkt",
            "Kontour/SYNTH-Ground.nrkt",
            "Reaktor/SoundSchool Analog/SYNTH-Britz.nrkt",
        ] {
            let raw = std::fs::read(base.join(rel)).unwrap();
            let converted = instrument_snapshot_as_ensemble(&raw, Some(&[0; 220])).unwrap();
            let m = raw.windows(8).position(|w| w == b"DSINm\0\0\0").unwrap();
            let mode = u32::from_le_bytes(raw[m + 116..m + 120].try_into().unwrap());
            if mode == 0 {
                assert_eq!(converted, raw);
            } else {
                let count = u32::from_le_bytes(raw[m + 132..m + 136].try_into().unwrap()) as usize;
                let len = u32::from_le_bytes(raw[m + 120..m + 124].try_into().unwrap()) as usize;
                let snapshot = &raw[m + 124 + 16 + 8 * count..m + 124 + len];
                assert!(converted.windows(snapshot.len()).any(|w| w == snapshot));
            }
            let entry = crate::scan::Entry {
                kind: crate::scan::Kind::Vst3,
                vendor: "Native Instruments".into(),
                name: "Reaktor 6".into(),
                instrument: true,
                location: String::new(),
                cid: "4E5453565269723665616B746F722036".into(),
            };
            if rel.starts_with("Prism/") {
                let resolved = crate::nks::native_preset("nrkt", &raw, &[entry]).unwrap().unwrap();
                assert_eq!(resolved.name, "Prism");
                assert_eq!(resolved.pages.len(), 19);
                assert_eq!(resolved.pages[0][0].name, "Cabinet");
            } else if rel.starts_with("Kontour/") {
                // Kontour's own state is laid out unlike Monark's and Prism's (a shorter
                // settings block, a program that isn't one instrument's).
                let resolved = crate::nks::native_preset("nrkt", &raw, &[entry]).unwrap().unwrap();
                assert_eq!(resolved.name, "Kontour");
            }
            for len in 0..raw.len() {
                let _ = instrument_snapshot_as_ensemble(&raw[..len], Some(&[0; 220]));
            }
        }
    }

    /// Every `.nrkt` in the user's content folder, and some of Form's: loaded into
    /// Reaktor 6 with its ensemble, Reaktor keeps the snapshot given rather than
    /// recalling its own (the snapshot in the state it saves isn't the ensemble's
    /// default, and two snapshots of an ensemble give two states).
    #[test]
    #[ignore = "local Reaktor snapshots and live Reaktor 6 VST3"]
    fn every_local_snapshot_reaches_reaktor() {
        fn nrkts(dir: &Path, out: &mut Vec<PathBuf>, cap: usize) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            let mut paths: Vec<_> = rd.flatten().map(|e| e.path()).collect();
            paths.sort();
            for p in paths {
                if out.len() >= cap {
                    return;
                }
                if p.is_dir() {
                    nrkts(&p, out, cap);
                } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("nrkt")) {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        let user = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Documents/Native Instruments/User Content");
        nrkts(&user, &mut files, usize::MAX);
        let cap = files.len() + 3;
        nrkts(Path::new("C:/Users/Public/Documents/Form/Presets"), &mut files, cap);
        let reaktor = crate::scan::Entry {
            kind: crate::scan::Kind::Vst3,
            vendor: "Native Instruments".into(),
            name: "Reaktor 6".into(),
            instrument: true,
            location: String::new(),
            cid: "5653544E6952367265616B746F722036".into(),
        };
        let installed = std::slice::from_ref(&reaktor);
        // The snapshot in the state Reaktor saves with `chunk` loaded.
        let saved_snapshot = |chunk: &[u8], id: &str| {
            let mut host = crate::Host::default();
            let plugin = host.instance(crate::Slot::Sound { group: 0, sound: 0 }, id, "Reaktor 6", chunk, 48_000.0).unwrap();
            let state = plugin.park(crate::Why::Test).state().component;
            let frame = Frame::parse(&state).unwrap();
            state[frame.header.len() + 8 + frame.prefix.len()..state.len() - frame.tail.len()].to_vec()
        };
        let mut by_ensemble: std::collections::BTreeMap<PathBuf, Vec<PathBuf>> = Default::default();
        for f in files {
            match reference(&std::fs::read(&f).unwrap()).and_then(|r| resolve(&r, &content_roots())) {
                Ok(ens) => by_ensemble.entry(ens).or_default().push(f),
                Err(e) => eprintln!("{}: {e}", f.display()),
            }
        }
        let mut failed = Vec::new();
        for (ens, snaps) in &by_ensemble {
            let default = crate::nks::native_preset_file(ens, None, false, installed).unwrap().unwrap();
            let default = saved_snapshot(&default.chunk, &default.id);
            let mut seen: Vec<(Vec<u8>, Vec<u8>, &PathBuf)> = Vec::new();
            for f in snaps {
                let raw = std::fs::read(f).unwrap();
                let resolved = match crate::nks::native_preset_file(f, None, false, installed).unwrap() {
                    Ok(r) => r,
                    Err(e) => {
                        failed.push(format!("{}: {e}", f.display()));
                        continue;
                    }
                };
                let saved = saved_snapshot(&resolved.chunk, &resolved.id);
                eprintln!("{} -> {}: {} bytes", f.display(), resolved.name, saved.len());
                if saved.is_empty() && !default.is_empty() {
                    // (Reaktor itself drops a snapshot made with another version of its
                    // ensemble, as a user's of the factory Aralsk-7 before its update.)
                    eprintln!("WARNING {}: Reaktor dropped the snapshot", f.display());
                } else if saved == default {
                    failed.push(format!("{}: Reaktor kept the ensemble's own snapshot", f.display()));
                }
                if let Some((_, _, other)) = seen.iter().find(|(r, s, _)| *s == saved && *r != raw) {
                    failed.push(format!("{} and {}: the same state", f.display(), other.display()));
                }
                seen.push((raw, saved, f));
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
    }

    /// Monark snapshots (`.nrkt`) load into Reaktor 6 with their ensemble: named "Monark",
    /// and Reaktor, given the state, has the snapshot (its name, which Monark's default
    /// snapshot doesn't have) and not its default. (Reaktor saves a snapshot it was given
    /// longer than it came, so its bytes aren't compared.)
    #[test]
    #[ignore = "local Monark snapshots and live Reaktor 6 VST3"]
    fn nrkt_snapshots_load_into_their_ensemble() {
        let dir = PathBuf::from(std::env::var_os("USERPROFILE").unwrap()).join("Documents/Native Instruments/User Content/Monark");
        let monark = Path::new("C:/Users/Public/Documents/Monark/Monark.ens");
        let reaktor = crate::scan::Entry {
            kind: crate::scan::Kind::Vst3,
            vendor: "Native Instruments".into(),
            name: "Reaktor 6".into(),
            instrument: true,
            location: String::new(),
            cid: "5653544E6952367265616B746F722036".into(),
        };
        let installed = std::slice::from_ref(&reaktor);
        let snapshots = [("BASS-A Train.nrkt", "A Train"), ("PULSE-16.nrkt", "Lil French")];
        if !monark.is_file() || snapshots.iter().any(|(file, _)| !dir.join(file).is_file()) {
            return;
        }
        let saved_state = |chunk: &[u8], id: &str| {
            let mut host = crate::Host::default();
            let plugin = host.instance(crate::Slot::Sound { group: 0, sound: 0 }, id, "Reaktor 6", chunk, 48_000.0).unwrap();
            plugin.park(crate::Why::Test).state().component
        };
        let default = crate::nks::native_preset_file(monark, None, false, installed).unwrap().unwrap();
        let default = saved_state(&default.chunk, &default.id);
        let mut states = Vec::new();
        for (file, title) in snapshots {
            let resolved = crate::nks::native_preset_file(&dir.join(file), None, false, installed).unwrap().unwrap();
            assert_eq!(resolved.name, "Monark");
            let saved = saved_state(&resolved.chunk, &resolved.id);
            assert!(saved.windows(title.len()).any(|w| w == title.as_bytes()), "{file}: Reaktor has the snapshot {title:?}");
            assert!(!default.windows(title.len()).any(|w| w == title.as_bytes()), "not Monark's default");
            assert_ne!(saved, default);
            states.push(saved);
        }
        assert_ne!(states[0], states[1]);
    }
}
