//! Reaktor's NISound v1 ensemble tree. Seek over the opaque ensemble program
//! and parse only snapshot headers and their SoundInfo2 descriptions.
use super::{ContentKind, ContentMetadata};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReaktorSnapshotRef {
    pub offset: u64,
    pub size: u64,
    pub bank: u32,
    pub program: u32,
    /// Reaktor's LOAD_BY_PATH trailer, in its native byte order.
    pub selector: [u8; 16],
}

impl ReaktorSnapshotRef {
    /// Revalidate the source-relative span if the file changed since the scan.
    pub fn validate(&self, path: &Path) -> Result<(), String> {
        let mut file = File::open(path).map_err(|e| e.to_string())?;
        let limit = file.metadata().map_err(|e| e.to_string())?.len();
        let header = header(&mut file, self.offset, limit)?;
        if header.ty != *b"DSINe\0\0\0" || header.size != self.size || self.selector == [0; 16] || header.selector != self.selector {
            return Err("Reaktor snapshot changed since indexing".into());
        }
        Ok(())
    }

    pub fn uuid(&self) -> String {
        let mut s = String::with_capacity(36);
        for (i, byte) in self.selector.iter().enumerate() {
            if [4, 6, 8, 10].contains(&i) {
                s.push('-');
            }
            use std::fmt::Write;
            write!(s, "{:02x}", byte.rotate_left(4)).unwrap();
        }
        s
    }
}

pub struct ReaktorSnapshot {
    pub metadata: ContentMetadata,
    pub reference: ReaktorSnapshotRef,
}

const TREE: [[u8; 8]; 8] = [
    *b"DSINv\0\0\0",
    *b"RTKR\x05\0\0\0",
    *b"RTKR\x04\0\0\0",
    *b"RTKR\x01\0\0\0",
    *b"RTKR\x02\0\0\0",
    *b"DSINg\0\0\0",
    *b"DSINe\0\0\0",
    *b"DSINl\0\0\0",
];

struct Header {
    ty: [u8; 8],
    selector: [u8; 16],
    size: u64,
    list: u64,
}

fn read_at<const N: usize>(r: &mut (impl Read + Seek), at: u64) -> Result<[u8; N], String> {
    let mut b = [0; N];
    r.seek(SeekFrom::Start(at)).and_then(|_| r.read_exact(&mut b)).map_err(|e| e.to_string())?;
    Ok(b)
}

fn header(r: &mut (impl Read + Seek), at: u64, limit: u64) -> Result<Header, String> {
    let h = read_at::<60>(r, at)?;
    let size = u64::from_le_bytes(h[..8].try_into().unwrap());
    let frame = u64::from_le_bytes(h[40..48].try_into().unwrap());
    if h[8..24] != *b"\x01\0\0\0hsin\x01\0\0\0\0\0\0\0"
        || h[56..] != 1u32.to_le_bytes()
        || size < 68
        || size > limit.saturating_sub(at)
        || !(20..=size - 48).contains(&frame)
    {
        return Err("invalid Reaktor NISound v1 item".into());
    }
    Ok(Header { ty: h[48..56].try_into().unwrap(), selector: h[24..40].try_into().unwrap(), size, list: at + 40 + frame })
}

#[derive(Debug)]
pub enum ReaktorEnsembleError {
    NoSupportedSnapshotBank,
    Other(String),
}

impl std::fmt::Display for ReaktorEnsembleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoSupportedSnapshotBank => f.write_str("ensemble has no supported snapshot bank"),
            Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for ReaktorEnsembleError {}

pub fn read_reaktor_ensemble(path: &Path) -> Result<Vec<ReaktorSnapshot>, String> {
    inspect_reaktor_ensemble(path).map_err(|error| error.to_string())
}

/// Distinguish an inspected ensemble without a snapshot bank from other errors.
pub fn inspect_reaktor_ensemble(path: &Path) -> Result<Vec<ReaktorSnapshot>, ReaktorEnsembleError> {
    let io_error = |error: std::io::Error| ReaktorEnsembleError::Other(error.to_string());
    let file = File::open(path).map_err(io_error)?;
    let len = file.metadata().map_err(io_error)?.len();
    let mut r = BufReader::new(file);
    let root = header(&mut r, 0, len).map_err(ReaktorEnsembleError::Other)?;
    if root.ty != TREE[0] || root.size != len {
        return Err(ReaktorEnsembleError::Other("unsupported Reaktor ensemble container".into()));
    }
    let mut walk = Walk { rows: Vec::new(), selectors: HashSet::new(), remaining_nodes: 100_000, description_bytes: 0 };
    let ensemble_id = root.selector;
    walk.walk(&mut r, 0, root, 0, (0, 0), None).map_err(ReaktorEnsembleError::Other)?;
    if walk.selectors.is_empty() {
        return Err(ReaktorEnsembleError::NoSupportedSnapshotBank);
    }
    fill_missing_products(&mut walk.rows, ensemble_id);
    Ok(walk.rows)
}

/// Prefer explicit metadata. For an incomplete description, use a unanimous
/// Product in the same ensemble or a verified factory container identity.
fn fill_missing_products(rows: &mut [ReaktorSnapshot], ensemble_id: [u8; 16]) {
    if rows.iter().all(|row| row.metadata.bank.first().is_some_and(|p| !p.trim().is_empty())) {
        return;
    }
    let mut products = rows.iter().filter_map(|row| row.metadata.bank.first()).map(|s| s.trim()).filter(|s| !s.is_empty());
    let sibling = products.next().filter(|first| products.all(|p| p.eq_ignore_ascii_case(first))).map(str::to_owned);
    let known = match u128::from_be_bytes(ensemble_id) {
        0x07343f40_bad6_4e3e_beec_ac742442c4e3 => Some(("Prism", Some("Factory Library"))),
        0x894ec885_a7a0_45b2_8735_9cb2825eaf3a => Some(("Prism", None)),
        0xa6fe86b4_89e1_4e88_8834_144289ef9111 => Some(("Spark", None)),
        0x49357747_7343_6d44_9ac8_82419fd6dfc0 => Some(("Reaktor", Some("Carbon 2"))),
        0xa36255c6_cf84_9141_aeb8_e67c042675f7 => Some(("Reaktor", Some("Newscool"))),
        0x27c609e3_d5d3_0e4d_ba57_753e8cf3f1e3 => Some(("Reaktor", Some("Lazerbass"))),
        0x1c664277_5b3a_354e_b23e_349cb445890c => Some(("Reaktor", Some("Space Drone"))),
        _ => None,
    };
    let Some(product) = sibling.as_deref().or(known.map(|(product, _)| product)) else { return };
    for row in rows {
        let bank = &mut row.metadata.bank;
        if bank.first().is_some_and(|p| !p.trim().is_empty()) {
            continue;
        }
        bank.resize_with(bank.len().max(1), String::new);
        bank[0] = product.into();
        if let Some((owner, Some(name))) = known
            && owner.eq_ignore_ascii_case(product)
            && bank.get(1).is_none_or(|b| b.trim().is_empty())
        {
            bank.resize_with(bank.len().max(2), String::new);
            bank[1] = name.into();
        }
    }
}

struct Walk {
    rows: Vec<ReaktorSnapshot>,
    selectors: HashSet<[u8; 16]>,
    remaining_nodes: u32,
    description_bytes: usize,
}

impl Walk {
    fn walk(
        &mut self,
        r: &mut (impl Read + Seek),
        start: u64,
        h: Header,
        depth: usize,
        location: (u32, u32),
        snapshot: Option<&ReaktorSnapshotRef>,
    ) -> Result<(), String> {
        let own = ReaktorSnapshotRef { selector: h.selector, size: h.size, offset: start, bank: location.0, program: location.1 };
        let snap = if h.ty == TREE[6] {
            if h.selector == [0; 16] || !self.selectors.insert(h.selector) {
                return Err("invalid or duplicate Reaktor snapshot selector".into());
            }
            Some(&own)
        } else {
            snapshot
        };
        if depth == TREE.len() - 1 {
            let size = usize::try_from(h.size).ok().filter(|n| *n <= super::BLOCK).ok_or("Reaktor description size limit")?;
            self.description_bytes += size;
            if self.description_bytes > super::TOTAL {
                return Err("Reaktor descriptions exceed size limit".into());
            }
            let mut raw = vec![0; size];
            r.seek(SeekFrom::Start(start)).and_then(|_| r.read_exact(&mut raw)).map_err(|e| e.to_string())?;
            let item = mxprj::container::Item::parse(&raw).map_err(|e| e.to_string())?;
            let data = item.frames[0].data.strip_prefix(&1u32.to_le_bytes()).ok_or("unsupported Reaktor description version")?;
            let info = mxprj::sound_info::SoundInfo::parse(data).map_err(|e| e.to_string())?;
            if info.prop("\\@visib") == Some("0") {
                let kind = match info.prop("\\@devicetypeflags") {
                    Some("1") => ContentKind::Instrument,
                    Some("2") => ContentKind::Effect,
                    _ => return Ok(()),
                };
                let reference = snap.ok_or("Reaktor description outside snapshot")?.clone();
                let mut metadata = super::nisound_metadata(info, true);
                let name = metadata.name.as_deref().unwrap_or("").trim();
                metadata.name = Some(if name.is_empty() {
                    format!("Snapshot {}.{}", reference.bank + 1, reference.program + 1)
                } else {
                    name.to_owned()
                });
                metadata.uuid = Some(reference.uuid());
                metadata.kind = Some(kind);
                metadata.normalize_preset_tags(kind);
                self.rows.push(ReaktorSnapshot { metadata, reference });
            }
            return Ok(());
        }
        let list = read_at::<8>(r, h.list)?;
        if list[..4] != 1u32.to_le_bytes() {
            return Err("unsupported Reaktor child list version".into());
        }
        let count = u32::from_le_bytes(list[4..].try_into().unwrap());
        self.remaining_nodes = self.remaining_nodes.checked_sub(count).ok_or("Reaktor item count limit")?;
        let end = start + h.size;
        let mut at = h.list + 8;
        let mut children = 0;
        for _ in 0..count {
            if end - at < 80 {
                return Err("truncated Reaktor child list".into());
            }
            let tag = read_at::<12>(r, at)?;
            at += 12;
            let child = header(r, at, end)?;
            if tag[4..] != child.ty {
                return Err("mismatched Reaktor child type".into());
            }
            let size = child.size;
            if h.ty == TREE[2] && child.ty == *b"RTKR\x03\0\0\0" {
                // Some ensembles wrap the bank list in one extra RTKR/3 frame.
                // Bank and program positions still come from the nested list.
                self.walk(r, at, child, depth, location, snap)?;
            } else if child.ty == TREE[depth + 1] {
                children += 1;
                // RTKR v1 uses tags 100 + position for both bank and program entries.
                let position = || u32::from_le_bytes(tag[..4].try_into().unwrap()).checked_sub(100).ok_or("invalid Reaktor program index");
                let location = match depth + 1 {
                    4 => (position()?, 0),
                    6 => (location.0, position()?),
                    _ => location,
                };
                self.walk(r, at, child, depth + 1, location, snap)?;
            }
            at += size;
        }
        if at != end || (h.ty == TREE[6] && children != 1) {
            return Err("invalid Reaktor snapshot child list".into());
        }
        Ok(())
    }
}

/// Identify the exact program a live Reaktor instance serialized in its host snapshot.
pub fn reaktor_saved_selector(raw: &[u8]) -> Result<[u8; 16], String> {
    let root = mxprj::container::Item::parse(raw).map_err(|e| e.to_string())?;
    let mut programs = root.children.iter().filter(|c| c.domain == *b"NISD" && c.item_id == 101 && c.item.type_id() == 101);
    let program = programs.next().ok_or("Reaktor did not save its selected program")?;
    if root.type_id() != 118 || programs.next().is_some() {
        return Err("ambiguous Reaktor program state".into());
    }
    Ok(program.item.uuid)
}
