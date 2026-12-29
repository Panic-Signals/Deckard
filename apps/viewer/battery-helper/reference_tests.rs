use super::*;

fn header() -> [u8; HEADER_LEN] {
    let mut header = [0; HEADER_LEN];
    for (offset, marker) in MARKERS {
        header[offset..offset + marker.len()].copy_from_slice(marker);
    }
    header[234..250].copy_from_slice(b"0123456789abcdef");
    header
}

#[test]
fn encodes_absolute_utf8_path_and_raw_id() {
    let path = "Z:\\Kits\\Café.nbkt".as_bytes();
    let mut bytes = [0; 128];
    let len = encode(&header(), path, &mut bytes).unwrap();
    assert_eq!(&bytes[..16], &[1, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, path.len() as u8, 0, 0, 0]);
    assert_eq!(&bytes[16..16 + path.len()], path);
    assert_eq!(&bytes[len - 16..len], b"0123456789abcdef");
}

#[test]
fn rejects_short_headers_missing_markers_and_bad_paths() {
    let mut bytes = [0; 128];
    assert!(encode(&header()[..265], b"/Kit.nbkt", &mut bytes).is_none());
    for (offset, _) in MARKERS {
        let mut invalid = header();
        invalid[offset] = 0;
        assert!(encode(&invalid, b"/Kit.nbkt", &mut bytes).is_none());
    }
    assert!(encode(&header(), b"relative.nbkt", &mut bytes).is_none());
    assert!(encode(&header(), b"Z:\\broken\x00.nbkt", &mut bytes).is_none());
    assert!(encode(&header(), b"Z:\\broken\xff.nbkt", &mut bytes).is_none());
    assert!(encode(&header(), b"/Kit.nbkt", &mut bytes[..32]).is_none());
    assert!(encode(&header(), b"/Kit.nbkt", &mut bytes).is_some());
}

#[test]
fn requires_handled_and_explicit_success() {
    assert!(!accepted(0, 1));
    assert!(!accepted(1, 2));
    assert!(!accepted(1, 0));
    assert!(accepted(1, 1));
}
