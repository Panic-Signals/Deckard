//! The parity pair, rendered headless: `cargo test -p deckard --bin deckard --
//! --ignored mk3_parity_pair` writes the app panel and the served page showing
//! the same fixed frame to `$DECKARD_SHOTS` (else the temporary folder). The
//! pair is compared by eye on every visual change; the harness itself stays
//! green-or-ignored, never red.
//!
//! The frame is the `lit()` one the app shots use (strip colours, wheel dots
//! white, PLAY on, pads red/cyan/green), so the two halves share a source.
//! The page half needs a browser: `$DECKARD_CHROME`, the Playwright-cached
//! Chrome for Testing, or `google-chrome`/`chromium` on `PATH`.

use std::path::PathBuf;

use crate::mk3_sink::Mk3Sink;

/// The pair's names: the app half and the page half, same frame.
const PANEL_SHOT: &str = "pair-panel.png";
const WEB_SHOT: &str = "pair-web.png";

/// Where the pair goes: `$DECKARD_SHOTS`, else a folder of this process's own.
fn dir() -> PathBuf {
    let d = std::env::var_os("DECKARD_SHOTS")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join(format!("deckard-parity-{}", std::process::id())));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A headless Chrome: `$DECKARD_CHROME` first, then the Playwright cache, then
/// `PATH`. Panics with the fix when none exists — a harness without a browser
/// screenshots nothing, and silence would read as passing.
fn chrome() -> PathBuf {
    if let Some(path) = std::env::var_os("DECKARD_CHROME") {
        return PathBuf::from(path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        let mut cache = PathBuf::from(home);
        cache.push("Library/Caches/ms-playwright");
        if let Ok(entries) = std::fs::read_dir(&cache) {
            let mut versions: Vec<_> = entries
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("chromium-")))
                .collect();
            versions.sort();
            for v in versions.iter().rev() {
                let app = v.join("chrome-mac-arm64/Google Chrome for Testing.app/Contents/MacOS/Google Chrome for Testing");
                if app.is_file() {
                    return app;
                }
            }
        }
    }
    for bin in ["google-chrome", "chromium", "chromium-browser"] {
        if let Ok(found) = std::process::Command::new("which").arg(bin).output() {
            if found.status.success() {
                let path = String::from_utf8_lossy(&found.stdout).trim().to_string();
                if !path.is_empty() {
                    return PathBuf::from(path);
                }
            }
        }
    }
    panic!("no headless Chrome: set DECKARD_CHROME or install one (playwright install chromium)");
}

/// The page half: the fixed frame through a paired server, screenshotted with
/// the token. The retained frame reaches a client that joins after the show,
/// so connect order never matters — only the frame does.
fn shoot_web(dir: &PathBuf, out: &crate::Mk3Out) -> PathBuf {
    let (mut server, port) = crate::mk3_server::Server::start_paired(Some(0)).expect("the paired server binds");
    let token = server.token().expect("a paired server has a token").to_string();
    server.show(out);
    let shot = dir.join(WEB_SHOT);
    let url = format!("http://127.0.0.1:{port}/?t={token}");
    let status = std::process::Command::new(chrome())
        .args([
            "--headless",
            "--disable-gpu",
            "--timeout=3000",
            &format!("--screenshot={}", shot.display()),
            "--window-size=1518,1382",
            &url,
        ])
        .status()
        .expect("the browser runs");
    assert!(status.success(), "the browser screenshots the page");
    drop(server);
    shot
}

/// The pair, same frame, same run: the app panel beside the served page.
/// Compared by eye; the asserts only pin that both halves exist.
#[test]
#[ignore = "writes pictures"]
fn mk3_parity_pair() {
    let out = crate::mk3_panel_shots::frame();
    crate::mk3_panel_shots::shot(PANEL_SHOT, crate::mk3_panel_shots::host(), None);
    let dir = dir();
    let web = shoot_web(&dir, &out);
    for name in [PANEL_SHOT, WEB_SHOT] {
        let path = dir.join(name);
        let size = std::fs::metadata(&path).expect("the pair is written").len();
        assert!(size > 0, "{name} is a picture, not an empty file");
    }
    println!("{}", web.display());
}
