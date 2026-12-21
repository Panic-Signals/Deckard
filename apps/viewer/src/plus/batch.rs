//! Files of up to a few MB sent to a Maschine+ many at a time (`POST /_deckard/batch`,
//! src/sync_batch.rs): one request and one flush of its drives for a folder of small
//! samples, not one each.

use super::card::{Tally, Wifi, encode, failed};
use std::path::PathBuf;
use std::sync::atomic::Ordering;

/// A file to send: from here, to the card's `path`, modified at `modified`.
#[derive(Clone, Debug)]
pub(crate) struct Outgoing {
    pub from: PathBuf,
    pub path: String,
    pub modified: u64,
    pub size: u64,
}

/// Smaller than this goes in a batch (sent alone, the network waits on the Maschine+'s
/// stick saving each file before the next comes).
const SMALL: u64 = 16 << 20;
/// A batch holds this many files at most, and about this many bytes.
const MOST_FILES: usize = 256;
const MOST_BYTES: u64 = 64 << 20;

/// `files` as they're sent: small ones together, each large one alone.
pub(crate) fn groups(files: Vec<Outgoing>) -> Vec<Vec<Outgoing>> {
    let (mut out, mut batch, mut bytes) = (Vec::new(), Vec::new(), 0);
    for f in files {
        if f.size >= SMALL {
            out.push(vec![f]);
            continue;
        }
        if batch.len() == MOST_FILES || bytes + f.size > MOST_BYTES {
            out.push(std::mem::take(&mut batch));
            bytes = 0;
        }
        bytes += f.size;
        batch.push(f);
    }
    if !batch.is_empty() {
        out.push(batch);
    }
    out
}

impl Wifi {
    /// `files` in one request: for each, whether it was written. An older DECKARD on the
    /// Maschine+ takes them one at a time.
    pub(super) fn batch(&self, files: &[Outgoing], t: &Tally) -> Vec<Result<(), String>> {
        let mut results: Vec<Result<(), String>> = vec![Ok(()); files.len()];
        let (mut body, mut sent) = (Vec::new(), Vec::new());
        for (i, o) in files.iter().enumerate() {
            match std::fs::read(&o.from) {
                Ok(bytes) => {
                    body.extend(crate::sync_batch::entry(&encode(o.path.trim_start_matches('/')), o.modified, &bytes));
                    sent.push((i, bytes.len() as u64));
                }
                Err(e) => results[i] = Err(format!("{}: {e}", o.from.display())),
            }
        }
        if sent.is_empty() {
            return results;
        }
        if t.cancel.load(Ordering::Relaxed) {
            for (i, _) in &sent {
                results[*i] = Err("cancelled".into());
            }
            return results;
        }
        let answer = self
            .agent
            .post(format!("http://{}/_deckard/batch", self.address))
            .header("Authorization", format!("Bearer {}", self.token))
            .send(&body[..]);
        let reply = match answer {
            Ok(mut res) => res.body_mut().read_to_string().map_err(failed),
            Err(ureq::Error::StatusCode(404)) => {
                for (i, _) in sent {
                    let o = &files[i];
                    results[i] = self.send_one(&o.from, &o.path, o.modified, t);
                }
                return results;
            }
            Err(e) => Err(failed(e)),
        };
        let refused: Vec<(usize, String)> =
            match reply.and_then(|r| serde_json::from_str::<serde_json::Value>(&r).map_err(|e| e.to_string())) {
                Ok(v) => v["failed"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|f| Some((f[0].as_u64()? as usize, f[1].as_str().unwrap_or("not written").to_string())))
                    .collect(),
                Err(e) => {
                    for (i, _) in &sent {
                        results[*i] = Err(e.clone());
                    }
                    return results;
                }
            };
        for (n, (i, size)) in sent.into_iter().enumerate() {
            match refused.iter().find(|(r, _)| *r == n) {
                Some((_, why)) => results[i] = Err(format!("{}: {why}", files[i].path)),
                None => {
                    t.bytes.fetch_add(size, Ordering::Relaxed);
                }
            }
        }
        results
    }
}
