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

/// Where a framebuffer's bytes go: its device file (a test's memory).
#[cfg(unix)]
pub trait Target {
    fn write_at(&mut self, buf: &[u8], at: u64) -> std::io::Result<()>;
}

#[cfg(unix)]
impl Target for std::fs::File {
    fn write_at(&mut self, buf: &[u8], at: u64) -> std::io::Result<()> {
        std::os::unix::fs::FileExt::write_all_at(self, buf, at)
    }
}

/// The displays' framebuffers, open.
///
/// On the Maschine+'s kernel (5.15) every write to a framebuffer marks the whole screen
/// changed and starts sending it to the displays, so a picture goes as one write of the
/// rows that changed, never a write a row: a moving playhead (a line down many rows) sent
/// a row at a time went to the displays as a run of whole screens, torn and late.
#[cfg(unix)]
pub struct Framebuffers<T: Target = std::fs::File> {
    layout: Layout,
    files: Vec<T>,
    /// Each framebuffer's picture (XRGB, its own rows), and as it was last written.
    image: Vec<Vec<u8>>,
    written: Vec<Option<Vec<u8>>>,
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
        let open = |p: &PathBuf| std::fs::OpenOptions::new().read(true).write(true).open(p).map_err(|e| format!("{}: {e}", p.display()));
        let files = paths.iter().map(open).collect::<Result<Vec<_>, _>>()?;
        for (file, path) in files.iter().zip(&paths) {
            switch_on(file).map_err(|e| format!("{}: {e}", path.display()))?;
        }
        Ok(Framebuffers::over(layout, files))
    }
}

#[cfg(unix)]
impl<T: Target> Framebuffers<T> {
    /// The framebuffers of `layout` (one file per display in dual, one in single).
    pub fn over(layout: Layout, files: Vec<T>) -> Framebuffers<T> {
        let size = Self::stride(&layout) * HEIGHT;
        let n = files.len();
        Framebuffers { layout, files, image: vec![vec![0; size]; n], written: vec![None; n] }
    }

    fn stride(layout: &Layout) -> usize {
        match layout {
            Layout::Dual { .. } => WIDTH * 4,
            Layout::Single(_) => WIDTH * 2 * 4,
        }
    }

    /// Put `half` (WIDTH × HEIGHT RGBA, row by row) in display 0's (left) or 1's place.
    fn place(&mut self, display: usize, half: &[[u8; 4]]) -> Result<(), String> {
        if half.len() < WIDTH * HEIGHT || display > 1 {
            return Err("a display picture is 480×272".into());
        }
        for y in 0..HEIGHT {
            let (file, at) = offset(&self.layout, display, 0, y);
            let row = &mut self.image[file][at..at + WIDTH * 4];
            for (dst, &p) in row.chunks_exact_mut(4).zip(&half[y * WIDTH..(y + 1) * WIDTH]) {
                dst.copy_from_slice(&xrgb(p));
            }
        }
        Ok(())
    }

    /// Write framebuffer `file`'s rows that changed since its last write, in one write.
    fn flush(&mut self, file: usize) -> Result<(), String> {
        let stride = Self::stride(&self.layout);
        let image = &self.image[file];
        let changed = |y: &usize| {
            self.written[file].as_ref().is_none_or(|old| old[y * stride..(y + 1) * stride] != image[y * stride..(y + 1) * stride])
        };
        let Some(first) = (0..HEIGHT).find(changed) else { return Ok(()) };
        let last = (0..HEIGHT).rev().find(changed).unwrap_or(first);
        let band = &image[first * stride..(last + 1) * stride];
        self.files[file].write_at(band, (first * stride) as u64).map_err(|e| e.to_string())?;
        self.written[file] = Some(image.clone());
        Ok(())
    }

    /// Show `half` on display 0 (left) or 1: one write of the rows that changed.
    pub fn show(&mut self, display: usize, half: &[[u8; 4]]) -> Result<(), String> {
        self.place(display, half)?;
        self.flush(offset(&self.layout, display, 0, 0).0)
    }

    /// Show both displays: one write a framebuffer (one in all, in the single layout).
    pub fn show_both(&mut self, left: &[[u8; 4]], right: &[[u8; 4]]) -> Result<(), String> {
        self.place(0, left)?;
        self.place(1, right)?;
        (0..self.files.len()).try_for_each(|f| self.flush(f))
    }
}

/// Switch a display on: set its framebuffer's mode to the one it already has. The driver
/// lights a display only once a mode is set, which the kernel's text console does for the
/// framebuffer it is on and nothing does for the others (the right display, in the dual
/// layout). Then unblank it.
#[cfg(unix)]
pub fn switch_on(file: &std::fs::File) -> std::io::Result<()> {
    use std::os::unix::io::AsRawFd;
    const FBIOGET_VSCREENINFO: libc::c_ulong = 0x4600;
    const FBIOPUT_VSCREENINFO: libc::c_ulong = 0x4601;
    const FBIOBLANK: libc::c_ulong = 0x4611;
    const FB_BLANK_UNBLANK: libc::c_ulong = 0;
    const FB_ACTIVATE_FORCE: u32 = 128;
    // struct fb_var_screeninfo: 40 u32s; `activate` follows xres..grayscale (8), the four
    // colour bitfields (12) and nonstd: index 21. Without FORCE an unchanged mode is skipped.
    let mut var = [0u32; 40];
    let fd = file.as_raw_fd();
    let check = |r: libc::c_int| if r < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) };
    // SAFETY: `var` is as large as struct fb_var_screeninfo and lives across both calls.
    unsafe {
        check(libc::ioctl(fd, FBIOGET_VSCREENINFO as _, var.as_mut_ptr()))?;
        var[21] |= FB_ACTIVATE_FORCE;
        check(libc::ioctl(fd, FBIOPUT_VSCREENINFO as _, var.as_ptr()))?;
        // Unblanking a display that isn't blanked can fail on some drivers; the mode is set.
        libc::ioctl(fd, FBIOBLANK as _, FB_BLANK_UNBLANK);
    }
    Ok(())
}

#[cfg(test)]
#[path = "framebuffer_tests.rs"]
mod tests;
