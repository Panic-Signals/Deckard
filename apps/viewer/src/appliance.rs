//! DECKARD as an appliance (`--appliance`, the Maschine+ image): no window. The app's
//! frame without drawing (`App::background`) runs in a loop of its own, and everything is
//! played from the controller: its pads, knobs and screens.
//!
//! Where things are comes from the environment the image's service sets:
//! `DECKARD_SETTINGS` (as on the desktop), `DECKARD_USER_DIR` (Maschine's user folder on
//! the SD card) and `DECKARD_CONTENT` (`:`-separated folders holding NI libraries).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;

use crate::App;
use crate::boot::{Boot, Step};

/// One frame of the loop: about 60 a second, as the window's.
const FRAME: Duration = Duration::from_millis(16);

/// The SD card's NI folder and the unit's own (its `ni` partition, mounted read-only).
const DEFAULT_CONTENT: &str = "/run/media/mmcblk0p1/Native Instruments:/ni/content/Native Instruments";
const DEFAULT_USER_DIR: &str = "/run/media/mmcblk0p1/Native Instruments/Maschine 3";

/// Folders under an NI content folder that aren't libraries.
const NOT_LIBRARIES: [&str; 7] = ["Maschine 3", "Maschine 2", "Maschine Resources", "NTKDaemon", "VST", "User Content", "Downloads"];

/// ALSA ids of the Maschine+'s own cards: its audio interface, and its USB gadget.
const BUILT_IN: [&str; 2] = ["Plus", "MAS"];
const BUILT_IN_AUDIO: &str = "Plus";

/// Where the appliance keeps and finds things.
pub struct ApplianceEnv {
    pub settings_dir: Option<PathBuf>,
    pub user_dir: PathBuf,
    pub content_roots: Vec<PathBuf>,
}

pub fn from_env() -> ApplianceEnv {
    let var = |name: &str, default: &str| std::env::var_os(name).unwrap_or_else(|| default.into());
    ApplianceEnv {
        settings_dir: crate::menu::settings_dir(),
        user_dir: PathBuf::from(var("DECKARD_USER_DIR", DEFAULT_USER_DIR)),
        content_roots: std::env::split_paths(&var("DECKARD_CONTENT", DEFAULT_CONTENT)).collect(),
    }
}

/// The library folders under `roots` (each product's own folder), sorted; a root that
/// isn't there (no SD card) gives none.
pub fn content_folders(roots: &[PathBuf]) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = roots
        .iter()
        .filter_map(|r| std::fs::read_dir(r).ok())
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|e| !NOT_LIBRARIES.iter().any(|n| e.file_name() == *n))
        .map(|e| e.path())
        .collect();
    found.sort();
    found
}

/// The first start's settings: a short audio buffer and the libraries found. Written only
/// when there are no settings yet, so nothing the user changed is ever replaced.
pub fn seed_settings(dir: &Path, folders: &[PathBuf]) -> std::io::Result<bool> {
    let file = dir.join("settings.txt");
    if file.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(dir)?;
    let mut text = String::from("buffer_frames = 128\n");
    for f in folders {
        text.push_str(&format!("library_folder = {}\n", f.display()));
    }
    std::fs::write(file, text)?;
    Ok(true)
}

/// The sound card to use, from (name, ALSA id, channels): the saved one if it's connected,
/// else an external interface, else the Maschine+'s own.
pub fn choose_card(cards: &[(String, String, usize)], saved: Option<&str>) -> Option<String> {
    let matches = |want: &str| cards.iter().find(|(name, id, _)| deckard_engine::devices::card_matches(want, name, id));
    saved
        .and_then(matches)
        .or_else(|| cards.iter().find(|(_, id, _)| !BUILT_IN.contains(&id.as_str())))
        .or_else(|| matches(BUILT_IN_AUDIO))
        .map(|(name, _, _)| name.clone())
}

static STOP: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
extern "C" fn on_signal(_: libc::c_int) {
    STOP.store(true, Ordering::SeqCst);
}

/// SIGTERM (power-off) and SIGINT end the loop, so the session is kept on the way out.
fn catch_signals() {
    #[cfg(unix)]
    // SAFETY: the handler only stores to an atomic, which is async-signal-safe.
    unsafe {
        libc::signal(libc::SIGTERM, on_signal as *const () as libc::sighandler_t);
        libc::signal(libc::SIGINT, on_signal as *const () as libc::sighandler_t);
    }
}

/// One frame: the app's work without drawing, then a wait for the next. Whether to go on.
fn step(app: &mut App, ctx: &egui::Context, stop: &AtomicBool) -> bool {
    let start = Instant::now();
    // Nothing is drawn: the output, textures included, is let go of unused.
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| app.background(ui.ctx()));
    out.textures_delta.clear();
    if stop.load(Ordering::SeqCst) {
        return false;
    }
    std::thread::sleep(FRAME.saturating_sub(start.elapsed()));
    !stop.load(Ordering::SeqCst)
}

/// Run DECKARD windowless until it's told to stop.
pub fn run() {
    catch_signals();
    let env = from_env();
    if let Some(dir) = &env.settings_dir
        && let Err(e) = seed_settings(dir, &content_folders(&env.content_roots))
    {
        eprintln!("settings: {e}");
    }
    let mut app = App {
        midi_devices: crate::midi_devices::MidiDevices::new(env.settings_dir.as_ref().map(|d| d.join("controller"))),
        scripts: std::env::var_os("DECKARD_SCRIPTS").map(PathBuf::from),
        model: "M3".into(),
        user_dir_override: Some(env.user_dir),
        show_controller: false,
        meter_inputs: true,
        follow: true,
        grid: crate::PPQ / 4,
        prop_set: 1,
        scale: (60, 0, 0),
        scale_group: None,
        ..Default::default()
    };
    // Settings first, then the sound card picked for this start (not saved: a device
    // chosen in Settings wins), then the rest of startup.
    app.boot = Some(Boot::new(vec![Step::Settings]));
    app.boot_to_end();
    app.settings.output_device = choose_card(&deckard_engine::devices::output_card_ids(), app.settings.output_device.as_deref());
    app.settings.input_device = choose_card(&deckard_engine::devices::input_card_ids(), app.settings.input_device.as_deref());
    app.boot =
        Some(Boot::new(crate::boot::all_steps(None).into_iter().filter(|s| !matches!(s, Step::Settings | Step::UpdateCheck)).collect()));
    app.boot_to_end();
    app.boot = None;
    let ctx = egui::Context::default();
    while step(&mut app, &ctx, &STOP) {}
    eframe::App::on_exit(&mut app);
}

#[cfg(test)]
#[path = "appliance_tests.rs"]
mod tests;
