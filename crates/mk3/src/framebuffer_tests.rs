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

/// Setting the mode goes through the framebuffer ioctls: on a file that is no
/// framebuffer it fails with an error, never a panic, and leaves the file as it was.
#[cfg(unix)]
#[test]
fn switching_on_a_file_that_is_no_framebuffer_fails_cleanly() {
    let path = std::env::temp_dir().join(format!("deckard-fb-test-{}", std::process::id()));
    std::fs::write(&path, [7u8; 64]).unwrap();
    let file = std::fs::OpenOptions::new().read(true).write(true).open(&path).unwrap();
    assert!(switch_on(&file).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), vec![7u8; 64]);
    std::fs::remove_file(&path).unwrap();
}

/// A framebuffer in memory that keeps each write's place and length.
#[cfg(unix)]
#[derive(Default)]
struct Mem {
    bytes: Vec<u8>,
    writes: Vec<(u64, usize)>,
}

#[cfg(unix)]
impl Target for Mem {
    fn write_at(&mut self, buf: &[u8], at: u64) -> std::io::Result<()> {
        let at_us = at as usize;
        if self.bytes.len() < at_us + buf.len() {
            self.bytes.resize(at_us + buf.len(), 0);
        }
        self.bytes[at_us..at_us + buf.len()].copy_from_slice(buf);
        self.writes.push((at, buf.len()));
        Ok(())
    }
}

#[cfg(unix)]
fn blank() -> Vec<[u8; 4]> {
    vec![[0, 0, 0, 255]; crate::display::WIDTH * crate::display::HEIGHT]
}

/// A playhead: a column lit from row `top` to `bottom` (not included).
#[cfg(unix)]
fn line(mut px: Vec<[u8; 4]>, x: usize, top: usize, bottom: usize) -> Vec<[u8; 4]> {
    for y in top..bottom {
        px[y * crate::display::WIDTH + x] = [255, 255, 255, 255];
    }
    px
}

/// The kernel's framebuffer (5.15) sends the whole screen to the displays after every
/// write: a frame is one write per framebuffer, of the rows that changed, not one a row.
#[cfg(unix)]
#[test]
fn a_frame_is_one_write_of_the_changed_rows() {
    let (w, h) = (crate::display::WIDTH, crate::display::HEIGHT);
    let stride = w * 2 * 4;
    let mut fb = Framebuffers::over(Layout::Single("fb0".into()), vec![Mem::default()]);
    fb.show_both(&blank(), &blank()).unwrap();
    assert_eq!(fb.files[0].writes, [(0, stride * h)], "the first frame whole");
    fb.files[0].writes.clear();
    fb.show_both(&line(blank(), 100, 20, 200), &line(blank(), 10, 30, 40)).unwrap();
    assert_eq!(fb.files[0].writes, [((20 * stride) as u64, 180 * stride)], "rows 20 to 199, at once");
    fb.files[0].writes.clear();
    fb.show_both(&line(blank(), 100, 20, 200), &line(blank(), 10, 30, 40)).unwrap();
    assert!(fb.files[0].writes.is_empty(), "nothing changed: nothing written");
    // What the displays show: both halves, in place.
    let at = |x: usize, y: usize| &fb.files[0].bytes[(y * w * 2 + x) * 4..][..4];
    assert_eq!(at(100, 20), xrgb([255, 255, 255, 255]));
    assert_eq!(at(480 + 10, 39), xrgb([255, 255, 255, 255]));
    assert_eq!(at(480 + 10, 40), xrgb([0, 0, 0, 255]));
}

#[cfg(unix)]
#[test]
fn in_the_dual_layout_each_display_is_one_write_when_it_changes() {
    let stride = crate::display::WIDTH * 4;
    let layout = Layout::Dual { left: "fb0".into(), right: "fb1".into() };
    let mut fb = Framebuffers::over(layout, vec![Mem::default(), Mem::default()]);
    fb.show_both(&blank(), &blank()).unwrap();
    fb.files.iter_mut().for_each(|f| f.writes.clear());
    fb.show_both(&blank(), &line(blank(), 5, 7, 9)).unwrap();
    assert!(fb.files[0].writes.is_empty());
    assert_eq!(fb.files[1].writes, [((7 * stride) as u64, 2 * stride)]);
    fb.files[1].writes.clear();
    fb.show(0, &line(blank(), 1, 0, 1)).unwrap();
    assert_eq!(fb.files[0].writes, [(0, stride)], "one display alone");
}
