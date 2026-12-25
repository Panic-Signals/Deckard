use super::file_uri;
use std::path::Path;

#[test]
fn a_snapshot_path_is_sent_as_one_escaped_file_uri() {
    let path = Path::new("/Library/Rêve #2/100%\nPiano.nksn");
    assert_eq!(file_uri(path), "file:///Library/R%C3%AAve%20%232/100%25%0APiano.nksn\r\n");
}
