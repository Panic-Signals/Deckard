use crate::icon::Style;
use crate::web_icon::{SIZES, pixels, png};

/// A home screen shows black where an icon is transparent, and cuts its own corners.
#[test]
fn the_icon_fills_its_square_opaque() {
    for style in Style::ALL {
        let px = pixels(style, 180);
        assert_eq!(px.len(), 180 * 180);
        assert!(px.iter().all(|p| p[3] == 255), "{style:?}: opaque everywhere");
    }
    // The television's tile reaches the edges: the middle of each side is the tile, not the
    // margin the app icon leaves round it.
    let px = pixels(Style::Television, 180);
    let app = crate::icon::icon(180);
    assert_eq!(app[90][3], 0, "the app icon has a margin above its tile");
    assert_ne!(px[90 * 180 + 90], [0x10, 0x10, 0x10, 255], "the picture is in the middle");
}

#[test]
fn each_size_is_served_as_a_png_and_nothing_else_is() {
    for size in SIZES {
        let bytes = png(&format!("/icon-{size}.png")).expect("an icon");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        assert_eq!(width as usize, size);
    }
    for path in ["/icon-64.png", "/icon-.png", "/icon-180.jpg", "/", "/manifest.webmanifest"] {
        assert!(png(path).is_none(), "{path}");
    }
}

/// Without these a home screen shows a screenshot of the page, and Android offers no install.
#[test]
fn the_pages_and_the_manifest_name_the_icon() {
    for html in
        [include_str!("../assets/mk3/index.html"), include_str!("../assets/jam/index.html"), include_str!("../assets/both/both.html")]
    {
        assert!(html.contains(r#"<link rel="apple-touch-icon" href="/icon-180.png">"#), "iOS's home screen icon");
    }
    let manifest: serde_json::Value = serde_json::from_str(include_str!("../assets/manifest.webmanifest")).expect("a manifest");
    let icons = manifest["icons"].as_array().expect("icons");
    for icon in icons {
        let src = icon["src"].as_str().expect("src");
        assert!(png(src).is_some(), "{src} is served");
    }
    assert!(icons.len() >= 2);
}

/// iOS has no fullscreen a page can ask for, so the page says where the chrome-free route is:
/// only there, only in a browser, only in the top document, and not again once closed.
#[test]
fn the_touch_script_points_ios_at_the_home_screen() {
    let script = include_str!("../assets/touch.js");
    assert!(script.contains("Add to Home Screen"));
    let hint = script.split("function homeScreenHint()").nth(1).expect("the hint");
    for needed in ["appleTouch()", "navigator.standalone", "window.top !== window.self", "localStorage"] {
        assert!(hint.contains(needed), "{needed}");
    }
}
