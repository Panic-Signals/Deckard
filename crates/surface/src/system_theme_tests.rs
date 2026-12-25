use crate::system_theme::{Palette, from_portal, parse_omarchy};
use crate::{Surface, tests_support::view};

const OMARCHY: &str = r##"mode = "dark"

# The theme's accent.
accent = "#7d82d9"
selection = "#252e56"
background = "#060B1E"
foreground = "#ffcead"
red = "#ED5B5A"
cyan = "#a3bfd1"
"##;

#[test]
fn an_omarchy_palette_is_read_with_its_hashes() {
    let p = parse_omarchy(OMARCHY).expect("a palette");
    assert!(p.dark);
    assert_eq!(p.source, "omarchy");
    assert_eq!(p.background(), [0x06, 0x0b, 0x1e]);
    assert_eq!(p.foreground(), [0xff, 0xce, 0xad]);
    assert_eq!(p.get("accent"), Some([0x7d, 0x82, 0xd9]));
    assert_eq!(p.get("red"), Some([0xed, 0x5b, 0x5a]));
    assert_eq!(p.get("comment"), None);
}

#[test]
fn an_omarchy_palette_needs_a_ground_and_text() {
    assert_eq!(parse_omarchy("accent = \"#7d82d9\"\nbackground = \"#000000\""), None);
    assert_eq!(parse_omarchy(""), None);
}

#[test]
fn an_omarchy_palette_without_a_mode_goes_by_its_ground() {
    let light = parse_omarchy("background = \"#fafafa\"\nforeground = \"#202020\"").unwrap();
    assert!(!light.dark);
    // No accent: Maschine's.
    assert_eq!(light.get("accent"), Some([0xff, 0xa5, 0x2a]));
}

#[test]
fn the_portal_gives_dark_or_light_and_its_accent() {
    assert_eq!(from_portal(0, None), None, "no preference and no accent: nothing to follow");
    let dark = from_portal(1, Some([0.2, 0.4, 1.0])).unwrap();
    assert!(dark.dark);
    assert_eq!(dark.get("accent"), Some([51, 102, 255]));
    let light = from_portal(2, None).unwrap();
    assert!(!light.dark);
    assert!(light.background()[0] > 200 && light.foreground()[0] < 60);
    // An accent outside 0..1 is the portal's "unset".
    assert_eq!(from_portal(1, Some([-1.0, -1.0, -1.0])).unwrap().get("accent"), Some([0xff, 0xa5, 0x2a]));
}

/// The desktop palette is shared: tests that set it take turns.
static PALETTE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn the_system_theme_draws_with_the_desktop_colours_and_follows_them() {
    let _turn = PALETTE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::system_theme::set(None);
    let (mut s, v) = (Surface::new(), view());
    s.set_theme("system");
    assert_eq!((s.theme(), s.error()), ("system", None));
    assert_eq!(s.draw_picture(&v).background, [0, 0, 0], "no desktop colours: Maschine's black");

    crate::system_theme::set(parse_omarchy(OMARCHY));
    assert!(s.poll(std::time::Instant::now()), "new desktop colours load the theme again");
    assert_eq!(s.draw_picture(&v).background, [0x06, 0x0b, 0x1e]);
    assert_eq!(s.rgb("accent"), Some([0x7d, 0x82, 0xd9]));

    let light = Palette {
        dark: false,
        colors: vec![("background".into(), [250, 250, 250]), ("foreground".into(), [20, 20, 20]), ("accent".into(), [0, 120, 215])],
        source: "portal",
    };
    crate::system_theme::set(Some(light));
    // poll() looks at most twice a second.
    assert!(s.poll(std::time::Instant::now() + std::time::Duration::from_secs(1)));
    assert_eq!(s.draw_picture(&v).background, [250, 250, 250]);
    crate::system_theme::set(None);
}

/// The theme's `palette_text`, as the pages write coloured names with it.
fn palette_text(s: &Surface) -> Vec<[u8; 3]> {
    let lua = &s.run.as_ref().expect("scripts loaded").lua;
    let theme: mlua::Table = lua.named_registry_value("deckard.theme").unwrap();
    let list: mlua::Table = theme.get("palette_text").unwrap();
    list.sequence_values::<Vec<u8>>()
        .map(|c| {
            let c = c.unwrap();
            [c[0], c[1], c[2]]
        })
        .collect()
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let y = |c: [u8; 3]| {
        let ch = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * ch(c[0]) + 0.7152 * ch(c[1]) + 0.0722 * ch(c[2])
    };
    let (x, z) = (y(a), y(b));
    (x.max(z) + 0.05) / (x.min(z) + 0.05)
}

/// Catppuccin Latte's ground, text and colours.
const LATTE: &str = r##"mode = "light"
background = "#eff1f5"
foreground = "#4c4f69"
red = "#d20f39"
orange = "#d84e2b"
yellow = "#df8e1d"
green = "#40a02b"
cyan = "#179299"
blue = "#1e66f5"
magenta = "#ea76cb"
"##;

#[test]
fn coloured_names_take_the_desktop_themes_own_hues_on_a_light_screen() {
    let _turn = PALETTE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let (mut s, _) = (Surface::new(), view());
    crate::system_theme::set(parse_omarchy(LATTE));
    s.set_theme("system");
    assert_eq!(s.error(), None);
    let text = palette_text(&s);
    let bg = [0xef, 0xf1, 0xf5];
    assert_eq!(text.len(), 17);
    for (i, c) in text.iter().enumerate() {
        assert!(contrast(*c, bg) >= 4.5, "colour {i} {c:?} reads on Latte");
    }
    // Maschine's yellow (5) is Latte's yellow, deepened; its green (7) Latte's green.
    let hue = |c: [u8; 3]| c[0] as i32 - c[2] as i32;
    assert!(hue(text[4]) > 100, "a yellow still: {:?}", text[4]);
    assert!(text[6][1] > text[6][0] && text[6][1] > text[6][2], "a green still: {:?}", text[6]);
    // White writes as the text colour.
    assert_eq!(text[16], [0x4c, 0x4f, 0x69]);

    // A dark screen keeps Maschine's.
    crate::system_theme::set(parse_omarchy(OMARCHY));
    assert!(s.poll(std::time::Instant::now() + std::time::Duration::from_secs(1)));
    assert_eq!(palette_text(&s)[4], [0xff, 0xff, 0x19]);
    crate::system_theme::set(None);
}
