//! LED self-test: cycle through every button, pad, and touch-strip segment LED.
//!
//! # Usage
//!
//!   cargo run -p deckard-mikro --example mikro-led-check
//!
//! Watch all 39 button LEDs cycle dim → bright → off, then all 16 pad LEDs cycle
//! through the 17 colours, then the 25 touch-strip segments sweep left to right.
//! The screen shows a progress indicator. Everything goes dark on exit.

use deckard_mikro::{
    Mikro, Screen,
    leds::{colour, Leds, BACKLIGHT, DIM, ON, OFF, SHADE_BRIGHT, SHADE_DIM, BUTTON_LEDS},
};
use std::{thread, time::Duration};

const STEP_MS: u64 = 60;

fn main() {
    let mut mikro = Mikro::open().unwrap_or_else(|e| {
        eprintln!("error: {e}");
        std::process::exit(1);
    });

    println!("Maschine Mikro MK3 LED self-test");

    // ---- 1. Button LEDs: dim → bright → off, one at a time ----------------
    println!("  buttons …");
    for (i, name) in BUTTON_LEDS.iter().enumerate() {
        for &level in &[DIM, ON, BACKLIGHT] {
            let mut leds = Leds::blank();
            leds.button(name, level);

            // Screen: show which button index we're on (column progress bar)
            let mut screen = Screen::new();
            let filled = (i * 128) / BUTTON_LEDS.len();
            screen.rect(0, 0, 10, filled, true);       // top progress bar
            write_label(&mut screen, 14, 0, name);
            mikro.write_screen(&screen).unwrap();

            mikro.show(&leds).unwrap();
            thread::sleep(Duration::from_millis(STEP_MS));
        }
    }

    // ---- 2. Pad LEDs: cycle all 17 colours at both shades ------------------
    println!("  pads …");
    for pad in 1..=16usize {
        for pal in 0i64..=16 {
            for &shade in &[SHADE_DIM, SHADE_BRIGHT] {
                let mut leds = Leds::default();
                leds.pad(pad, colour(pal, shade));

                let mut screen = Screen::new();
                write_label(&mut screen, 14, 0, &format!("pad {pad:2} colour {pal:2}"));
                mikro.write_screen(&screen).unwrap();

                mikro.show(&leds).unwrap();
                thread::sleep(Duration::from_millis(STEP_MS / 2));
            }
        }
        // Brief all-off between pads
        mikro.show(&Leds::default()).unwrap();
        thread::sleep(Duration::from_millis(STEP_MS / 4));
    }

    // ---- 3. Touch-strip LEDs: sweep left → right at three levels -----------
    println!("  strip …");
    for &level in &[DIM, ON, OFF] {
        for seg in 0..25usize {
            let mut leds = Leds::default();
            leds.strip_segment(seg, level);

            let mut screen = Screen::new();
            let col = seg * 128 / 25;
            screen.rect(28, col.saturating_sub(2), 8, 5, true);
            write_label(&mut screen, 40, 0, &format!("strip seg {seg:2}  level {level:#04x}"));
            mikro.write_screen(&screen).unwrap();

            mikro.show(&leds).unwrap();
            thread::sleep(Duration::from_millis(STEP_MS));
        }
    }

    // ---- 4. All dark + blank screen ----------------------------------------
    println!("  done — clearing");
    mikro.dark().unwrap();
    mikro.write_screen(&Screen::new()).unwrap();
    println!("OK");
}

/// Render a text string into the screen at (row, col) using a minimal 4×6 pixel font.
/// Only printable ASCII; unknown characters become a small block.
fn write_label(screen: &mut Screen, row: usize, col: usize, text: &str) {
    let mut x = col;
    for ch in text.chars().take(32) {
        let glyph = glyph(ch);
        for (dr, bits) in glyph.iter().enumerate() {
            for dc in 0..4usize {
                let lit = (bits >> (3 - dc)) & 1 == 1;
                let r = row + dr;
                let c = x + dc;
                if r < 64 && c < 128 {
                    screen.set(r, c, lit);
                }
            }
        }
        x += 5; // 4 px glyph + 1 px gap
        if x + 4 > 128 {
            break;
        }
    }
}

/// 4-wide × 6-tall minimal bitmap font for status labels.
/// Each entry is 6 bytes; each byte's low 4 bits = one row (MSB = leftmost pixel).
fn glyph(ch: char) -> [u8; 6] {
    match ch {
        ' '       => [0x0, 0x0, 0x0, 0x0, 0x0, 0x0],
        'a'|'A'   => [0x6, 0x9, 0xf, 0x9, 0x9, 0x0],
        'b'|'B'   => [0xe, 0x9, 0xe, 0x9, 0xe, 0x0],
        'c'|'C'   => [0x6, 0x9, 0x8, 0x9, 0x6, 0x0],
        'd'|'D'   => [0xe, 0x9, 0x9, 0x9, 0xe, 0x0],
        'e'|'E'   => [0xf, 0x8, 0xe, 0x8, 0xf, 0x0],
        'f'|'F'   => [0xf, 0x8, 0xe, 0x8, 0x8, 0x0],
        'g'|'G'   => [0x6, 0x8, 0xb, 0x9, 0x6, 0x0],
        'h'|'H'   => [0x9, 0x9, 0xf, 0x9, 0x9, 0x0],
        'i'|'I'   => [0xf, 0x2, 0x2, 0x2, 0xf, 0x0],
        'k'|'K'   => [0x9, 0xa, 0xc, 0xa, 0x9, 0x0],
        'l'|'L'   => [0x8, 0x8, 0x8, 0x8, 0xf, 0x0],
        'm'|'M'   => [0x9, 0xf, 0xf, 0x9, 0x9, 0x0],
        'n'|'N'   => [0x9, 0xd, 0xb, 0x9, 0x9, 0x0],
        'o'|'O'   => [0x6, 0x9, 0x9, 0x9, 0x6, 0x0],
        'p'|'P'   => [0xe, 0x9, 0xe, 0x8, 0x8, 0x0],
        'r'|'R'   => [0xe, 0x9, 0xe, 0xa, 0x9, 0x0],
        's'|'S'   => [0x7, 0x8, 0x6, 0x1, 0xe, 0x0],
        't'|'T'   => [0xf, 0x2, 0x2, 0x2, 0x2, 0x0],
        'u'|'U'   => [0x9, 0x9, 0x9, 0x9, 0x6, 0x0],
        'v'|'V'   => [0x9, 0x9, 0x9, 0x6, 0x6, 0x0],
        'w'|'W'   => [0x9, 0x9, 0xf, 0xf, 0x9, 0x0],
        'x'|'X'   => [0x9, 0x6, 0x6, 0x6, 0x9, 0x0],
        'y'|'Y'   => [0x9, 0x9, 0x6, 0x2, 0x2, 0x0],
        'z'|'Z'   => [0xf, 0x1, 0x6, 0x8, 0xf, 0x0],
        '0'       => [0x6, 0xb, 0xd, 0x9, 0x6, 0x0],
        '1'       => [0x2, 0x6, 0x2, 0x2, 0x7, 0x0],
        '2'       => [0x6, 0x1, 0x6, 0x8, 0xf, 0x0],
        '3'       => [0x6, 0x1, 0x6, 0x1, 0x6, 0x0],
        '4'       => [0x9, 0x9, 0xf, 0x1, 0x1, 0x0],
        '5'       => [0xf, 0x8, 0xe, 0x1, 0xe, 0x0],
        '6'       => [0x6, 0x8, 0xe, 0x9, 0x6, 0x0],
        '7'       => [0xf, 0x1, 0x2, 0x4, 0x4, 0x0],
        '8'       => [0x6, 0x9, 0x6, 0x9, 0x6, 0x0],
        '9'       => [0x6, 0x9, 0x7, 0x1, 0x6, 0x0],
        ':'       => [0x0, 0x2, 0x0, 0x2, 0x0, 0x0],
        '_'       => [0x0, 0x0, 0x0, 0x0, 0xf, 0x0],
        '-'       => [0x0, 0x0, 0xe, 0x0, 0x0, 0x0],
        '+'       => [0x0, 0x2, 0x7, 0x2, 0x0, 0x0],
        '#'       => [0xa, 0xf, 0xa, 0xf, 0xa, 0x0],
        _         => [0xf, 0xf, 0x9, 0xf, 0xf, 0x0], // unknown → filled square
    }
}
