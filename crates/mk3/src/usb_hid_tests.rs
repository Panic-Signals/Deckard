use super::*;

#[test]
fn the_standalone_command_is_f4_01_40_02_padded() {
    let r = standalone_report();
    assert_eq!(&r[..4], &[0xF4, 0x01, 0x40, 0x02]);
    assert!(r[4..].iter().all(|&b| b == 0));
}

#[test]
fn feature_reports_are_hid_class_requests_on_interface_5() {
    let g = get_feature_setup(0xd0);
    assert_eq!((g.request_type, g.request, g.value, g.index), (0xA1, 0x01, 0x03d0, 5));
    let s = set_feature_setup(0xf8);
    assert_eq!((s.request_type, s.request, s.value, s.index), (0x21, 0x09, 0x03f8, 5));
}
