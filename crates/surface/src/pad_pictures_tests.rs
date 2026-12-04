//! The pads' pictures on Pad mode's page (`pad_pictures.rs`, `lua/lib/pad_picture.lua`).

use crate::pad_pictures::{PadKind, PadPicture};
use crate::tests_support::view;
use crate::*;
use std::sync::Arc;
use std::time::Instant;

fn press(s: &mut Surface, v: &View, name: &'static str) {
    let now = Instant::now();
    s.event(&Event::Button(name, true), v, now);
    s.event(&Event::Button(name, false), v, now);
}

/// A swelling wave, 96 columns.
fn wave() -> Arc<Vec<(f32, f32)>> {
    Arc::new((0..96).map(|c| (-(c as f32) / 95.0, c as f32 / 190.0)).collect())
}

/// The pixels of pad `n`'s tile (1–16) on the right screen.
fn tile(px: &[[u8; 4]], n: usize) -> Vec<[u8; 4]> {
    let (x, y) = (484 + (n - 1) % 4 * 119, 213 - (n - 1) / 4 * 59);
    (y..y + 54).flat_map(|row| px[row * 960 + x..row * 960 + x + 115].to_vec()).collect()
}

#[test]
fn pad_modes_tiles_show_their_sounds_pictures() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    assert_eq!(s.page(), "pad_mode");
    let plain = s.picture(&v);
    let kinds = [PadKind::Sample, PadKind::Instrument, PadKind::Effect, PadKind::Other];
    v.pad_pictures = (0..16).map(|i| PadPicture { kind: kinds[i % 4], wave: wave(), head: (i == 0).then_some(0.5) }).collect();
    let with = s.picture(&v);
    assert_eq!(s.error(), None);
    // (The view's first three sounds are used: pads 1-3 have a picture, an empty pad none.)
    for n in 1..=3 {
        assert_ne!(tile(&plain, n), tile(&with, n), "pad {n}");
    }
    assert_eq!(tile(&plain, 4), tile(&with, 4), "an empty pad");
    assert!(s.screen_text(&v).contains(&"FX".to_string()), "an effect's icon");
    // Where the sample plays moves its picture; a pad with no wave has none.
    v.pad_pictures[0].head = Some(0.75);
    let later = s.picture(&v);
    assert_ne!(tile(&with, 1), tile(&later, 1));
    assert_eq!(tile(&with, 2), tile(&later, 2));
    v.pad_pictures[1].wave = Arc::new(Vec::new());
    assert_eq!(tile(&s.picture(&v), 2), tile(&plain, 2));
    if let Ok(to) = std::env::var("DECKARD_PAD_SHOT") {
        crate::widget::golden::write_png(std::path::Path::new(&to), 960, 272, &later);
    }
}

/// Only Pad mode's page asks for them: the others draw the same with or without.
#[test]
fn other_pages_leave_the_pictures_alone() {
    let (s, mut v) = (Surface::new(), view());
    let plain = s.picture(&v);
    v.pad_pictures = (0..16).map(|_| PadPicture { kind: PadKind::Sample, wave: wave(), head: None }).collect();
    assert!(plain == s.picture(&v));
}
