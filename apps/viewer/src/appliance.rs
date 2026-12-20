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

/// The stick's NI folder, the SD card's and the unit's own (its `ni` partition, mounted read-only).
const DEFAULT_CONTENT: &str =
    "/data/deckard/files/Native Instruments:/run/media/mmcblk0p1/Native Instruments:/ni/content/Native Instruments";
const DEFAULT_USER_DIR: &str = "/run/media/mmcblk0p1/Native Instruments/Maschine 3";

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

/// The library folders `listed` that aren't the card's own (those are found as installed
/// libraries: `deckard_ni_content::folders`).
pub fn not_on_the_card(roots: &[PathBuf], listed: &[PathBuf]) -> Vec<PathBuf> {
    listed.iter().filter(|f| !f.parent().is_some_and(|p| roots.iter().any(|r| r == p))).cloned().collect()
}

impl App {
    /// The window's frame loads an opened project's plug-ins, and starts its engine, two
    /// frames after it opens (src/main.rs); here, the loop does. (Without it the pads
    /// had no engine for the project until PLAY.)
    fn preload_tick(&mut self) {
        if !self.preload_plugins {
            return;
        }
        if self.frames_drawn >= 2 {
            self.preload_plugins = false;
            self.load_plugins();
        } else {
            self.frames_drawn += 1;
        }
    }

    /// What the window's frame takes in each time it's drawn, without drawing: the notes
    /// recorded from the pads, the plug-ins a scan found, and finished exports and bounces.
    fn take_in(&mut self) {
        self.follow_played_zone();
        self.update_waveform();
        self.poll_recorded();
        self.catalog.poll();
        self.poll_export();
        self.poll_bounce();
        if self.lock_morph.is_some() {
            let tick = self.playhead().map(|h| h.position);
            self.lock_tick(crate::lock::clock(), tick);
        }
        // (The focused group plays live; the others may render ahead.)
        if let Some(Ok(out)) = &self.output {
            out.set_focus(Some(self.group));
        }
    }

    /// The card's libraries, found again (at a start, and when a desktop's sync asks):
    /// each library folder on the card is an installed library, with the card's pictures.
    /// An earlier version listed them in the settings: those leave them.
    pub(crate) fn rescan_card_libraries(&mut self) {
        let kept = not_on_the_card(&from_env().content_roots, &self.settings.library_folders);
        if kept != self.settings.library_folders {
            self.settings.library_folders = kept;
            self.settings.save();
        }
        self.refresh_native_libraries(true);
    }
}

/// The samples desktops sent (`mirrors` of any path), as the person's own in the browser:
/// each from the folder they share, not the path to it on the desktop.
pub(crate) fn sent_samples(mirrors: &[deckard_engine::library::Mirror]) -> Vec<deckard_library::user::Root> {
    let shared = |dir: &Path| {
        let mut dir = dir.to_path_buf();
        loop {
            let mut inside = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path());
            match (inside.next(), inside.next()) {
                (None, _) => return None,
                (Some(only), None) if only.is_dir() => dir = only,
                _ => return Some(dir),
            }
        }
    };
    let roots = mirrors.iter().filter(|m| m.prefix.is_empty()).filter_map(|m| shared(&m.to));
    roots.map(|path| deckard_library::user::Root { path, factory: false, product: None }).collect()
}

/// The first start's settings: a short audio buffer. Written only when there are no
/// settings yet, so nothing the user changed is ever replaced.
pub fn seed_settings(dir: &Path) -> std::io::Result<bool> {
    let file = dir.join("settings.txt");
    if file.exists() {
        return Ok(false);
    }
    std::fs::create_dir_all(dir)?;
    std::fs::write(file, "buffer_frames = 128\n")?;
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

/// Follows the sound cards while DECKARD runs: switches to an interface plugged in,
/// and back when the one in use is pulled out.
struct CardWatch {
    outs: Vec<Card>,
    /// The interface the settings named at start-up, to go back to.
    saved_out: Option<String>,
    at: Instant,
}

/// The cards present (not opened: channels unknown, 0).
fn present(cards: Vec<(String, String)>) -> Vec<Card> {
    cards.into_iter().map(|(n, id)| (n, id, 0)).collect()
}

impl CardWatch {
    fn new(saved_out: Option<String>) -> CardWatch {
        CardWatch { outs: present(deckard_engine::devices::output_cards_present()), saved_out, at: Instant::now() }
    }

    fn check(&mut self, app: &mut App) {
        if self.at.elapsed() < CARD_CHECK {
            return;
        }
        self.at = Instant::now();
        let outs = present(deckard_engine::devices::output_cards_present());
        if outs == self.outs {
            return;
        }
        // (The interface, its inputs with it.)
        if let Some(d) = after_change(&self.outs, &outs, app.settings.output_device.as_deref(), self.saved_out.as_deref()) {
            app.settings.set_output_device(Some(d.clone()));
            app.recorder.release_input();
            app.restart_output();
            app.status = format!("audio: {d}");
        }
        // The Settings page lists them again.
        (app.outputs, app.inputs) = (None, None);
        app.channel_names.clear();
        self.outs = outs;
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
        app.wifi.ni.poll();
        // (The libraries discovery found, the card's among them, go to the browser and
        // the sample search, as the window's `logic` does.)
        app.poll_native_libraries(ui.ctx());
        app.background(ui.ctx());
        // (The window's frame takes a group or sound the browser loads when it's ready.)
        app.poll_group_load();
        app.poll_item_load();
        app.take_in();
        // (The window's frame opens the interface's inputs for the sounds that take them.)
        app.input_sync();
        app.preload_tick();
        app.sync_tick();
        app.quiet_fx_tick();
        app.menu_frame(ui.ctx());
    });
    out.textures_delta.clear();
    if stop.load(Ordering::SeqCst) || app.wifi.ni.restarting() {
        return false;
    }
    std::thread::sleep(FRAME.saturating_sub(start.elapsed()));
    !stop.load(Ordering::SeqCst)
}

/// Let go of everything before the process ends. The window asks about unsaved changes
/// before it quits, so quitting gives them up; switching the Maschine+ off asks nobody:
/// they're kept, and the next start brings them back. (After RESTART, with AUTO BACKUP off
/// too: it goes straight on.)
fn leave(app: &mut App) {
    eframe::App::on_exit(app);
    app.settings.auto_backup |= app.wifi.ni.restarting();
    if app.dirty() && app.settings.auto_backup {
        app.keep_session();
        app.session_written();
    }
}

/// How the process ends: deckard.service starts it again after a failure only, so
/// RESTART ends as one ("try again", sysexits' EX_TEMPFAIL).
fn exit_code(app: &App) -> i32 {
    if app.wifi.ni.restarting() { 75 } else { 0 }
}

/// Run DECKARD windowless until it's told to stop.
pub fn run() {
    catch_signals();
    let env = from_env();
    if let Some(dir) = &env.settings_dir
        && let Err(e) = seed_settings(dir)
    {
        eprintln!("settings: {e}");
    }
    let card = env.user_dir.ancestors().nth(2).map_or_else(|| env.user_dir.clone(), PathBuf::from);
    let mut app = App {
        midi_devices: crate::midi_devices::MidiDevices::new(env.settings_dir.as_ref().map(|d| d.join("controller"))),
        scripts: std::env::var_os("DECKARD_SCRIPTS").map(PathBuf::from),
        model: "M3".into(),
        user_dir_override: Some(env.user_dir),
        // (Settings ▸ WI-FI: the Maschine+'s own network, which only the appliance sets.)
        wifi: crate::wifi::Wifi::from_system(),
        // (FILE ▸ FOLDERS: the SD card, two up from Maschine 3's folder.)
        folders: crate::folders::Folders::new(card.clone()),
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
    // (On again if it was on when the Maschine+ was switched off, or running for the
    // desktops paired; and SSH as it is.)
    *app.file_server.sync().lock().unwrap() = crate::sync_server::SyncState::with_paired(app.settings.paired_desktops.clone());
    app.file_server.set(app.settings.file_server);
    // (Libraries copied to the card since the last start; and the card's DECKARD folder,
    // by which the desktop knows it in a card reader.)
    app.rescan_card_libraries();
    let _ = std::fs::create_dir_all(card.join("DECKARD"));
    // (Samples a desktop's project names by full path, where its sync puts them.)
    let sent = |root: PathBuf| deckard_engine::library::Mirror { prefix: String::new(), to: root.join(crate::plus::plan::FROM_DESKTOP) };
    app.samples.mirrors = std::env::var_os("DECKARD_STORAGE").map(PathBuf::from).into_iter().chain([card.clone()]).map(sent).collect();
    app.ssh.refresh();
    app.wifi.ni = crate::ni_access::NiAccess::from_system(std::env::var_os("HOME").map(PathBuf::from).as_deref());
    let mut cards = CardWatch::new(app.settings.output_device.clone());
    let card = choose_card(&deckard_engine::devices::output_card_ids(), app.settings.output_device.as_deref());
    app.settings.set_output_device(card);
    app.boot =
        Some(Boot::new(crate::boot::all_steps(None).into_iter().filter(|s| !matches!(s, Step::Settings | Step::UpdateCheck)).collect()));
    app.boot_to_end();
    app.boot = None;
    // (Plug-ins installed since the last start, by Maschine or a sync.)
    app.catalog.rescan(&app.settings);
    let ctx = egui::Context::default();
    while step(&mut app, &ctx, &STOP) {
        cards.check(&mut app);
    }
    leave(&mut app);
    let code = exit_code(&app);
    drop(app);
    // Everything is saved and let go of. Leave without the exit handlers: Reaktor 6's
    // frees a pointer it doesn't own (`free(): invalid pointer`), and every power-off
    // would end in an abort.
    #[cfg(unix)]
    {
        use std::io::Write;
        let _ = std::io::stdout().flush();
        let _ = std::io::stderr().flush();
        // SAFETY: nothing runs after this; the process ends here.
        unsafe { libc::_exit(code) };
    }
    #[cfg(not(unix))]
    std::process::exit(code);
}

#[cfg(test)]
#[path = "appliance_tests.rs"]
mod tests;
