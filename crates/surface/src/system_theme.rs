//! The desktop's own colours, for the System theme (`themes/system.lua`) and the
//! window's System look.
//!
//! Where they come from, first that has them:
//! - **Omarchy**: the current theme's whole palette, `colors.toml` in
//!   `$XDG_STATE_HOME/omarchy/current/theme/` (`~/.local/state/…`), which Omarchy
//!   rewrites on every theme switch.
//! - **The desktop portal** (Linux): dark or light (`color-scheme`) and the accent
//!   colour (`accent-color`), which GNOME, KDE and others publish.
//!
//! A thread reads them once a second, so a theme switch shows within a second or two
//! and nothing on the UI thread waits on a file or D-Bus. Nothing found: `None`, and
//! the System theme draws as Maschine.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

/// The colours a desktop gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Palette {
    /// A dark theme (light text on a dark ground).
    pub dark: bool,
    /// Named colours, in the order found: always `background`, `foreground` and
    /// `accent`; from Omarchy also `selection`, `muted`, `red`, `green`, `cyan`, ….
    pub colors: Vec<(String, [u8; 3])>,
    /// Where they came from: `"omarchy"` or `"portal"`.
    pub source: &'static str,
}

impl Palette {
    /// Colour `name`, if the desktop gave one.
    pub fn get(&self, name: &str) -> Option<[u8; 3]> {
        self.colors.iter().find(|(n, _)| n == name).map(|(_, c)| *c)
    }

    /// The window's ground.
    pub fn background(&self) -> [u8; 3] {
        self.get("background").unwrap_or(if self.dark { DARK_GROUND } else { LIGHT_GROUND })
    }

    /// Text.
    pub fn foreground(&self) -> [u8; 3] {
        self.get("foreground").unwrap_or(if self.dark { DARK_TEXT } else { LIGHT_TEXT })
    }
}

const DARK_GROUND: [u8; 3] = [0x14, 0x14, 0x16];
const DARK_TEXT: [u8; 3] = [0xee, 0xee, 0xee];
const LIGHT_GROUND: [u8; 3] = [0xf4, 0xf4, 0xf2];
const LIGHT_TEXT: [u8; 3] = [0x1c, 0x1c, 0x1e];
/// The Maschine theme's accent, when the desktop gives none.
const ACCENT: [u8; 3] = [0xff, 0xa5, 0x2a];

/// An Omarchy theme's `colors.toml`: `name = "#rrggbb"` lines and `mode = "dark"`.
/// `None` without both a background and a foreground.
pub fn parse_omarchy(text: &str) -> Option<Palette> {
    let mut colors = Vec::new();
    let mut mode = None;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        let key = key.trim();
        let value = value.trim();
        // A quoted value ends at its closing quote; a bare one at a space or a comment.
        let value = match value.chars().next() {
            Some(q @ ('"' | '\'')) => value[1..].split(q).next().unwrap_or(""),
            _ => value.split([' ', '\t']).next().unwrap_or(""),
        };
        if key == "mode" {
            mode = Some(value.eq_ignore_ascii_case("dark"));
        } else if let Some(rgb) = hex(value)
            && !key.is_empty()
            && !colors.iter().any(|(n, _): &(String, [u8; 3])| n == key)
        {
            colors.push((key.to_string(), rgb));
        }
    }
    let has = |n: &str| colors.iter().any(|(k, _)| k == n);
    if !has("background") || !has("foreground") {
        return None;
    }
    if !has("accent") {
        colors.push(("accent".to_string(), ACCENT));
    }
    let background = colors.iter().find(|(k, _)| k == "background").map(|(_, c)| *c).unwrap_or(DARK_GROUND);
    let dark = mode.unwrap_or_else(|| luma(background) < 128.0);
    Some(Palette { dark, colors, source: "omarchy" })
}

/// The portal's `color-scheme` (0 no preference, 1 dark, 2 light) and
/// `accent-color` (each channel 0..1; outside that, unset). `None` when the desktop
/// states neither.
pub fn from_portal(scheme: u32, accent: Option<[f64; 3]>) -> Option<Palette> {
    let accent = accent.filter(|c| c.iter().all(|v| (0.0..=1.0).contains(v))).map(|c| c.map(|v| (v * 255.0).round() as u8));
    if scheme != 1 && scheme != 2 && accent.is_none() {
        return None;
    }
    let dark = scheme != 2;
    let (ground, text) = if dark { (DARK_GROUND, DARK_TEXT) } else { (LIGHT_GROUND, LIGHT_TEXT) };
    let colors =
        vec![("background".to_string(), ground), ("foreground".to_string(), text), ("accent".to_string(), accent.unwrap_or(ACCENT))];
    Some(Palette { dark, colors, source: "portal" })
}

/// `#rrggbb` (or `rrggbb`) as RGB.
fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

fn luma(c: [u8; 3]) -> f32 {
    0.2126 * f32::from(c[0]) + 0.7152 * f32::from(c[1]) + 0.0722 * f32::from(c[2])
}

/// Omarchy's current palette file.
pub fn omarchy_file() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("omarchy/current/theme/colors.toml"))
}

struct Shared {
    palette: Mutex<Option<Arc<Palette>>>,
    generation: AtomicU64,
}

fn shared() -> &'static Shared {
    static SHARED: OnceLock<Shared> = OnceLock::new();
    SHARED.get_or_init(|| {
        let s = Shared { palette: Mutex::new(None), generation: AtomicU64::new(0) };
        if !cfg!(test) {
            // The first read happens here, so the first frame already has the colours.
            *s.palette.lock().unwrap_or_else(|e| e.into_inner()) = read(&mut Reader::default()).map(Arc::new);
            let _ = std::thread::Builder::new().name("system-theme".into()).spawn(watch);
        }
        s
    })
}

/// The desktop's colours as last read; `None` when it gives none.
pub fn current() -> Option<Arc<Palette>> {
    shared().palette.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Goes up each time the desktop's colours change.
pub fn generation() -> u64 {
    shared().generation.load(Ordering::Relaxed)
}

/// Set the colours by hand (tests).
pub fn set(palette: Option<Palette>) {
    let s = shared();
    *s.palette.lock().unwrap_or_else(|e| e.into_inner()) = palette.map(Arc::new);
    s.generation.fetch_add(1, Ordering::Relaxed);
}

fn watch() {
    let mut reader = Reader::default();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let next = read(&mut reader);
        let s = shared();
        let mut held = s.palette.lock().unwrap_or_else(|e| e.into_inner());
        if held.as_deref() != next.as_ref() {
            *held = next.map(Arc::new);
            s.generation.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// What a read keeps between reads: the portal's connection.
#[derive(Default)]
struct Reader {
    #[cfg(target_os = "linux")]
    portal: Option<portal::Portal>,
}

fn read(reader: &mut Reader) -> Option<Palette> {
    if let Some(p) = omarchy_file().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| parse_omarchy(&t)) {
        return Some(p);
    }
    #[cfg(target_os = "linux")]
    {
        if reader.portal.is_none() {
            reader.portal = portal::Portal::connect();
        }
        let (scheme, accent) = reader.portal.as_ref()?.read();
        from_portal(scheme, accent)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = reader;
        None
    }
}

#[cfg(target_os = "linux")]
mod portal {
    use zbus::blocking::{Connection, Proxy};
    use zbus::zvariant::OwnedValue;

    /// The XDG desktop portal's Settings interface on the session bus.
    pub struct Portal {
        proxy: Proxy<'static>,
    }

    impl Portal {
        pub fn connect() -> Option<Portal> {
            let conn = Connection::session().ok()?;
            let proxy = Proxy::new_owned(
                conn,
                "org.freedesktop.portal.Desktop".to_string(),
                "/org/freedesktop/portal/desktop".to_string(),
                "org.freedesktop.portal.Settings".to_string(),
            )
            .ok()?;
            Some(Portal { proxy })
        }

        /// `color-scheme` (0 when unset) and `accent-color`.
        pub fn read(&self) -> (u32, Option<[f64; 3]>) {
            let scheme = self.one("color-scheme").and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            let accent = self.one("accent-color").and_then(|v| <(f64, f64, f64)>::try_from(v).ok()).map(|(r, g, b)| [r, g, b]);
            (scheme, accent)
        }

        fn one(&self, key: &str) -> Option<OwnedValue> {
            self.proxy.call("ReadOne", &("org.freedesktop.appearance", key)).ok()
        }
    }
}
