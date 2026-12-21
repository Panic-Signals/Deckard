//! The green loop cursor's bitmap: size, hotspot, colour and silhouette.

use crate::loop_cursor;
use std::sync::Arc;

fn pixel(image: &eframe::egui::CustomCursorImage, x: usize, y: usize) -> [u8; 4] {
    let i = (y * image.size[0] as usize + x) * 4;
    [image.rgba[i], image.rgba[i + 1], image.rgba[i + 2], image.rgba[i + 3]]
}

/// Bounding box of pixels with any coverage: (left, top, right, bottom).
fn bounds(image: &eframe::egui::CustomCursorImage) -> Option<(usize, usize, usize, usize)> {
    let (w, h) = (image.size[0] as usize, image.size[1] as usize);
    let (mut l, mut t, mut r, mut b) = (usize::MAX, usize::MAX, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if pixel(image, x, y)[3] != 0 {
                l = l.min(x);
                t = t.min(y);
                r = r.max(x);
                b = b.max(y);
            }
        }
    }
    (l != usize::MAX).then_some((l, t, r, b))
}

#[test]
fn the_cursor_is_24_pixels_with_a_centred_hotspot() {
    let image = loop_cursor::rasterise(24);
    assert_eq!(image.size, [24, 24]);
    assert_eq!(image.hotspot, [12, 12]);
    assert_eq!(image.rgba.len(), 24 * 24 * 4);
}

#[test]
fn the_cached_cursor_is_reused_across_frames() {
    let ctx = eframe::egui::Context::default();
    let first = loop_cursor::image(&ctx);
    let second = loop_cursor::image(&ctx);
    assert_eq!(first.size, [24, 24]);
    assert_eq!(first.hotspot, [12, 12]);
    assert!(Arc::ptr_eq(&first.rgba, &second.rgba), "the same bitmap is reused");
}

#[test]
fn transparent_corners_stay_clear() {
    let image = loop_cursor::rasterise(24);
    for (x, y) in [(0, 0), (23, 0), (0, 23), (23, 23)] {
        assert_eq!(pixel(&image, x, y)[3], 0, "corner ({x},{y}) is transparent");
    }
}

#[test]
fn the_cursor_matches_the_native_arrow_size() {
    let image = loop_cursor::rasterise(24);
    let (l, t, r, b) = bounds(&image).expect("the arrow is drawn");
    // The core X11 double arrow covers about 19 by 13 logical pixels.
    assert!((18..=20).contains(&(r - l + 1)), "width {} is the native arrow's", r - l + 1);
    assert!((12..=14).contains(&(b - t + 1)), "height {} is the native arrow's", b - t + 1);
}

#[test]
fn the_arrow_is_symmetric() {
    let image = loop_cursor::rasterise(24);
    let w = image.size[0] as usize;
    let h = image.size[1] as usize;
    // The soft shadow is deliberately offset; check symmetry of the arrow
    // itself, i.e. its fully opaque pixels.
    for y in 0..h {
        for x in 0..w {
            let here = pixel(&image, x, y);
            if here[3] != 255 {
                continue;
            }
            let mirror = w - 1 - x;
            assert_eq!(pixel(&image, mirror, y), here, "column {x} vs {mirror} differ at row {y}");
            let mirror_y = h - 1 - y;
            assert_eq!(pixel(&image, x, mirror_y), here, "row {y} vs {mirror_y} differ at column {x}");
        }
    }
}

#[test]
fn the_arrow_has_a_soft_shadow() {
    let image = loop_cursor::rasterise(24);
    let mut shadow = 0;
    for y in 0..24 {
        for x in 0..24 {
            let [r, g, b, a] = pixel(&image, x, y);
            if a > 0 && a < 255 && r == g && g == b && r < 100 {
                shadow += 1;
            }
        }
    }
    assert!(shadow > 10, "the arrow has a soft dark shadow ({shadow} pixels)");
}

#[test]
fn the_fill_is_green_inside_a_black_outline() {
    let image = loop_cursor::rasterise(24);
    let (mut green, mut black) = (0, 0);
    for y in 0..24 {
        for x in 0..24 {
            let [r, g, b, a] = pixel(&image, x, y);
            if a != 255 {
                continue;
            }
            if g > 200 && r < 120 && b < 120 {
                green += 1;
            } else if r == 0 && g == 0 && b == 0 {
                black += 1;
            }
        }
    }
    assert!(green > 20, "the arrow has a green fill ({green} pixels)");
    assert!(black >= 8, "the arrow has a thin black outline ({black} pixels)");
    // The native cursor is a white fill inside a thin outline, so the fill
    // should clearly dominate rather than forming a green ring.
    assert!(green > black * 2, "green fill ({green}) outweighs the outline ({black})");
}

#[test]
fn the_cursor_scales_with_the_display() {
    let image = loop_cursor::rasterise(48);
    assert_eq!(image.size, [48, 48]);
    assert_eq!(image.hotspot, [24, 24]);
    let (l, t, r, b) = bounds(&image).expect("the arrow is drawn");
    assert!((36..=40).contains(&(r - l + 1)), "width {} doubles with the display", r - l + 1);
    assert!((24..=28).contains(&(b - t + 1)), "height {} doubles with the display", b - t + 1);
}
