//! The libraries' covers for the sync window: the middle of NI's wide banner, or the small
//! artwork Maschine shows, read off the UI thread.

use super::desk::Library;
use eframe::egui::{self, ColorImage, TextureHandle, TextureOptions};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

/// A cover's size in pixels: twice what it's drawn at.
pub(crate) const SIZE: [u32; 2] = [440, 176];

#[derive(Default)]
pub(crate) struct Covers {
    textures: HashMap<String, TextureHandle>,
    /// On their way (none: not asked for yet).
    coming: Option<Receiver<(String, ColorImage)>>,
}

impl Covers {
    /// Ask for the covers of `libraries` (once), and take those that came.
    pub(crate) fn poll(&mut self, ctx: &egui::Context, libraries: &[Library]) {
        if self.coming.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let wanted: Vec<(String, PathBuf)> = libraries.iter().map(|l| (l.name.clone(), l.path.clone())).collect();
            let root = crate::plugin_pictures::ni_image_root();
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name("library-covers".into())
                .spawn(move || {
                    for (name, path) in wanted {
                        if let Some(image) = find(root.as_deref(), &path, &name) {
                            if tx.send((name, image)).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                    }
                })
                .ok();
            self.coming = Some(rx);
        }
        for (name, image) in self.coming.iter().flat_map(Receiver::try_iter) {
            let t = ctx.load_texture(format!("library-cover-{name}"), image, TextureOptions::LINEAR);
            self.textures.insert(name, t);
        }
    }

    pub(crate) fn get(&self, name: &str) -> Option<&TextureHandle> {
        self.textures.get(name)
    }
}

/// The cover of the library `name` at `path`: from NI's shared pictures, else its own.
fn find(shared: Option<&Path>, path: &Path, name: &str) -> Option<ColorImage> {
    let name = name.strip_suffix(" Library").unwrap_or(name).to_lowercase();
    let own = path.join("PAResources/image");
    [shared, Some(&own)].into_iter().flatten().find_map(|root| {
        let dir = root.join(&name);
        ["NKS2_hardware_banner.webp", "MST_artwork.png", "VB_artwork.png"].iter().find_map(|f| cover(&std::fs::read(dir.join(f)).ok()?))
    })
}

/// The middle of the picture `bytes` in a cover's shape.
pub(crate) fn cover(bytes: &[u8]) -> Option<ColorImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = image.resize_to_fill(SIZE[0], SIZE[1], image::imageops::FilterType::Triangle).to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied([SIZE[0] as usize, SIZE[1] as usize], &image))
}
