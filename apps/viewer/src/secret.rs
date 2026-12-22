//! A password the Maschine+ keeps for itself, in a file only DECKARD's user (and root) reads.
//! Not encrypted: it has to be read again without anyone typing a key, which would have to
//! be kept beside it.

use std::path::Path;

/// Whether `password` can be one: 8 to 64 characters on one line, as the controller types.
pub(crate) fn good(password: &str) -> bool {
    (8..=64).contains(&password.chars().count()) && !password.chars().any(char::is_control)
}

/// What's wrong with one that isn't [`good`].
pub(crate) const RULE: &str = "The password needs 8 to 64 characters";

/// The password kept in `file`; empty: none.
pub(crate) fn read(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_default().trim_end_matches(['\r', '\n']).to_string()
}

/// Keep `text` in `file`: written beside, then put in place, so switching off in between
/// doesn't lose the one there was.
pub(crate) fn write(file: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let part = file.with_extension("part");
    let _ = std::fs::remove_file(&part);
    let mut new = std::fs::OpenOptions::new();
    new.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut new, 0o600);
    let mut f = new.open(&part)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&part, file)
}

/// Whether two secrets are the same, in a time that doesn't tell how much of them is.
pub(crate) fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}
