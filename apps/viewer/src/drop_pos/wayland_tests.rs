use super::*;

#[test]
fn only_local_files_in_uri_order() {
    let drag = b"# files\r\nfile:///tmp/Big%20Beat.WAV\r\nhttps://localhost/test.wav\r\nfile://remote/tmp/no\r\nfile:///tmp/a%23b.mp3\r\n";
    assert_eq!(paths(drag), [PathBuf::from("/tmp/Big Beat.WAV"), PathBuf::from("/tmp/a#b.mp3")]);
}
