use super::url_escape_path;

#[test]
fn url_escape_path_keeps_normal_path_chars() {
    assert_eq!(url_escape_path("/tmp/Samples/Dragged/Tone 01.wav"), "/tmp/Samples/Dragged/Tone%2001.wav");
}

#[test]
fn url_escape_path_preserves_safe_symbols() {
    assert_eq!(url_escape_path("/a-b_c.~:d/e"), "/a-b_c.~:d/e");
}
