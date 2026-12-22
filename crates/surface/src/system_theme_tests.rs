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

/// One test sets the shared palette, so tests running at once don't race over it.
#[test]
fn the_system_theme_draws_with_the_desktop_colours_and_follows_them() {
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
