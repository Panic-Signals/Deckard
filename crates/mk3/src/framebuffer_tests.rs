use super::*;

fn dual() -> Vec<(PathBuf, String)> {
    vec![("/dev/fb0".into(), "ni_mh1071_dsp_l".into()), ("/dev/fb1".into(), "ni_mh1071_dsp_r".into())]
}

#[test]
fn dual_layout_is_found_by_driver_names() {
    assert!(matches!(find_layout(&dual()), Some(Layout::Dual { .. })));
}

#[test]
fn single_layout_offsets_the_right_half() {
    let l = find_layout(&[("/dev/fb0".into(), "ni_mh1071_displ".into())]).unwrap();
    assert_eq!(offset(&l, 1, 0, 0), (0, 480 * 4));
    assert_eq!(offset(&l, 1, 2, 3), (0, (3 * 960 + 480 + 2) * 4));
}

#[test]
fn dual_layout_writes_each_display_to_its_own_file() {
    let l = find_layout(&dual()).unwrap();
    assert_eq!(offset(&l, 1, 2, 3), (1, (3 * 480 + 2) * 4));
    assert_eq!(offset(&l, 0, 2, 3), (0, (3 * 480 + 2) * 4));
}

#[test]
fn other_framebuffers_are_ignored() {
    assert!(find_layout(&[("/dev/fb0".into(), "inteldrmfb".into())]).is_none());
    assert!(find_layout(&dual()[..1]).is_none(), "the left display alone is no layout");
}

#[test]
fn pixels_are_little_endian_xrgb() {
    assert_eq!(xrgb([0x11, 0x22, 0x33, 0xff]), [0x33, 0x22, 0x11, 0x00]);
}
