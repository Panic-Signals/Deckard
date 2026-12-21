//! The icon the served controller pages carry (`/icon-<size>.png`, from both panel
//! servers): what a tablet's home screen shows once the page is added to it, in place
//! of a screenshot of the page.
//!
//! A home screen cuts its own shape out of a full square, and shows black where the
//! picture is transparent. So the television's rounded tile is drawn larger and cropped
//! to fill the square, over the page's background; the D is a full square already.

use crate::icon::Style;
use std::sync::OnceLock;

/// The sizes served: iOS's home screen, then the two a web manifest names.
pub const SIZES: [usize; 3] = [180, 192, 512];

/// The pages' background (`theme-color`), under what the icon leaves transparent.
const BACKGROUND: [u8; 3] = [0x10, 0x10, 0x10];

/// `style`'s icon filling a `size` × `size` square, opaque RGBA.
pub fn pixels(style: Style, size: usize) -> Vec<[u8; 4]> {
    match style {
        Style::Letter => crate::icon::letter(size),
        Style::Television => {
            // The tile is 824 of the icon's 1024: draw the icon so the tile is `size` across.
            let big = (size * 1024).div_ceil(824);
            let at = (big - size) / 2;
            let src = crate::icon::icon(big);
            let mut px = Vec::with_capacity(size * size);
            for y in 0..size {
                for x in 0..size {
                    let [r, g, b, a] = src[(y + at) * big + x + at];
                    let over = |c: u8, bg: u8| ((u32::from(c) * u32::from(a) + u32::from(bg) * (255 - u32::from(a)) + 127) / 255) as u8;
                    px.push([over(r, BACKGROUND[0]), over(g, BACKGROUND[1]), over(b, BACKGROUND[2]), 255]);
                }
            }
            px
        }
    }
}

/// The PNG at `path` (`/icon-180.png` and the like) in the icon Preferences ▸ General
/// picked when first asked; `None` for any other path. Drawn once a size.
pub fn png(path: &str) -> Option<Vec<u8>> {
    static DRAWN: [OnceLock<Vec<u8>>; SIZES.len()] = [OnceLock::new(), OnceLock::new(), OnceLock::new()];
    let size: usize = path.strip_prefix("/icon-")?.strip_suffix(".png")?.parse().ok()?;
    let i = SIZES.iter().position(|s| *s == size)?;
    let png = DRAWN[i].get_or_init(|| {
        let style = crate::settings::Settings::load().app_icon;
        crate::icon::png_bytes(&pixels(style, size), size).unwrap_or_default()
    });
    (!png.is_empty()).then(|| png.clone())
}
