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
/// else the external interface with the most channels (a video dock's speakers come up
/// beside the interface), else the Maschine+'s own.
pub fn choose_card(cards: &[(String, String, usize)], saved: Option<&str>) -> Option<String> {
    let matches = |want: &str| cards.iter().find(|(name, id, _)| deckard_engine::devices::card_matches(want, name, id));
    saved
        .and_then(matches)
        .or_else(|| cards.iter().rev().filter(|(_, id, _)| !BUILT_IN.contains(&id.as_str())).max_by_key(|(_, _, ch)| *ch))
        .or_else(|| matches(BUILT_IN_AUDIO))
        .map(|(name, _, _)| name.clone())
}

/// The input device after a change: the outputs' new interface when it records too,
/// else `pick`.
pub fn input_follows(output: Option<&str>, ins: &[Card], pick: Option<String>) -> Option<String> {
    output.filter(|o| ins.iter().any(|(n, _, _)| n == o)).map(String::from).or(pick)
}

/// A sound card: (name, ALSA id, channels).
type Card = (String, String, usize);

/// How often the sound cards are looked at, for an interface plugged in or pulled out.
const CARD_CHECK: Duration = Duration::from_secs(1);

/// The device to switch to after the cards went from `before` to `now`, as Maschine does:
/// an interface just plugged in; else, when the one in use (`current`, a name or ALSA
/// id) was pulled out, what [`choose_card`] picks with `saved`. `None`: stay.
pub fn after_change(before: &[Card], now: &[Card], current: Option<&str>, saved: Option<&str>) -> Option<String> {
    let matches = |list: &[Card], want: &str| list.iter().any(|(n, id, _)| deckard_engine::devices::card_matches(want, n, id));
    let arrived = now.iter().find(|(n, id, _)| !BUILT_IN.contains(&id.as_str()) && !before.iter().any(|(b, _, _)| b == n));
    let pick = match arrived {
        Some((n, _, _)) => Some(n.clone()),
        None if current.is_none_or(|c| !matches(now, c)) => choose_card(now, saved),
        None => None,
    };
    let in_use =
        |p: &String| current.is_some_and(|c| now.iter().any(|(n, id, _)| n == p && deckard_engine::devices::card_matches(c, n, id)));
    pick.filter(|p| !in_use(p))
}

/// Follows the sound cards while DECKARD runs: switches the output and input to an
/// interface plugged in, and back when the one in use is pulled out.
struct CardWatch {
    outs: Vec<Card>,
    ins: Vec<Card>,
    /// The devices the settings named at start-up, to go back to.
    saved_out: Option<String>,
    saved_in: Option<String>,
    at: Instant,
}

/// The cards present (not opened: channels unknown, 0).
fn present(cards: Vec<(String, String)>) -> Vec<Card> {
    cards.into_iter().map(|(n, id)| (n, id, 0)).collect()
}

impl CardWatch {
    fn new(saved_out: Option<String>, saved_in: Option<String>) -> CardWatch {
        use deckard_engine::devices::{input_cards_present, output_cards_present};
        CardWatch { outs: present(output_cards_present()), ins: present(input_cards_present()), saved_out, saved_in, at: Instant::now() }
    }

    fn check(&mut self, app: &mut App) {
        use deckard_engine::devices::{input_cards_present, output_cards_present};
        if self.at.elapsed() < CARD_CHECK {
            return;
        }
        self.at = Instant::now();
        let (outs, ins) = (present(output_cards_present()), present(input_cards_present()));
        if outs == self.outs && ins == self.ins {
            return;
        }
        let out = after_change(&self.outs, &outs, app.settings.output_device.as_deref(), self.saved_out.as_deref());
        if let Some(d) = &out {
            app.settings.set_output_device(Some(d.clone()));
            app.restart_output();
            app.status = format!("audio: {d}");
        }
        let input = input_follows(
            out.as_deref(),
            &ins,
            after_change(&self.ins, &ins, app.settings.input_device.as_deref(), self.saved_in.as_deref()),
        );
        if let Some(d) = input.filter(|d| app.settings.input_device.as_ref() != Some(d)) {
            app.settings.set_input_device(Some(d));
            app.recorder.release_input();
        }
        // The Settings page lists them again.
        (app.outputs, app.inputs) = (None, None);
        app.channel_names.clear();
        (self.outs, self.ins) = (outs, ins);
    }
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
    // (The menu commands, which the controller's FILE page asks for, and the answers to
    // the unsaved-changes question are the window's to run: here, the loop's.)
    let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
        app.wifi.poll();
        app.ssh.poll();
        app.background(ui.ctx());
        app.menu_frame(ui.ctx());
    });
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
        // (Settings ▸ WI-FI: the Maschine+'s own network, which only the appliance sets.)
        wifi: crate::wifi::Wifi::from_system(),
        ssh: crate::ssh::Ssh::from_system(std::env::var_os("HOME").map(PathBuf::from)),
        file_server: crate::file_server::FileServer::from_system(),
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
    // (On again if it was on when the Maschine+ was switched off; and SSH as it is.)
    if app.settings.file_server {
        app.file_server.set(true);
    }
    app.ssh.refresh();
    let mut cards = CardWatch::new(app.settings.output_device.clone(), app.settings.input_device.clone());
    app.settings.output_device = choose_card(&deckard_engine::devices::output_card_ids(), app.settings.output_device.as_deref());
    app.settings.input_device = choose_card(&deckard_engine::devices::input_card_ids(), app.settings.input_device.as_deref());
    app.boot =
        Some(Boot::new(crate::boot::all_steps(None).into_iter().filter(|s| !matches!(s, Step::Settings | Step::UpdateCheck)).collect()));
    app.boot_to_end();
    app.boot = None;
    let ctx = egui::Context::default();
    while step(&mut app, &ctx, &STOP) {
        cards.check(&mut app);
    }
    eframe::App::on_exit(&mut app);
}

#[cfg(test)]
#[path = "appliance_tests.rs"]
mod tests;
