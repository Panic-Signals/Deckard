//! The crossed-out speaker on a muted sound's pad tile and a muted group's tile
//! (`lua/lib/mute_mark.lua`).

use crate::tests_support::view;
use crate::*;
use std::time::Instant;

fn press(s: &mut Surface, v: &View, name: &'static str) {
    let now = Instant::now();
    s.event(&Event::Button(name, true), v, now);
    s.event(&Event::Button(name, false), v, now);
}

/// A `w` × `h` box at (`x`, `y`) on the two screens.
type Tile = (usize, usize, usize, usize);

/// Its pixels.
fn area(px: &[[u8; 4]], (x, y, w, h): Tile) -> Vec<[u8; 4]> {
    (y..y + h).flat_map(|row| px[row * 960 + x..row * 960 + x + w].to_vec()).collect()
}

/// Pad `n`'s tile (1–16) on the right screen.
fn pad(n: usize) -> Tile {
    (484 + (n - 1) % 4 * 119, 213 - (n - 1) / 4 * 59, 115, 54)
}

/// Group `n`'s tile (1–8) on Pad mode's left screen.
fn group(n: usize) -> Tile {
    (4 + (n - 1) % 4 * 119, 63 + (n - 1) / 4 * 72, 115, 68)
}

/// A tile's fill: the pixel inside its bottom right corner.
fn fill(px: &[[u8; 4]], (x, y, w, h): Tile) -> [u8; 4] {
    px[(y + h - 4) * 960 + x + w - 4]
}

/// What muting drew in tile `b`: how many pixels differ between `plain` and `muted`,
/// how far their middle is from the tile's, and how many of them are `ink`.
fn mark(plain: &[[u8; 4]], muted: &[[u8; 4]], b: Tile, ink: [u8; 4]) -> (usize, f32, usize) {
    let (before, after) = (area(plain, b), area(muted, b));
    let at: Vec<usize> = (0..after.len()).filter(|&i| before[i] != after[i]).collect();
    let n = at.len().max(1) as f32;
    let x = at.iter().map(|i| (i % b.2) as f32).sum::<f32>() / n - b.2 as f32 / 2.0;
    let y = at.iter().map(|i| (i / b.2) as f32).sum::<f32>() / n - b.3 as f32 / 2.0;
    (at.len(), x.abs().max(y.abs()), at.iter().filter(|&&i| after[i] == ink).count())
}

/// A muted sound that isn't focused: the speaker in the colour its tile would be filled
/// with if it were, in the tile's middle.
#[test]
fn a_muted_sounds_tile_has_a_bright_speaker_in_its_middle() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    let plain = s.picture(&v);
    let (lit, unlit) = (fill(&plain, pad(1)), fill(&plain, pad(2)));
    assert_ne!(lit, unlit);
    v.groups[0].sounds[1].muted = true;
    let muted = s.picture(&v);
    assert_eq!(s.error(), None);
    let (count, off, bright) = mark(&plain, &muted, pad(2), lit);
    assert!(count > 100 && bright > 100, "{count} pixels changed, {bright} of them bright");
    assert!(off < 4.0, "its middle is {off} from the tile's");
    assert_eq!(fill(&muted, pad(2)), unlit, "the tile keeps its fill");
    // (Nothing else changes: the other pads, and an unused pad that is muted.)
    assert_eq!(area(&plain, pad(1)), area(&muted, pad(1)));
    v.groups[0].sounds[1].muted = false;
    v.groups[0].sounds[8].muted = true;
    assert!(s.picture(&v) == plain, "an empty pad has no speaker");
}

/// The focused sound, muted: its tile stays bright, the speaker the dark of a tile that
/// isn't focused.
#[test]
fn a_muted_focused_sounds_speaker_is_dark() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    let plain = s.picture(&v);
    let (lit, unlit) = (fill(&plain, pad(1)), fill(&plain, pad(2)));
    v.groups[0].sounds[0].muted = true;
    let muted = s.picture(&v);
    assert_eq!(s.error(), None);
    let (count, off, dark) = mark(&plain, &muted, pad(1), unlit);
    assert!(count > 100 && dark > 100, "{count} pixels changed, {dark} of them dark");
    assert!(off < 4.0, "its middle is {off} from the tile's");
    assert_eq!(fill(&muted, pad(1)), lit, "the tile keeps its fill");
}

#[test]
fn a_muted_groups_tile_has_the_speaker_in_its_middle() {
    let (mut s, mut v) = (Surface::new(), view());
    press(&mut s, &v, "BUTTON_PAD_MODE");
    let plain = s.picture(&v);
    let (lit, unlit) = (fill(&plain, group(1)), fill(&plain, group(2)));
    v.groups[1].muted = true;
    let muted = s.picture(&v);
    let (count, off, bright) = mark(&plain, &muted, group(2), lit);
    assert!(count > 100 && bright > 100, "{count} pixels changed, {bright} of them bright");
    assert!(off < 4.0, "its middle is {off} from the tile's");
    assert_eq!(area(&plain, group(1)), area(&muted, group(1)));
    // (The focused group, muted: the dark speaker on its bright tile.)
    v.groups[0].muted = true;
    let both = s.picture(&v);
    assert_eq!(s.error(), None);
    let (count, off, dark) = mark(&plain, &both, group(1), unlit);
    assert!(count > 100 && dark > 100, "{count} pixels changed, {dark} of them dark");
    assert!(off < 4.0, "its middle is {off} from the tile's");
}

/// The page MUTE shows while held marks them too, on their unfilled tiles.
#[test]
fn the_mute_page_marks_them_too() {
    let (mut s, mut v) = (Surface::new(), view());
    s.event(&Event::Button("BUTTON_MUTE", true), &v, Instant::now());
    assert_eq!(s.page(), "hold");
    let plain = s.picture(&v);
    let (lit, tile) = (fill(&plain, pad(1)), (4 + 119, 63, 115, 100));
    let group_lit = fill(&plain, tile);
    v.groups[1].muted = true;
    v.groups[0].sounds[0].muted = true;
    let muted = s.picture(&v);
    assert_eq!(s.error(), None);
    // (Muted, a tile there loses its fill: what's left of that colour is the speaker.)
    let left = |b: Tile, ink: [u8; 4]| area(&muted, b).iter().filter(|p| **p == ink).count();
    assert_ne!(fill(&muted, pad(1)), lit);
    assert!(left(pad(1), lit) > 100);
    assert_eq!(area(&plain, pad(2)), area(&muted, pad(2)));
    assert_ne!(fill(&muted, tile), group_lit);
    assert!(left(tile, group_lit) > 100);
}

/// Writes Pad mode's page and MUTE's with a muted sound and group to the folder in
/// `DECKARD_RENDER_DIR`, on every theme, to look at (`--ignored`).
#[test]
#[ignore]
fn render_mute_marks() {
    let Ok(dir) = std::env::var("DECKARD_RENDER_DIR").map(std::path::PathBuf::from) else { return };
    let (mut s, mut v) = (Surface::new(), view());
    v.groups[1].muted = true;
    v.groups[0].sounds[0].muted = true;
    v.groups[0].sounds[2].muted = true;
    v.groups[0].sounds[2].name = "ClosedHH Bionic 2".into();
    let write = |px: &[[u8; 4]], name: String| {
        let f = std::fs::File::create(dir.join(name)).unwrap();
        let mut e = png::Encoder::new(f, 960, 272);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        e.write_header().unwrap().write_image_data(&px.concat()).unwrap();
    };
    for theme in s.themes() {
        s.set_theme(&theme);
        press(&mut s, &v, "BUTTON_PAD_MODE");
        write(&s.picture(&v), format!("mute-pad-mode-{theme}.png"));
        press(&mut s, &v, "BUTTON_PAD_MODE");
        s.event(&Event::Button("BUTTON_MUTE", true), &v, Instant::now());
        write(&s.picture(&v), format!("mute-hold-{theme}.png"));
        s.event(&Event::Button("BUTTON_MUTE", false), &v, Instant::now());
    }
    assert_eq!(s.error(), None);
}
