//! The Maschine+ displays as Linux framebuffers (NI's `ni_mh1071_display` driver), in
//! either of its layouts: one 480×272 framebuffer per display (dual), or one 960×272 for
//! both (single). Pixels are XRGB8888; the driver sends the changed regions on.

use std::path::PathBuf;

#[cfg(unix)]
use crate::display::HEIGHT;
use crate::display::WIDTH;

/// The driver's framebuffer names (`/sys/class/graphics/fb*/name`).
const LEFT: &str = "ni_mh1071_dsp_l";
const RIGHT: &str = "ni_mh1071_dsp_r";
const SINGLE: &str = "ni_mh1071_displ";

/// Which framebuffers show the displays.
#[derive(Debug, Clone, PartialEq)]
pub enum Layout {
    Dual { left: PathBuf, right: PathBuf },
    Single(PathBuf),
}

/// The layout among the system's framebuffers (device path, driver name), if the
/// displays are there.
pub fn find_layout(fbs: &[(PathBuf, String)]) -> Option<Layout> {
    let named = |n: &str| fbs.iter().find(|(_, name)| name.trim() == n).map(|(p, _)| p.clone());
    if let Some(p) = named(SINGLE) {
        return Some(Layout::Single(p));
    }
    Some(Layout::Dual { left: named(LEFT)?, right: named(RIGHT)? })
}

/// An RGBA pixel as the framebuffer holds it: `0x00RRGGBB`, little-endian.
pub fn xrgb([r, g, b, _]: [u8; 4]) -> [u8; 4] {
    [b, g, r, 0]
}

/// Where pixel (`x`, `y`) of `display` (0 left, 1 right) goes: the framebuffer (0, or
/// 1 for the right one in dual) and the byte offset in it.
pub fn offset(layout: &Layout, display: usize, x: usize, y: usize) -> (usize, usize) {
    match layout {
        Layout::Dual { .. } => (display, (y * WIDTH + x) * 4),
        Layout::Single(_) => (0, (y * WIDTH * 2 + display * WIDTH + x) * 4),
    }
}

/// The displays' framebuffers, open.
#[cfg(unix)]
pub struct Framebuffers {
    layout: Layout,
    files: Vec<std::fs::File>,
    shown: [Option<Vec<[u8; 4]>>; 2],
}

#[cfg(unix)]
impl Framebuffers {
    /// The displays' framebuffers, if the driver offers them.
    pub fn open() -> Result<Framebuffers, String> {
        let mut fbs = Vec::new();
        for entry in std::fs::read_dir("/sys/class/graphics").map_err(|e| e.to_string())?.flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if let (true, Ok(name)) = (file.starts_with("fb"), std::fs::read_to_string(entry.path().join("name"))) {
                fbs.push((PathBuf::from("/dev").join(&file), name));
            }
        }
        let layout = find_layout(&fbs).ok_or("no Maschine+ display framebuffers")?;
        let paths = match &layout {
            Layout::Dual { left, right } => vec![left.clone(), right.clone()],
            Layout::Single(p) => vec![p.clone()],
        };
        let open = |p: &PathBuf| std::fs::OpenOptions::new().write(true).open(p).map_err(|e| format!("{}: {e}", p.display()));
        let files = paths.iter().map(open).collect::<Result<Vec<_>, _>>()?;
        Ok(Framebuffers { layout, files, shown: [None, None] })
    }

    /// Show `half` (WIDTH × HEIGHT RGBA, row by row) on display 0 (left) or 1, writing
    /// only the rows that changed since the last call.
    pub fn show(&mut self, display: usize, half: &[[u8; 4]]) -> Result<(), String> {
        use std::os::unix::fs::FileExt;
        if half.len() < WIDTH * HEIGHT || display > 1 {
            return Err("a display picture is 480×272".into());
        }
        let mut row = vec![0u8; WIDTH * 4];
        for y in 0..HEIGHT {
            let src = &half[y * WIDTH..(y + 1) * WIDTH];
            if self.shown[display].as_ref().is_some_and(|old| old[y * WIDTH..(y + 1) * WIDTH] == *src) {
                continue;
            }
            for (dst, &p) in row.chunks_exact_mut(4).zip(src) {
                dst.copy_from_slice(&xrgb(p));
            }
            let (file, at) = offset(&self.layout, display, 0, y);
            self.files[file].write_all_at(&row, at as u64).map_err(|e| e.to_string())?;
        }
        self.shown[display] = Some(half[..WIDTH * HEIGHT].to_vec());
        Ok(())
    }
}

#[cfg(test)]
#[path = "framebuffer_tests.rs"]
mod tests;
