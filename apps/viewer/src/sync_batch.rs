//! Many small files sent to the Maschine+ in one request, written with one flush of its
//! drives: a file at a time, each a request and a flush, a folder of a thousand 1 KB
//! waveforms took minutes.
//!
//!   POST /_deckard/batch   the body, entries one after another, each:
//!                            the path's length (4 bytes, big-endian), the path (on the
//!                            card, %-encoded as a URL's, as in `files/<path>`), its modified
//!                            time (8 bytes, seconds) and size (8 bytes), and its bytes
//!                          the reply: `{failed: [[entry, why]]}`, the entries not written
//!
//! Each is written beside its file (`.part`); once all are, the drives are flushed and then
//! they're put in place, so a power cut leaves none half written. A body cut short leaves
//! none of them (400).

use crate::file_server::Roots;
use std::fs::File;
use std::io::{self, BufRead, Read, Write};
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

/// A path longer than this isn't one.
const PATH_MAX: usize = 4096;

/// One entry of a batch.
pub(crate) fn entry(path: &str, modified: u64, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(20 + path.len() + bytes.len());
    out.extend((path.len() as u32).to_be_bytes());
    out.extend(path.as_bytes());
    out.extend(modified.to_be_bytes());
    out.extend((bytes.len() as u64).to_be_bytes());
    out.extend(bytes);
    out
}

/// The batch `length` bytes long in `body`, written under `root`: the entries that weren't,
/// and why.
pub(crate) fn receive(root: &Roots, body: &mut impl BufRead, length: u64) -> io::Result<Vec<(usize, String)>> {
    let mut body = body.take(length);
    let mut failed = Vec::new();
    // (Written beside: the part, the file, its entry.)
    let mut written: Vec<(PathBuf, PathBuf, usize)> = Vec::new();
    let read = (|| {
        for i in 0.. {
            if body.fill_buf()?.is_empty() {
                return Ok(());
            }
            let mut n = [0; 4];
            body.read_exact(&mut n)?;
            let n = u32::from_be_bytes(n) as usize;
            if n > PATH_MAX {
                return Err(io::Error::new(io::ErrorKind::InvalidData, "not a path"));
            }
            let mut path = vec![0; n];
            body.read_exact(&mut path)?;
            let mut nums = [0; 16];
            body.read_exact(&mut nums)?;
            let modified = u64::from_be_bytes(nums[..8].try_into().unwrap_or_default());
            let size = u64::from_be_bytes(nums[8..].try_into().unwrap_or_default());
            let path = String::from_utf8_lossy(&path);
            let file = root.resolve(&format!("/{}", path.trim_start_matches('/'))).filter(|p| !root.is_root(p) && !path.ends_with('/'));
            let Some(file) = file else {
                let _ = copy(&mut body, size, None)?;
                failed.push((i, "not a file on the card".to_string()));
                continue;
            };
            let mut part = file.as_os_str().to_owned();
            part.push(".part");
            let part = PathBuf::from(part);
            let made = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| File::create(&part));
            let wrote = match made {
                Ok(mut f) => match copy(&mut body, size, Some(&mut f)) {
                    Ok(wrote) => wrote.and_then(|()| f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(modified))),
                    Err(e) => {
                        drop(f);
                        let _ = std::fs::remove_file(&part);
                        return Err(e);
                    }
                },
                Err(e) => copy(&mut body, size, None).map(|_| Err(e))?,
            };
            match wrote {
                Ok(()) => written.push((part, file, i)),
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    failed.push((i, e.to_string()));
                }
            }
        }
        Ok(())
    })();
    if let Err(e) = read {
        for (part, ..) in &written {
            let _ = std::fs::remove_file(part);
        }
        return Err(e);
    }
    flush(written.iter().map(|(part, ..)| part.as_path()));
    for (part, file, i) in written {
        if let Err(e) = std::fs::rename(&part, &file) {
            let _ = std::fs::remove_file(&part);
            failed.push((i, e.to_string()));
        }
    }
    failed.sort();
    Ok(failed)
}

/// `size` bytes of `from` into `to` (none: read past): what writing them did. An error
/// reading is the batch's.
fn copy(from: &mut impl Read, size: u64, mut to: Option<&mut File>) -> io::Result<io::Result<()>> {
    let mut buf = vec![0; 64 << 10];
    let (mut left, mut wrote) = (size, Ok(()));
    while left > 0 {
        let k = from.read(&mut buf[..left.min(64 << 10) as usize])?;
        if k == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the batch ended early"));
        }
        if wrote.is_ok()
            && let Some(f) = to.as_deref_mut()
        {
            wrote = f.write_all(&buf[..k]);
        }
        left -= k as u64;
    }
    Ok(wrote)
}

/// The files `written`, on the drives: at once, rather than waiting for the drive after
/// each.
pub(crate) fn flush<'a>(written: impl IntoIterator<Item = &'a std::path::Path>) {
    #[cfg(target_os = "linux")]
    {
        let _ = written.into_iter();
        // SAFETY: sync(2) takes nothing and can't fail.
        unsafe { libc::sync() };
    }
    // (Each to the drive, then the drive's own cache emptied once: emptying it after each,
    // as `sync_all` does here, is what's slow.)
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let mut last = None;
        for part in written {
            if let Ok(f) = File::open(part) {
                // SAFETY: an open file's descriptor.
                unsafe { libc::fsync(f.as_raw_fd()) };
                last = Some(f);
            }
        }
        if let Some(f) = last {
            // SAFETY: an open file's descriptor.
            unsafe { libc::fcntl(f.as_raw_fd(), libc::F_FULLFSYNC) };
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    for part in written {
        let _ = std::fs::OpenOptions::new().write(true).open(part).and_then(|f| f.sync_all());
    }
}
