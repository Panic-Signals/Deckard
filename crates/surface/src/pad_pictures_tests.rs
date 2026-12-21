//! The pads' pictures on Pad mode's page (`pad_pictures.rs`, `lua/lib/pad_picture.lua`).

use crate::pad_pictures::{PadKind, PadPicture, PadWave};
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

/// `lib/pad_picture.lua`'s wave as it was drawn in Lua, a `screen:rect` a column, before
/// `screen:wave` drew it in DECKARD.
const LUA_WAVE: &str = r#"
local screen, x, y, w, h, wave, sample, head, ink = ...
local function faint(ink, alpha) return { ink[1], ink[2], ink[3], alpha } end
local n = #wave // 2
if n == 0 or w < 4 then return end
local mid, half = y + h / 2, h / 2
local dim = faint(ink, 105)
head = sample and head and math.max(0, math.min(w - 1, math.floor(head * w)))
if not sample then screen:rect(x, math.floor(mid), w, 1, faint(ink, 60)) end
for c = 0, w - 1 do
  local i = math.min(n - 1, c * n // w)
  local lo, hi = wave[2 * i + 1], wave[2 * i + 2]
  if hi - lo > 0.01 then
    local top = math.floor(mid - math.min(1, hi) * half)
    local bottom = math.ceil(mid - math.max(-1, lo) * half)
    local lit = not sample or (head and c <= head)
    screen:rect(x + c, top, 1, math.max(1, bottom - top), lit and ink or dim)
  end
end
if head then screen:rect(x + head, y, 1, h, ink) end
"#;

/// A wave with quiet columns, ones past full scale, and odd values between.
fn rough(n: usize) -> Arc<Vec<(f32, f32)>> {
    Arc::new(
        (0..n)
            .map(|c| {
                let t = c as f32 * 0.37;
                let (a, b) = (t.sin() * 1.3, (t * 1.7).cos() * 0.9);
                if c % 7 == 3 { (0.2, 0.205) } else { (a.min(b), a.max(b)) }
            })
            .collect(),
    )
}

fn drawn(f: impl FnOnce(&mlua::Lua, mlua::AnyUserData)) -> Vec<[u8; 4]> {
    let lua = mlua::Lua::new();
    let ud = lua.create_userdata(screen::Picture::new([10, 20, 30])).unwrap();
    f(&lua, ud.clone());
    let mut p = ud.take::<screen::Picture>().unwrap();
    p.rasterize();
    p.px
}

#[test]
fn screen_wave_draws_what_the_lua_loop_drew() {
    let ink = [200u8, 180, 40];
    for (w, n, sample, head) in [
        (97, 96, true, Some(0.5f32)),
        (97, 96, true, Some(1.0)),
        (97, 96, true, None),
        (97, 96, false, None),
        (50, 96, false, None),
        (200, 96, true, Some(0.0)),
        (101, 13, false, None),
        (3, 96, false, None),
    ] {
        let wave = rough(n);
        let by_lua = drawn(|lua, ud| {
            let flat = lua.create_sequence_from(wave.iter().flat_map(|&(lo, hi)| [lo, hi])).unwrap();
            let f = lua.load(LUA_WAVE).into_function().unwrap();
            f.call::<()>((ud, 490, 40, w, 30, flat, sample, head, ink.to_vec())).unwrap();
        });
        let by_op = drawn(|lua, ud| {
            let f = lua
                .load("local s, w, wave, sample, head, ink = ... s:wave(490, 40, w, 30, wave, ink, sample, head)")
                .into_function()
                .unwrap();
            f.call::<()>((ud, w, PadWave(wave.clone()), sample, head, ink.to_vec())).unwrap();
        });
        assert!(by_lua == by_op, "w {w}, {n} columns, sample {sample}, head {head:?}");
        if w > 3 {
            assert!(by_op.iter().any(|p| p[..3] != [10, 20, 30]), "something drawn: w {w}");
        }
    }
}

#[test]
fn a_pads_wave_still_reads_as_its_numbers() {
    let lua = mlua::Lua::new();
    let f = lua
        .load("local w = ... local n = 0 for _ in ipairs(w) do n = n + 1 end return #w, w[1], w[2], w[4], w[5], w[0], w.x, n")
        .into_function()
        .unwrap();
    let wave = PadWave(Arc::new(vec![(-0.5, 0.25), (-1.0, 1.0)]));
    let got: (usize, f32, f32, f32, Option<f32>, Option<f32>, Option<f32>, usize) = f.call(wave).unwrap();
    assert_eq!(got, (4, -0.5, 0.25, 1.0, None, None, None, 4));
}
