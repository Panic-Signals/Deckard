//! The green double-arrow cursor shown over active loop handles.
//!
//! The native resize cursor under XWayland is the X11 core double arrow: a
//! white fill with a thin black outline. None of the installed icon themes
//! ship that shape — their `ew-resize`/`sb_h_double_arrow` cursors are
//! dark-filled with light edges, which is why recolouring one produced a
//! green outline around a black centre. The cursor is therefore rasterised
//! from the core double-arrow geometry and recoloured green, so its shape,
//! size and hotspot match the native cursor while its fill is green.

use eframe::egui;
use std::sync::{Arc, Mutex, OnceLock};

/// Logical size of the desktop cursor (`cursor-size`, normally 24).
const LOGICAL: f32 = 24.0;
/// Samples per axis used to antialias the rasterised arrow.
const SAMPLES: usize = 4;
/// The loop marker's green.
const GREEN: [u8; 3] = [0x53, 0xff, 0x53];
const BLACK: [u8; 3] = [0, 0, 0];
/// Thin outline, as in the core X11 double arrow (mostly fill).
const OUTLINE_WIDTH: f32 = 0.9;
/// A soft drop shadow offset down-right gives the native arrow its embossed
/// look without covering the fill or the dark outline.
const SHADOW_OFFSET: [f32; 2] = [0.7, 0.7];
const SHADOW_ALPHA: u32 = 90;

/// The outline of a horizontal double-headed arrow, in logical pixels,
/// centred on (12, 12): two triangular heads joined by a bar. This matches
/// the core X11 `sb_h_double_arrow` silhouette. The tips are deliberately
/// off the pixel grid so mirrored samples cannot land exactly on an edge.
const OUTLINE: [[f32; 2]; 10] = [
    [2.75, 12.0],  // left tip
    [9.0, 5.5],    // top of the left head
    [9.0, 9.5],    // notch into the bar
    [15.0, 9.5],   // bar top
    [15.0, 5.5],   // top of the right head
    [21.25, 12.0], // right tip
    [15.0, 18.5],  // bottom of the right head
    [15.0, 14.5],  // notch into the bar
    [9.0, 14.5],   // bar bottom
    [9.0, 18.5],   // bottom of the left head
];

/// The green loop cursor for the current display scale.
///
/// winit draws a custom bitmap at its literal pixel size, while the desktop
/// scales the native cursor, so the arrow is rasterised at the physical
/// cursor size rather than a fixed 24 pixels.
pub(crate) fn image(ctx: &egui::Context) -> egui::CustomCursorImage {
    let scale = ctx.native_pixels_per_point().unwrap_or_else(|| ctx.pixels_per_point()).max(1.0);
    let size = (LOGICAL * scale).round().max(8.0) as u32;
    static CACHE: OnceLock<Mutex<Option<(u32, egui::CustomCursorImage)>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(|| Mutex::new(None)).lock().unwrap_or_else(|error| error.into_inner());
    if let Some((cached, image)) = cache.as_ref()
        && *cached == size
    {
        return image.clone();
    }
    let image = rasterise(size);
    *cache = Some((size, image.clone()));
    image
}

/// Rasterise the arrow into a transparent `size`×`size` RGBA bitmap.
pub(crate) fn rasterise(size: u32) -> egui::CustomCursorImage {
    let scale = size as f32 / LOGICAL;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            // Premultiplied accumulation so the light outer edge and the
            // opaque arrow can blend in the same pixel.
            let mut sum = [0u32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let px = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / scale;
                    let py = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / scale;
                    let (color, alpha) = if contains_at(px, py, [0.0, 0.0]) {
                        let fill = edge_distance(px, py) >= OUTLINE_WIDTH;
                        (if fill { GREEN } else { BLACK }, 255u32)
                    } else if contains_at(px, py, SHADOW_OFFSET) {
                        (BLACK, SHADOW_ALPHA)
                    } else {
                        continue;
                    };
                    sum[0] += color[0] as u32 * alpha;
                    sum[1] += color[1] as u32 * alpha;
                    sum[2] += color[2] as u32 * alpha;
                    sum[3] += alpha;
                }
            }
            let alpha = (sum[3] / (SAMPLES * SAMPLES) as u32) as u8;
            let color = if sum[3] == 0 { [0, 0, 0] } else { [(sum[0] / sum[3]) as u8, (sum[1] / sum[3]) as u8, (sum[2] / sum[3]) as u8] };
            rgba.extend([color[0], color[1], color[2], alpha]);
        }
    }
    egui::CustomCursorImage { rgba: Arc::from(rgba), size: [size as u16, size as u16], hotspot: [(size / 2) as u16, (size / 2) as u16] }
}

/// Even-odd point-in-polygon test, with an offset used for the shadow layer.
fn contains_at(x: f32, y: f32, offset: [f32; 2]) -> bool {
    let (x, y) = (x - offset[0], y - offset[1]);
    let mut inside = false;
    let mut j = OUTLINE.len() - 1;
    for i in 0..OUTLINE.len() {
        let (xi, yi) = (OUTLINE[i][0], OUTLINE[i][1]);
        let (xj, yj) = (OUTLINE[j][0], OUTLINE[j][1]);
        if (yi > y) != (yj > y) && x < xi + (y - yi) / (yj - yi) * (xj - xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Distance from a point to the nearest outline edge, in logical pixels.
fn edge_distance(x: f32, y: f32) -> f32 {
    let mut best = f32::MAX;
    for i in 0..OUTLINE.len() {
        best = best.min(segment_distance(x, y, OUTLINE[i], OUTLINE[(i + 1) % OUTLINE.len()]));
    }
    best
}

fn segment_distance(x: f32, y: f32, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let length2 = dx * dx + dy * dy;
    let t = if length2 == 0.0 { 0.0 } else { (((x - a[0]) * dx + (y - a[1]) * dy) / length2).clamp(0.0, 1.0) };
    let (px, py) = (a[0] + t * dx, a[1] + t * dy);
    ((x - px).powi(2) + (y - py).powi(2)).sqrt()
}
