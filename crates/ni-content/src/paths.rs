use std::path::{Path, PathBuf};
/// HFS paths retain their volume. The startup volume maps to `/`, also when it was renamed
/// since: no volume has the saved name, and the path is there on the startup disk.
pub fn hfs_to_posix(value: &str) -> PathBuf {
    hfs_to_posix_in(value, Path::new("/Volumes"), Path::new("/"))
}

fn hfs_to_posix_in(value: &str, volumes: &Path, startup: &Path) -> PathBuf {
    if value.starts_with('/') {
        return PathBuf::from(value);
    }
    let Some((volume, tail)) = value.split_once(':') else { return PathBuf::from(value) };
    let tail = tail.trim_matches(':').replace(':', "/");
    let named = volumes.join(volume);
    let on_startup = match named.canonicalize() {
        Ok(real) => real == startup,
        Err(_) => startup.join(&tail).exists(),
    };
    if on_startup { startup.join(tail) } else { named.join(tail) }
}
pub fn wine_to_host(prefix: &Path, value: &str) -> Result<PathBuf, String> {
    let value = value.replace('\\', "/");
    let bytes = value.as_bytes();
    if bytes.len() < 3 || bytes[1] != b':' || bytes[2] != b'/' || !bytes[0].is_ascii_alphabetic() {
        return Err(format!("unsupported Wine path: {value}"));
    }
    let drive = prefix.join("dosdevices").join(format!("{}:", (bytes[0] as char).to_ascii_lowercase()));
    let mut path = drive.canonicalize().map_err(|e| format!("{}: {e}", drive.display()))?;
    for part in value[3..].split('/').filter(|p| !p.is_empty() && *p != ".") {
        if part == ".." {
            return Err("parent traversal in registered Wine path".into());
        }
        let exact = path.join(part);
        if exact.exists() {
            path = exact;
            continue;
        }
        match std::fs::read_dir(&path) {
            Ok(entries) => {
                let mut found = None;
                let mut count = 0;
                for e in entries {
                    count += 1;
                    if count > 100_000 {
                        return Err(format!("case lookup limit at {}", path.display()));
                    }
                    let e = e.map_err(|e| e.to_string())?;
                    if e.file_name().to_string_lossy().to_lowercase() == part.to_lowercase() {
                        if found.is_some() {
                            return Err(format!("ambiguous case match for {part} in {}", path.display()));
                        }
                        found = Some(e.path());
                    }
                }
                path = found.unwrap_or(exact);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => path = exact,
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(path)
}

#[cfg(test)]
#[path = "paths_tests.rs"]
mod paths_tests;
