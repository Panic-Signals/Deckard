//! Preferences (plug-in formats and folders, plug-ins switched off) and the catalogue
//! of installed plug-ins, as in Maschine's Preferences > Plug-ins (Manager, Locations).

use deckard_engine::devices::AudioDriver;
use deckard_model::{AudioDest, Project};
use deckard_plugins::scan::{self, Entry, Kind};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

/// Maschine's Preferences > Plug-ins: which formats to use, the folders searched for
/// VST plug-ins (Location), and plug-ins switched off (Manager). Audio Units are found
/// through the system, not folders.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub use_vst3: bool,
    pub use_vst2: bool,
    pub use_au: bool,
    /// Rescan when the app starts.
    pub scan_on_start: bool,
    /// Preferences > AI control: the MCP server runs (`crate::mcp`), on this port of
    /// this machine only.
    pub mcp_enabled: bool,
    pub mcp_port: u16,
    /// Linux: run `yabridgectl sync` before each rescan, so Windows plug-ins installed
    /// into Wine are bridged.
    pub bridge_windows: bool,
    /// Folders searched for plug-ins besides the platform's standard ones
    /// ([`Settings::scan_dirs`]), added in Preferences.
    pub dirs: Vec<PathBuf>,
    /// Plug-ins switched off in the Manager ([`key`]).
    pub disabled: BTreeSet<String>,
    /// Preferences > Audio > Routing > Input: the interface channel each of Maschine's
    /// 32 input channels (In 1 L … In 16 R) reads, or not connected (then it isn't
    /// offered anywhere).
    pub input_routing: Vec<Option<usize>>,
    /// In 1's and In 2's levels (as a fader's: 0..1, 0.75 = unity), DECKARD's own on the
    /// way in (a JAM's IN1 and IN2).
    pub input_levels: [f64; 2],
    /// The output device (Preferences > Audio); `None`: the system's default output.
    pub output_device: Option<String>,
    /// The device chosen, while DECKARD plays through another for now (the Maschine+, by what's
    /// plugged in): this one is saved.
    pub chosen_output: Option<Option<String>>,
    /// Routing > Output: the interface channel each of the 32 output channels (Out 1 L
    /// … Out 16 R) plays on, or not connected (then it isn't offered anywhere).
    pub output_routing: Vec<Option<usize>>,
    /// The names given to the input and output channels in Routing (empty: their own),
    /// shown wherever they're offered.
    pub input_aliases: Vec<String>,
    pub output_aliases: Vec<String>,
    /// Which output channels are CV only (Routing > Output): they carry control voltage,
    /// so audio isn't offered them.
    pub output_cv_only: Vec<bool>,
    /// Each device's routing and aliases, as last set ("in"/"out", device name; "" for
    /// the system's default): picking a device again brings its own back.
    pub routings: BTreeMap<(String, String), Routing>,
    /// The audio system asked for (Preferences > Audio; what's in use is
    /// [`deckard_engine::devices::driver`]), and the ASIO driver, which serves input and
    /// output together. `output_device` is the system driver's: the interface, whose inputs
    /// are DECKARD's too (one interface, as Maschine has it).
    pub audio_driver: AudioDriver,
    pub asio_device: Option<String>,
    /// The Sampler pages show the focused zone's waveform (Maschine doesn't).
    pub show_waveform: bool,
    /// Preferences > Audio: capture the recent master output in the scrolling sampler.
    pub scrolling_sampler: bool,
    /// Seconds retained by the scrolling sampler.
    pub scrolling_seconds: u32,
    /// Scrolling sampler waveform palette.
    pub scrolling_palette: u8,
    /// Custom scrolling sampler waveform colour as packed RGB (`0xRRGGBB`).
    pub scrolling_color: u32,
    /// Remove leading and trailing low-level silence when exporting a selection.
    pub scrolling_remove_silence: bool,
    /// Whether fades are applied at selection edges.
    pub scrolling_fade_enabled: bool,
    /// Preferences > Audio: show the RMS overlay in Mixer meters.
    pub show_rms_meters: bool,
    /// Fade duration applied at selection edges, in milliseconds.
    pub scrolling_fade_ms: u32,
    /// The instrument used when a scrolling-sampler selection is dropped.
    pub scrolling_drop_audio: bool,
    /// The browser's FILES tab: folders pinned to its top.
    pub favorite_folders: Vec<PathBuf>,
    /// Windows/external drag handoff: when set, dragged slices/samples are exported here.
    pub drag_out_dir: Option<PathBuf>,
    /// The browser's `+ ROUTING` and `+ PATTERNS`: loading a group brings its routing
    /// and its patterns (both on by default; kept between sessions).
    pub load_group_routing: bool,
    pub load_group_patterns: bool,
    /// Preferences ▸ General: bars counted in before recording from a stop (0: none),
    /// and recorded notes snapped to the grid.
    pub count_in_bars: u32,
    pub input_quantize: bool,
    /// Ask GitHub for a newer release at launch (default on).
    pub check_updates: bool,
    /// Preferences ▸ General: colour each sound's row from the 16-colour palette,
    /// by its position in the group (default off).
    pub group_sound_auto_color: bool,
    /// Preferences ▸ General: load separated stems into pad-playable Sampler sounds
    /// (synced to project tempo) instead of Audio plug-ins in Loop mode (default on).
    pub stems_as_samplers: bool,
    /// Preferences ▸ General: use the GPU for stem separation when a supported adapter is
    /// available (default on). Disable to force CPU inference and skip GPU pre-warming.
    pub stems_gpu: bool,
    /// Use hidden scrolling and other layout workarounds for small screens (default off).
    pub small_screen_workarounds: bool,
    /// The release that ran last: after an update, What's New shows what came since it.
    pub last_version: String,
    /// The release What's New was dismissed for ("don't show this again"): a newer
    /// release shows it again.
    pub whats_new_dismissed: String,
    /// Preferences ▸ General: the icon the window, the taskbar and the Dock show.
    pub app_icon: crate::icon::Style,
    /// The tablet view's port: fixed, so a tablet's home-screen icon still points at a live server
    /// after a restart. The MK3 takes the one above it. Zero asks the system for a free port, which
    /// no saved address survives — that is the fallback when the fixed one is already taken.
    pub tablet_port: u16,
    /// The MK3's own number. Two servers, two numbers: deriving one from the other put a number
    /// on screen that did not match the address under it.
    pub tablet_port_mk3: u16,
    /// What the tablet shows: the Tablet View window's one choice, kept between sessions so the
    /// daily path is Start, not Start-and-choose-again.
    pub tablet_panel: crate::tablet_view::Panel,
    /// The tablet view's address is this computer's IP address, not `deckard.local`.
    pub tablet_by_ip: bool,
    /// Preferences ▸ Library: folders of sound packs listed under Factory.
    pub library_folders: Vec<PathBuf>,
    pub ni_wine_prefixes: Vec<PathBuf>,
    /// MIDI ports switched off (Preferences > MIDI): `in:<name>` and `out:<name>`.
    pub midi_off: BTreeSet<String>,
    /// MIDI inputs that are MPE controllers: port name → member pitch-bend range (±
    /// semitones).
    pub mpe: std::collections::BTreeMap<String, u8>,
    /// MIDI outputs to MPE synths: port name → member pitch-bend range (± semitones).
    pub mpe_out: std::collections::BTreeMap<String, u8>,
    /// MIDI controllers' drum channels (1–16), by device id: their notes on it from C1
    /// play the focused group's pads.
    pub drum_channels: std::collections::BTreeMap<String, u8>,
    /// Their drum tracks (from 1), by device id: a print from it plays the pads too.
    pub drum_tracks: std::collections::BTreeMap<String, u8>,
    /// Send MPE synths their set-up (MPE on, the bend ranges) when a port is set to MPE
    /// or connects.
    pub mpe_setup: bool,
    /// What a sound whose MIDI Source is "Default" takes (Preferences > Default):
    /// the focus follows it (else nothing).
    pub sound_midi_focus: bool,
    /// Audio buffer size in frames (Preferences > Audio).
    pub buffer_frames: u32,
    /// The stem separation model was offered at start-up (installed, or declined):
    /// not again.
    pub stems_offered: bool,
    /// Render sounds on several cores (Preferences > Audio).
    pub multicore: bool,
    /// Live input (pads, keys, MIDI) placed at its sample, one buffer after it came
    /// (else at the start of the next buffer) (Preferences > Audio).
    pub exact_timing: bool,
    /// Render sounds that can't get live input this far ahead (ms; 0, the default: off,
    /// every sound plays live as in Maschine)
    /// (Preferences > Audio).
    pub render_ahead_ms: u32,
    /// Keep `/dev/cpu_dma_latency` at 0us while DECKARD runs to prevent deep CPU sleep.
    pub low_latency_cpu_dma: bool,
    /// The MK3 displays' backlight, 0..=100 (Maschine's Hardware settings > Display).
    pub display_brightness: u8,
    /// DECKARD drives a Maschine JAM plugged in (Preferences > MIDI).
    pub jam_enabled: bool,
    /// The Jam's pad layout, as the manual's PAD LAYOUT table lists it (Keyboard mode
    /// p. 98): `jam_keyboard_layout` 0 Standard / 1 Isomorph, `jam_iso_layout` 0 3rds /
    /// 1 4ths / 2 Sequential, `jam_iso_type` 0 In Key / 1 Chromatic, `jam_iso_dir`
    /// 0 Vertical / 1 Horizontal. Defaults are the hardware capture
    /// (`Isomorph / Sequential / In Key / Vertical`); never NI's plist (read-only).
    pub jam_keyboard_layout: i64,
    pub jam_iso_layout: i64,
    pub jam_iso_type: i64,
    pub jam_iso_dir: i64,
    /// Where the Jam strip's own window sits: its offset in points from the main window's
    /// top-left, so the strip comes back beside the app on whatever display it opens on.
    pub jam_strip_pos: Option<(f32, f32)>,
    /// The Jam's on-screen overlay (the OSO), in its own window (Preferences > Hardware). Off,
    /// the pages still publish — the encoders, lights and every page behave as ever — and
    /// nothing draws. Switching it clears the window's saved place, so it comes back beside the
    /// app. (Not to be confused with the Jam's touchstrips, which are the strip itself.)
    pub show_overlay: bool,
    /// DECKARD drives a Maschine Mikro MK3 plugged in (Preferences > MIDI).
    pub mikro_enabled: bool,
    /// The MK3's Pad mode page shows each pad's sample or signal in its tile
    /// (Preferences > Hardware).
    pub pad_pictures: bool,
    /// The Maschine+'s file server (Settings ▸ WI-FI ▸ FILES) on: on again at the start.
    pub file_server: bool,
    /// The desktops paired with this Maschine+ for sync (src/sync_server.rs).
    pub paired_desktops: Vec<crate::sync_server::Paired>,
    /// DECKARD drives a Maschine Mikro MK2 plugged in (Preferences > MIDI).
    pub mikro_mk2_enabled: bool,
    /// MIDI recorded into another group makes it the focused group (Preferences > MIDI).
    pub focus_follows: bool,
    /// The pattern editor's Audition (the speaker over the sound list): clicking a
    /// sound plays it, and so does selecting a note.
    pub audition: bool,
    /// With Audition on, play each new pitch while moving a piano-roll note.
    pub preview_note_drag: bool,
    /// The pattern editor shows the Pad view in place of the sound list.
    pub pad_view: bool,
    /// The piano roll is folded to the scale: only its notes' rows (and any the sound
    /// has notes on) are shown.
    pub scale_fold: bool,
    /// The pads' Focus mode is Pinned: a pad's hit doesn't focus its sound (On Trigger
    /// does). The Pad view's On Focus and the controllers' PAD MODE Focus.
    pub focus_pinned: bool,
    /// A JAM touchstrip moves a value by the distance the finger travels instead of setting it
    /// to where the finger lands (Preferences > Hardware).
    pub relative_strips: bool,
    /// Debug mode (Preferences ▸ General): the Debug tab and the debug console are there.
    pub debug_mode: bool,
    /// The debug console is showing (in debug mode).
    pub debug_console: bool,
    /// The script workshop's window is showing (in debug mode).
    pub debug_workshop: bool,
    /// Feature flags by name ([`crate::debug_flags`]); one this build doesn't know is kept.
    pub flags: std::collections::BTreeMap<String, bool>,
    /// An MK3 panel on screen beside the window (`--mk3-panel`): what the device shows,
    /// drawn in its own viewport. The device is unaffected either way.
    pub mk3_panel: bool,
    /// The port the MK3 panel's server listens on (`--serve`); `None`: not serving.
    pub serve: Option<u16>,
    /// The MK3 panel in its own window rather than docked; closing that window clears this
    /// and `mk3_panel`, so a restart honours it.
    pub panel_viewport: bool,
    /// The MK3 panel window's outer position, as it last reported it. There is no size: the window is
    /// the panel's own and cannot be resized, so a remembered one could only disagree with the surface.
    pub panel_pos: Option<[f32; 2]>,
    /// A Jam panel on screen beside the window (`--jam-panel`), docked under the MK3's or in a
    /// window of its own. The device is unaffected either way.
    pub jam_panel: bool,
    /// The port the Jam's page listens on (`--jam-serve`); `None`: not serving.
    pub jam_serve: Option<u16>,
    /// Pairing for the Jam's page, as [`serve_token`](Self::serve_token) is for the MK3's.
    pub jam_serve_token: bool,
    /// The Jam panel in its own window rather than docked; closing that window clears this and
    /// `jam_panel`, so a restart honours it.
    pub jam_panel_viewport: bool,
    /// The Jam panel window's outer position, as it last reported it, and likewise no size.
    pub jam_panel_pos: Option<[f32; 2]>,
    /// The docked column's width, in points: seeded from what the stack implies the first time a
    /// panel docks, then the user's for as long as they keep dragging it.
    pub dock_width: Option<f32>,
    /// Pairing for the browser client: an upgrade must carry `?t=<token>`. On, a non-loopback
    /// listen always has the token; off binds loopback only, so an open server cannot exist.
    pub serve_token: bool,
    /// Held-page buttons pinned on the MK3 (`EVENTS`, `SCENE`, `PATTERN`…), and the one
    /// left open on screen (`None`: none).
    pub pinned_pages: BTreeSet<String>,
    pub pinned_open: Option<String>,
    /// How hard the MK3's pads have to be pressed, 0..=100 (Preferences > Hardware):
    /// higher, light presses play louder. The MK3 applies it to the pressure it reports,
    /// as Maschine has it do (`Mk3Io::set_pad_sensitivity`).
    pub pad_sensitivity: u8,
    /// The metronome's volume, 0..=100 %, and whether it clicks while recording though
    /// it's off (the Settings page's VOLUME and AUTOENABLE).
    pub metronome_volume: u8,
    pub metronome_auto: bool,
    /// The metronome's tick, a note value (4: quarter notes, as Maschine's TIMESIGNATURE
    /// "1/4").
    pub metronome_ticks: u32,
    /// The metronome's synthesized sound.
    pub metronome_sound: String,
    /// Play quieter eighth-note off-beats between main beats.
    pub metronome_eighths: bool,
    /// Off-beat eighth offset from straight, -100..=100 (0 = straight).
    pub metronome_swing: i8,
    /// Enable advanced metronome controls (sound, 8ths, swing).
    pub metronome_advanced: bool,
    /// GENERAL's Project defaults: open the last project at start (else a new one,
    /// unless it had unsaved changes), and keep it as it's edited (the session, for a
    /// crash), not only on quitting.
    pub reload_last: bool,
    pub auto_backup: bool,
    /// The project File ▸ New starts from (a template: its groups, sounds, plug-ins,
    /// tempo and routing); `None`, or gone: an empty project.
    pub default_project: Option<PathBuf>,
    /// Folder the last session recording went to; `None`: the default location.
    pub session_dir: Option<PathBuf>,
    /// Free disk space (MB) a session recording leaves untouched.
    pub session_reserve_mb: u32,
    /// Scene / Section: duplicating a scene copies its patterns too (Maschine's "Scn &
    /// Ptn"), and a duplicated section plays the same scene (LINK WHEN DUPL).
    pub duplicate_patterns: bool,
    pub link_duplicates: bool,
    /// Pattern: new patterns' length (bars, beats, sixteenths), and whether an empty
    /// pattern grows as it's recorded into (GROW).
    pub pattern_length: (u32, u32, u32),
    pub pattern_grow: bool,
    /// The Settings page's HARDWARE: how the pads' presses become velocities (-3 Soft 3
    /// … 0 Linear … 3 Hard 3), the one-colour lights' brightness (0..=100 %), when the
    /// Smart Strip shows the play position with no strip mode on (0 Off, 1 while
    /// recording, 2 On), and whether touching a knob writes its modulation while
    /// Auto-write is on (Touch Auto-write).
    pub velocity_scaling: i8,
    pub led_brightness: u8,
    pub strip_position: u8,
    pub touch_auto_write: bool,
    /// How tall the patterns and scenes above the pattern editor were dragged; `None`:
    /// as tall as the window's size has them.
    pub song_panel_h: Option<f32>,
    /// Which controller layer runs the MK3 (Preferences > Hardware > Controller).
    pub controller: ControllerChoice,
    /// The MK3 screens' theme under DECKARD's own layer (Preferences > Hardware).
    pub controller_theme: String,
    /// The software window's theme (Preferences > Hardware). Independent of the controller.
    pub desktop_theme: String,
    /// Colours chosen in the theme editor's Desktop tab. Absent: the desktop theme's own.
    pub desktop_background: Option<[u8; 3]>,
    pub desktop_text: Option<[u8; 3]>,
    /// LCD colour while that theme is on: `yellow`, `red` or `blue`.
    pub lcd_mode: String,
    /// Ableton Link (the header's LINK): joined, and starting and stopping with the
    /// session (Start Stop Sync).
    pub link: bool,
    pub link_start_stop: bool,
    /// Preferences > MIDI > Sync: MIDI clock off, sent or followed.
    pub midi_sync: MidiSync,
    /// Clock Offset: MIDI clock sent this early (0..=200 ms), and the song played this
    /// much after the clock received (-100..=100 ms).
    pub clock_send_offset_ms: u32,
    pub clock_receive_offset_ms: i32,
}

/// Preferences > MIDI > Sync > Mode (Maschine's `NSA:getMidiSyncStatus`, 0–2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MidiSync {
    #[default]
    Off,
    /// Send Clock: to the MIDI outputs switched on.
    Send,
    /// Receive Clock: from the MIDI inputs switched on (not while Link is on).
    Receive,
}

/// Which layer runs the MK3: Maschine's controller scripts (from the user's own
/// install) or DECKARD's own (docs/superpowers/specs/2026-10-25-controller-layer-design.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControllerChoice {
    /// The scripts when they're found, else DECKARD's.
    Automatic,
    /// (A new install's.)
    #[default]
    Deckard,
    Scripts,
}

/// A new install's theme for DECKARD's own layer.
pub const CONTROLLER_THEME: &str = "palenight";

/// The metronome's ticks offered (note values: 1/1 … 1/32).
pub const METRONOME_TICKS: [u32; 6] = [1, 2, 4, 8, 16, 32];

/// Input and output channels: In/Out 1 L … 16 R.
pub const CHANNELS: usize = 32;

/// The tablet view's first port: the Jam binds it and the MK3 the one above it, so a tablet's
/// home-screen icon keeps pointing at a live server across restarts.
pub const DEFAULT_TABLET_PORT: u16 = 8787;
/// The MK3's own: the two panels are independent servers, so neither is derived from the other.
pub const DEFAULT_TABLET_MK3_PORT: u16 = 8788;

/// A device's routing: each channel's interface channel (or not connected), and its
/// alias (empty: none).
#[derive(Debug, Clone, PartialEq)]
pub struct Routing {
    pub routes: Vec<Option<usize>>,
    pub aliases: Vec<String>,
    /// Which channels are CV only (outputs; the inputs keep it false).
    pub cv_only: Vec<bool>,
}

impl Default for Routing {
    fn default() -> Routing {
        Routing { routes: default_routing(), aliases: vec![String::new(); CHANNELS], cv_only: vec![false; CHANNELS] }
    }
}

/// In 1 and Out 1 on the interface's first two channels, the rest not connected.
pub fn default_routing() -> Vec<Option<usize>> {
    (0..CHANNELS).map(|i| (i < 2).then_some(i)).collect()
}

/// A mono channel's own name: "In 1 L", "Out 16 R".
pub fn channel_name(kind: &str, i: usize) -> String {
    format!("{kind} {} {}", i / 2 + 1, if i % 2 == 0 { "L" } else { "R" })
}

fn parse_rgb(text: &str) -> Option<[u8; 3]> {
    let mut n = text.split(',').map(|p| p.trim().parse::<u16>().ok());
    let r = n.next()??;
    let g = n.next()??;
    let b = n.next()??;
    (r <= 255 && g <= 255 && b <= 255).then_some([r as u8, g as u8, b as u8])
}

impl Settings {
    /// Input channel `i` (In 1 L = 0) as shown: its alias, else its own name.
    pub fn input_name(&self, i: usize) -> String {
        alias_or(&self.input_aliases, i, || channel_name("In", i))
    }

    /// The stereo input `pair` (In 1 L+R = 0) as shown: its channels' names.
    pub fn input_pair_name(&self, pair: usize) -> String {
        pair_name(&self.input_aliases, pair, || format!("In {} L+R", pair + 1), |i| self.input_name(i))
    }

    /// Output channel `i` (Out 1 L = 0) as shown.
    pub fn output_name(&self, i: usize) -> String {
        alias_or(&self.output_aliases, i, || channel_name("Out", i))
    }

    /// External output `pair` (Ext. 1 = 0) as shown.
    pub fn output_pair_name(&self, pair: usize) -> String {
        pair_name(&self.output_aliases, pair, || format!("Ext. {}", pair + 1), |i| self.output_name(i))
    }

    /// Whether input channel `i` is connected (else it isn't offered).
    pub fn input_on(&self, i: usize) -> bool {
        self.input_routing.get(i).is_some_and(Option::is_some)
    }

    /// Whether the stereo input `pair` is offered: either side connected.
    pub fn input_pair_on(&self, pair: usize) -> bool {
        self.input_on(pair * 2) || self.input_on(pair * 2 + 1)
    }

    /// Whether external output `pair` is offered to audio: either side connected, and
    /// neither CV only.
    pub fn output_pair_on(&self, pair: usize) -> bool {
        (0..2).any(|k| self.output_routing.get(pair * 2 + k).is_some_and(Option::is_some))
            && !(0..2).any(|k| self.output_cv_only.get(pair * 2 + k).copied().unwrap_or(false))
    }

    /// The CV only output channels, as a bit mask (bit `i` = channel `i`).
    pub fn cv_mask(&self) -> u32 {
        self.cv_channels().iter().fold(0, |m, &i| m | 1 << i)
    }

    /// The CV only output channels, lowest first.
    pub fn cv_channels(&self) -> Vec<usize> {
        (0..CHANNELS).filter(|&i| self.output_cv_only.get(i).copied().unwrap_or(false)).collect()
    }

    /// Whether output `channel` may be marked CV only: not while it is on the project's
    /// master or cue output.
    pub fn may_mark_cv_only(&self, p: &Project, channel: usize) -> bool {
        ![p.master_output, p.cue_output].iter().any(|d| matches!(d, AudioDest::Ext(n) if *n >= 0 && *n as usize == channel / 2))
    }

    /// The external outputs (Ext. 1 = 0) the project's master, cue or strips send audio
    /// to that have a CV only side, lowest first.
    pub fn audio_on_cv_only(&self, p: &Project) -> Vec<usize> {
        let mut dests = vec![p.master_output, p.cue_output];
        for g in &p.groups {
            dests.push(g.channel.dest);
            dests.extend(g.channel.aux_dest);
            for s in &g.sounds {
                dests.push(s.channel.dest);
                dests.extend(s.channel.aux_dest);
            }
        }
        dests.extend(p.extra_outs.iter().map(|e| e.dest));
        let mut pairs: Vec<usize> = dests
            .into_iter()
            .filter_map(|d| match d {
                AudioDest::Ext(n) if n >= 0 => Some(n as usize),
                _ => None,
            })
            .filter(|&n| (0..2).any(|k| self.output_cv_only.get(n * 2 + k).copied().unwrap_or(false)))
            .collect();
        pairs.sort_unstable();
        pairs.dedup();
        pairs
    }
}

fn alias_or(aliases: &[String], i: usize, own: impl FnOnce() -> String) -> String {
    match aliases.get(i).map(|a| a.trim()) {
        Some(a) if !a.is_empty() => a.to_string(),
        _ => own(),
    }
}

/// A stereo pair's name: its own while neither channel has an alias; one alias when
/// both have it; else both channels' names.
fn pair_name(aliases: &[String], pair: usize, own: impl FnOnce() -> String, name: impl Fn(usize) -> String) -> String {
    let alias = |i: usize| aliases.get(i).map_or("", |a| a.trim());
    let (l, r) = (alias(pair * 2), alias(pair * 2 + 1));
    match (l.is_empty(), r.is_empty()) {
        (true, true) => own(),
        (false, false) if l == r => l.to_string(),
        _ => format!("{} / {}", name(pair * 2), name(pair * 2 + 1)),
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            use_vst3: true,
            use_vst2: true,
            use_au: true,
            favorite_folders: Vec::new(),
            drag_out_dir: None,
            load_group_routing: true,
            load_group_patterns: true,
            library_folders: Vec::new(),
            ni_wine_prefixes: Vec::new(),
            count_in_bars: 1,
            input_quantize: false,
            check_updates: true,
            group_sound_auto_color: false,
            stems_as_samplers: true,
            stems_gpu: true,
            small_screen_workarounds: false,
            last_version: String::new(),
            whats_new_dismissed: String::new(),
            app_icon: crate::icon::Style::default(),
            tablet_port: DEFAULT_TABLET_PORT,
            tablet_port_mk3: DEFAULT_TABLET_MK3_PORT,
            tablet_panel: crate::tablet_view::Panel::default(),
            tablet_by_ip: false,
            scan_on_start: false,
            mcp_enabled: false,
            mcp_port: crate::mcp::DEFAULT_PORT,
            bridge_windows: true,
            dirs: Vec::new(),
            disabled: BTreeSet::new(),
            input_routing: default_routing(),
            input_levels: [0.75; 2],
            output_device: None,
            chosen_output: None,
            output_routing: default_routing(),
            input_aliases: vec![String::new(); CHANNELS],
            output_aliases: vec![String::new(); CHANNELS],
            output_cv_only: vec![false; CHANNELS],
            routings: BTreeMap::new(),
            audio_driver: AudioDriver::default(),
            asio_device: None,
            show_waveform: true,
            scrolling_sampler: false,
            scrolling_seconds: 120,
            scrolling_palette: 0,
            scrolling_color: 0xb9bfc3,
            scrolling_remove_silence: false,
            scrolling_fade_enabled: true,
            show_rms_meters: true,
            scrolling_fade_ms: 5,
            scrolling_drop_audio: true,
            midi_off: BTreeSet::new(),
            mpe: Default::default(),
            mpe_out: Default::default(),
            drum_channels: Default::default(),
            drum_tracks: Default::default(),
            mpe_setup: true,
            sound_midi_focus: true,
            buffer_frames: deckard_engine::output::DEFAULT_BUFFER,
            stems_offered: false,
            multicore: true,
            exact_timing: true,
            render_ahead_ms: 0,
            low_latency_cpu_dma: false,
            display_brightness: 100,
            jam_enabled: true,
            jam_keyboard_layout: 1,
            jam_iso_layout: 2,
            jam_iso_type: 0,
            jam_iso_dir: 0,
            jam_strip_pos: None,
            show_overlay: true,
            mikro_enabled: true,
            pad_pictures: true,
            file_server: false,
            paired_desktops: Vec::new(),
            mikro_mk2_enabled: true,
            pad_sensitivity: 50,
            metronome_volume: 100,
            focus_follows: true,
            audition: true,
            preview_note_drag: true,
            pad_view: false,
            scale_fold: false,
            focus_pinned: false,
            relative_strips: false,
            debug_mode: false,
            debug_console: true,
            debug_workshop: false,
            flags: Default::default(),
            mk3_panel: false,
            serve: None,
            panel_viewport: true,
            panel_pos: None,
            jam_panel: false,
            jam_serve: None,
            jam_serve_token: true,
            jam_panel_viewport: true,
            jam_panel_pos: None,
            dock_width: None,
            serve_token: true,
            pinned_pages: BTreeSet::new(),
            pinned_open: None,
            metronome_auto: false,
            metronome_ticks: 4,
            metronome_sound: "click".to_string(),
            metronome_eighths: false,
            metronome_swing: 0,
            metronome_advanced: false,
            reload_last: true,
            default_project: None,
            session_dir: None,
            session_reserve_mb: 1024,
            auto_backup: true,
            duplicate_patterns: false,
            link_duplicates: false,
            pattern_length: (1, 0, 0),
            pattern_grow: true,
            velocity_scaling: 0,
            led_brightness: 100,
            song_panel_h: None,
            strip_position: 2,
            touch_auto_write: false,
            controller: ControllerChoice::default(),
            controller_theme: CONTROLLER_THEME.to_string(),
            desktop_theme: "maschine".to_string(),
            desktop_background: None,
            desktop_text: None,
            lcd_mode: "yellow".to_string(),
            link: false,
            link_start_stop: false,
            midi_sync: MidiSync::Off,
            clock_send_offset_ms: 0,
            clock_receive_offset_ms: 0,
        }
    }
}

/// What identifies a plug-in in the settings.
pub fn key(e: &Entry) -> String {
    format!("{}|{}|{}", e.kind.label(), e.location, e.cid)
}

fn file(name: &str) -> Option<PathBuf> {
    Some(crate::menu::settings_dir()?.join(name))
}

/// Write `text` to `f` so a power cut can't leave it empty or half written (the
/// Maschine+ can be switched off at any time): a new file beside it, flushed to the
/// disk, then put in its place.
pub(crate) fn write_safely(f: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut new = f.as_os_str().to_owned();
    new.push(".new");
    let new = PathBuf::from(new);
    let mut out = std::fs::File::create(&new)?;
    out.write_all(text.as_bytes())?;
    out.sync_all()?;
    drop(out);
    std::fs::rename(&new, f)?;
    // (The rename itself, on the disk.)
    if let Some(dir) = f.parent().and_then(|d| std::fs::File::open(d).ok()) {
        let _ = dir.sync_all();
    }
    Ok(())
}

impl Settings {
    /// The saved settings (lines of `key = value`), or the defaults.
    pub fn load() -> Settings {
        file("settings.txt").and_then(|f| std::fs::read_to_string(f).ok()).map_or_else(Settings::default, |t| Settings::parse(&t))
    }

    /// The platform's standard plug-in folders (VST3, then VST), always scanned.
    pub fn standard_dirs() -> Vec<PathBuf> {
        let mut dirs: Vec<PathBuf> = scan::default_vst3_paths().into_iter().chain(scan::default_vst2_paths()).collect();
        let mut seen = std::collections::HashSet::new();
        dirs.retain(|d| seen.insert(d.clone()));
        dirs
    }

    /// Every folder scanned: the standard ones, then the user's additions.
    pub fn scan_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Settings::standard_dirs();
        for d in &self.dirs {
            if !dirs.contains(d) {
                dirs.push(d.clone());
            }
        }
        dirs
    }

    /// Settings from their saved text ([`Settings::to_text`]).
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut dirs = Vec::new();
        // Input routes saved before devices kept their own (`<channel>:<route>`, only
        // those not straight through).
        let mut legacy: Option<Vec<Option<usize>>> = None;
        // A file written before the MK3 had a number of its own carries only the JAM's, and the
        // MK3 was that number plus one. Seeding it keeps a saved tablet icon where it was rather
        // than quietly moving that panel to the default.
        let mut saw_tablet_port_mk3 = false;
        let mut saw_tablet_ports = false;
        for line in text.lines() {
            let Some((k, v)) = line.split_once(" = ") else { continue };
            match k {
                "use_vst3" => s.use_vst3 = v == "true",
                "use_vst2" => s.use_vst2 = v == "true",
                "use_au" => s.use_au = v == "true",
                "scan_on_start" => s.scan_on_start = v == "true",
                "mcp_enabled" => s.mcp_enabled = v == "true",
                "mcp_port" => s.mcp_port = v.parse().unwrap_or(crate::mcp::DEFAULT_PORT),
                "bridge_windows" => s.bridge_windows = v == "true",
                "show_waveform" => s.show_waveform = v == "true",
                "scrolling_sampler" => s.scrolling_sampler = v == "true",
                "scrolling_seconds" => s.scrolling_seconds = v.parse().unwrap_or(120).clamp(30, 600),
                "scrolling_palette" => s.scrolling_palette = v.parse().unwrap_or(0).min(2),
                "scrolling_color" => {
                    s.scrolling_color = u32::from_str_radix(v.trim_start_matches('#'), 16).unwrap_or(0xb9bfc3) & 0x00ff_ffff
                }
                "scrolling_remove_silence" => s.scrolling_remove_silence = v == "true",
                "scrolling_fade_enabled" => s.scrolling_fade_enabled = v != "false",
                "show_rms_meters" => s.show_rms_meters = v != "false",
                "scrolling_fade_ms" => s.scrolling_fade_ms = v.parse().unwrap_or(5).clamp(1, 10),
                "scrolling_drop_audio" => s.scrolling_drop_audio = v != "false",
                "dir" => dirs.push(PathBuf::from(v)),
                "favorite_folder" => s.favorite_folders.push(PathBuf::from(v)),

                "drag_out_dir" => {
                    let p = PathBuf::from(v.trim());
                    s.drag_out_dir = (!v.trim().is_empty()).then_some(p);
                }
                "load_group_routing" => s.load_group_routing = v != "false",
                "load_group_patterns" => s.load_group_patterns = v != "false",
                "ni_wine_prefix" => s.ni_wine_prefixes.push(PathBuf::from(v)),
                "library_folder" if !v.trim().is_empty() => s.library_folders.push(PathBuf::from(v)),
                "count_in_bars" => s.count_in_bars = v.parse().unwrap_or(1),
                "input_quantize" => s.input_quantize = v == "true",
                "check_updates" => s.check_updates = v != "false",
                "group_sound_auto_color" => s.group_sound_auto_color = v == "true",
                "stems_as_samplers" => s.stems_as_samplers = v != "false",
                "stems_gpu" => s.stems_gpu = v != "false",
                "small_screen_workarounds" => s.small_screen_workarounds = v != "false",
                "last_version" => s.last_version = v.to_string(),
                "whats_new_dismissed" => s.whats_new_dismissed = v.to_string(),
                "app_icon" => s.app_icon = crate::icon::Style::from_key(v).unwrap_or_default(),
                "tablet_ports" => saw_tablet_ports = true,
                "tablet_port" => s.tablet_port = v.parse().unwrap_or(DEFAULT_TABLET_PORT),
                "tablet_port_mk3" => {
                    if let Ok(n) = v.parse() {
                        s.tablet_port_mk3 = n;
                        saw_tablet_port_mk3 = true;
                    }
                }
                "tablet_by_ip" => s.tablet_by_ip = v == "true",
                "tablet_panel" => s.tablet_panel = crate::tablet_view::Panel::from_key(v).unwrap_or_default(),
                // (Settings from before named the inputs' device apart: the interface's are used.)
                "input_device" => {}
                "input_level_1" => s.input_levels[0] = v.parse().unwrap_or(0.75),
                "input_level_2" => s.input_levels[1] = v.parse().unwrap_or(0.75),
                "output_device" => s.output_device = Some(v.to_string()),
                "audio_driver" => s.audio_driver = if v == "asio" { AudioDriver::Asio } else { AudioDriver::System },
                "asio_device" => s.asio_device = Some(v.to_string()),
                // A device's routing: `<device>\t<channel>:<route or alias>`.
                "input_route" if !v.contains('\t') => {
                    if let Some((i, x)) = v.split_once(':')
                        && let Ok(i) = i.parse::<usize>()
                        && i < CHANNELS
                    {
                        legacy.get_or_insert_with(|| (0..CHANNELS).map(Some).collect())[i] = x.parse::<usize>().ok();
                    }
                }
                "input_route" | "output_route" | "input_alias" | "output_alias" | "output_cv" => {
                    let (device, rest) = v.split_once('\t').unwrap_or(("", v));
                    if let Some((i, x)) = rest.split_once(':')
                        && let Ok(i) = i.parse::<usize>()
                        && i < CHANNELS
                    {
                        let side = if k.starts_with("input") { "in" } else { "out" };
                        let r = s.routings.entry((side.to_string(), device.to_string())).or_default();
                        if k.ends_with("route") {
                            r.routes[i] = x.parse::<usize>().ok();
                        } else if k == "output_cv" {
                            r.cv_only[i] = x == "1";
                        } else {
                            r.aliases[i] = x.to_string();
                        }
                    }
                }
                "disabled" => {
                    s.disabled.insert(v.to_string());
                }
                "midi_off" => {
                    s.midi_off.insert(v.to_string());
                }
                "mpe" => {
                    if let Some((range, port)) = v.split_once(' ')
                        && let Ok(range) = range.parse::<u8>()
                    {
                        s.mpe.insert(port.to_string(), range.clamp(1, 96));
                    }
                }
                "mpe_out" => {
                    if let Some((range, port)) = v.split_once(' ')
                        && let Ok(range) = range.parse::<u8>()
                    {
                        s.mpe_out.insert(port.to_string(), range.clamp(1, 96));
                    }
                }
                "mpe_setup" => s.mpe_setup = v != "false",
                "sound_midi_default" => s.sound_midi_focus = v != "none",
                "drum_track" => {
                    if let Some((n, id)) = v.split_once(' ')
                        && let Ok(n) = n.parse::<u8>()
                    {
                        s.drum_tracks.insert(id.to_string(), n.clamp(1, 16));
                    }
                }
                "drum_channel" => {
                    if let Some((ch, id)) = v.split_once(' ')
                        && let Ok(ch) = ch.parse::<u8>()
                    {
                        s.drum_channels.insert(id.to_string(), ch.clamp(1, 16));
                    }
                }
                "multicore" => s.multicore = v != "false",
                "link" => s.link = v == "true",
                "link_start_stop" => s.link_start_stop = v == "true",
                "midi_sync" => {
                    s.midi_sync = match v {
                        "send" => MidiSync::Send,
                        "receive" => MidiSync::Receive,
                        _ => MidiSync::Off,
                    }
                }
                "clock_send_offset_ms" => s.clock_send_offset_ms = v.parse::<u32>().map_or(0, |n| n.min(200)),
                "clock_receive_offset_ms" => s.clock_receive_offset_ms = v.parse::<i32>().map_or(0, |n| n.clamp(-100, 100)),
                "exact_timing" => s.exact_timing = v != "false",
                "controller_theme" if !v.is_empty() => s.controller_theme = v.to_string(),
                "desktop_theme" if !v.is_empty() => s.desktop_theme = v.to_string(),
                "desktop_background" => s.desktop_background = parse_rgb(v),
                "desktop_text" => s.desktop_text = parse_rgb(v),
                "lcd_mode" => s.lcd_mode = deckard_surface::lcd::mode(v).to_string(),
                "controller" => {
                    s.controller = match v {
                        "automatic" => ControllerChoice::Automatic,
                        "scripts" => ControllerChoice::Scripts,
                        _ => ControllerChoice::Deckard,
                    }
                }
                "metronome_volume" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.metronome_volume = n.min(100);
                    }
                }
                "focus_follows" => s.focus_follows = v != "false",
                "audition" => s.audition = v != "false",
                "preview_note_drag" => s.preview_note_drag = v != "false",
                "pad_view" => s.pad_view = v == "true",
                "scale_fold" => s.scale_fold = v == "true",
                "focus_pinned" => s.focus_pinned = v == "true",
                "relative_strips" => s.relative_strips = v == "true",
                "show_overlay" => s.show_overlay = v == "true",
                "debug_mode" => s.debug_mode = v == "true",
                "debug_console" => s.debug_console = v != "false",
                "debug_workshop" => s.debug_workshop = v == "true",
                "mk3_panel" => s.mk3_panel = v == "true",
                "panel_viewport" => s.panel_viewport = v == "true",
                "jam_panel" => s.jam_panel = v == "true",
                "jam_panel_viewport" => s.jam_panel_viewport = v == "true",
                "jam_serve_token" => s.jam_serve_token = v == "true",
                "jam_serve" if !v.is_empty() => s.jam_serve = v.parse().ok(),
                "dock_width" => {
                    if let Ok(w) = v.parse::<f32>() {
                        s.dock_width = Some(w)
                    }
                }
                "jam_panel_pos" => {
                    let mut it = v.split(',').filter_map(|n| n.trim().parse::<f32>().ok());
                    if let (Some(x), Some(y)) = (it.next(), it.next()) {
                        s.jam_panel_pos = Some([x, y]);
                    }
                }
                "serve_token" => s.serve_token = v == "true",
                "panel_pos" => {
                    let mut it = v.split(',').filter_map(|n| n.trim().parse::<f32>().ok());
                    if let (Some(x), Some(y)) = (it.next(), it.next()) {
                        s.panel_pos = Some([x, y]);
                    }
                }
                "serve" if !v.is_empty() => s.serve = v.parse().ok(),
                "pinned_page" if !v.is_empty() => {
                    s.pinned_pages.insert(v.to_string());
                }
                "pinned_open" if !v.is_empty() => s.pinned_open = Some(v.to_string()),
                "metronome_auto" => s.metronome_auto = v == "true",
                "metronome_ticks" => {
                    if let Ok(n) = v.parse::<u32>()
                        && METRONOME_TICKS.contains(&n)
                    {
                        s.metronome_ticks = n;
                    }
                }
                "metronome_sound" if matches!(v, "click" | "beep" | "clave" | "rimshot" | "cowbell" | "soft_tick" | "hihat") => {
                    s.metronome_sound = v.to_string();
                }
                "metronome_eighths" => s.metronome_eighths = v == "true",
                "metronome_swing" => {
                    let n = v.parse::<i16>().unwrap_or(0);
                    // Migrate old 50..=75 format (center 50) to -100..=100 (center 0).
                    let n = if (50..=75).contains(&n) { (n - 50) * 4 } else { n };
                    s.metronome_swing = n.clamp(-100, 100) as i8;
                }
                "metronome_advanced" => s.metronome_advanced = v == "true",
                "reload_last" => s.reload_last = v == "true",
                "stems_offered" => s.stems_offered = v == "true",
                "default_project" if !v.is_empty() => s.default_project = Some(PathBuf::from(v)),
                "session_reserve_mb" => s.session_reserve_mb = v.parse().unwrap_or(1024),
                "session_dir" if !v.is_empty() => s.session_dir = Some(PathBuf::from(v)),
                "auto_backup" => s.auto_backup = v == "true",
                "duplicate_patterns" => s.duplicate_patterns = v == "true",
                "link_duplicates" => s.link_duplicates = v == "true",
                // `<bars>:<beats>:<sixteenths>`.
                "pattern_length" => {
                    let n: Vec<u32> = v.split(':').filter_map(|n| n.parse().ok()).collect();
                    if let [bars, beats, sixteenths] = n[..] {
                        s.pattern_length = (bars, beats.min(3), sixteenths.min(3));
                    }
                }
                "pattern_grow" => s.pattern_grow = v == "true",
                "velocity_scaling" => {
                    if let Ok(n) = v.parse::<i8>() {
                        s.velocity_scaling = n.clamp(-3, 3);
                    }
                }
                "song_panel_h" => s.song_panel_h = v.parse::<f32>().ok().filter(|h| h.is_finite() && *h > 0.0),
                "led_brightness" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.led_brightness = n.min(100);
                    }
                }
                "strip_position" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.strip_position = n.min(2);
                    }
                }
                "touch_auto_write" => s.touch_auto_write = v == "true",
                "pad_sensitivity" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.pad_sensitivity = n.min(100);
                    }
                }
                "display_brightness" => {
                    if let Ok(n) = v.parse::<u8>() {
                        s.display_brightness = n.min(100);
                    }
                }
                "jam_enabled" => s.jam_enabled = v != "false",
                "jam_keyboard_layout" => {
                    if let Ok(n) = v.parse::<i64>() {
                        s.jam_keyboard_layout = n.clamp(0, 1);
                    }
                }
                "jam_iso_layout" => {
                    if let Ok(n) = v.parse::<i64>() {
                        s.jam_iso_layout = n.clamp(0, 2);
                    }
                }
                "jam_iso_type" => {
                    if let Ok(n) = v.parse::<i64>() {
                        s.jam_iso_type = n.clamp(0, 1);
                    }
                }
                "jam_iso_dir" => {
                    if let Ok(n) = v.parse::<i64>() {
                        s.jam_iso_dir = n.clamp(0, 1);
                    }
                }
                "jam_strip_pos" => {
                    if let Some((x, y)) = v.split_once(',')
                        && let (Ok(x), Ok(y)) = (x.trim().parse::<f32>(), y.trim().parse::<f32>())
                    {
                        s.jam_strip_pos = Some((x, y));
                    }
                }
                "mikro_enabled" => s.mikro_enabled = v != "false",
                "pad_pictures" => s.pad_pictures = v != "false",
                "file_server" => s.file_server = v == "true",
                "paired_desktop" => {
                    if let Some((token, name)) = v.split_once(' ') {
                        s.paired_desktops.push(crate::sync_server::Paired { name: name.to_string(), token: token.to_string() });
                    }
                }
                "mikro_mk2_enabled" => s.mikro_mk2_enabled = v != "false",
                "render_ahead_ms" => {
                    if let Ok(n) = v.parse::<u32>() {
                        s.render_ahead_ms = n.min(200);
                    }
                }
                "low_latency_cpu_dma" => s.low_latency_cpu_dma = v == "true",
                "buffer_frames" => {
                    if let Ok(n) = v.parse::<u32>()
                        && deckard_engine::output::BUFFER_SIZES.contains(&n)
                    {
                        s.buffer_frames = n;
                    }
                }
                k => {
                    crate::debug_flags::parse(&mut s.flags, k, v);
                }
            }
        }
        // Settings from before listed the standard folders too (and a settings file
        // carried over from another platform lists that platform's): only the others
        // are the user's additions. The standard ones are always scanned.
        let standard = Settings::standard_dirs();
        s.dirs = dirs.into_iter().filter(|d| !standard.contains(d)).collect();
        s.dirs.dedup();
        // Settings from before: everything straight through, but for what they list.
        let has_routing = s.routings.keys().any(|(side, _)| side == "in");
        if !has_routing && (legacy.is_some() || text.contains("input_device = ")) {
            let routes = legacy.unwrap_or_else(|| (0..CHANNELS).map(Some).collect());
            let key = s.device_key("in");
            s.routings.insert(key, Routing { routes, ..Routing::default() });
        }
        // The devices in use, with their routings.
        s.load_routing("in");
        s.load_routing("out");
        if !saw_tablet_port_mk3 && !saw_tablet_ports && s.tablet_port != DEFAULT_TABLET_PORT {
            // Zero asked the system to choose for both panels, so it keeps doing that; otherwise the
            // MK3 was this number plus one, and the top of the range has no next. Never port 1:
            // bytes 0..1024 need a privilege DECKARD does not have.
            s.tablet_port_mk3 = if s.tablet_port == 0 { 0 } else { s.tablet_port.checked_add(1).unwrap_or(0) };
        }
        s
    }

    /// Pick the interface (its inputs and outputs): its own routing comes back (the
    /// one left is kept).
    pub fn set_output_device(&mut self, device: Option<String>) {
        self.keep_routing("in");
        self.keep_routing("out");
        self.output_device = device;
        self.chosen_output = None;
        self.load_routing("in");
        self.load_routing("out");
    }

    /// Play through `device` for now, as [`Settings::set_output_device`], the one chosen kept.
    pub fn use_output_device(&mut self, device: Option<String>) {
        let chosen = self.output_chosen().map(str::to_string);
        self.set_output_device(device);
        self.chosen_output = Some(chosen);
    }

    /// The output device chosen (it may play through another for now).
    pub fn output_chosen(&self) -> Option<&str> {
        self.chosen_output.as_ref().unwrap_or(&self.output_device).as_deref()
    }

    /// Ask for another audio system: its devices' routings come back.
    pub fn set_audio_driver(&mut self, driver: AudioDriver) {
        self.keep_routing("in");
        self.keep_routing("out");
        self.audio_driver = driver;
        self.load_routing("in");
        self.load_routing("out");
    }

    /// Pick the ASIO driver, as [`Settings::set_output_device`].
    pub fn set_asio_device(&mut self, device: Option<String>) {
        self.keep_routing("in");
        self.keep_routing("out");
        self.asio_device = device;
        self.load_routing("in");
        self.load_routing("out");
    }

    /// The input device of the driver in use (it can differ from the one asked for):
    /// the interface.
    pub fn input_device_in_use(&self) -> Option<String> {
        self.output_device_in_use()
    }

    /// The output device of the driver in use.
    pub fn output_device_in_use(&self) -> Option<String> {
        match deckard_engine::devices::driver() {
            AudioDriver::Asio => self.asio_device.clone(),
            AudioDriver::System => self.output_device.clone(),
        }
    }

    fn device_key(&self, side: &str) -> (String, String) {
        let d = match self.audio_driver {
            AudioDriver::Asio => &self.asio_device,
            AudioDriver::System => &self.output_device,
        };
        (side.to_string(), d.clone().unwrap_or_default())
    }

    /// Remember the device in use's routing.
    fn keep_routing(&mut self, side: &str) {
        let r = if side == "in" {
            Routing { routes: self.input_routing.clone(), aliases: self.input_aliases.clone(), ..Routing::default() }
        } else {
            Routing { routes: self.output_routing.clone(), aliases: self.output_aliases.clone(), cv_only: self.output_cv_only.clone() }
        };
        self.routings.insert(self.device_key(side), r);
    }

    /// Take up the device in use's routing (the defaults for one not set up yet).
    fn load_routing(&mut self, side: &str) {
        let r = self.routings.get(&self.device_key(side)).cloned().unwrap_or_default();
        if side == "in" {
            (self.input_routing, self.input_aliases) = (r.routes, r.aliases);
        } else {
            (self.output_routing, self.output_aliases, self.output_cv_only) = (r.routes, r.aliases, r.cv_only);
        }
    }

    pub fn save(&self) {
        let Some(f) = file("settings.txt") else { return };
        let out = self.to_text();
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Err(e) = write_safely(&f, &out) {
            eprintln!("settings: {}: {e}", f.display());
        }
    }

    /// The settings as saved: lines of `key = value`.
    pub fn to_text(&self) -> String {
        let mut out = format!(
            "use_vst3 = {}\nuse_vst2 = {}\nuse_au = {}\nscan_on_start = {}\nshow_waveform = {}\nscrolling_sampler = {}\nscrolling_seconds = {}\nscrolling_palette = {}\nscrolling_color = {:06x}\nscrolling_remove_silence = {}\nscrolling_fade_enabled = {}\nshow_rms_meters = {}\nscrolling_fade_ms = {}\nscrolling_drop_audio = {}\n",
            self.use_vst3,
            self.use_vst2,
            self.use_au,
            self.scan_on_start,
            self.show_waveform,
            self.scrolling_sampler,
            self.scrolling_seconds,
            self.scrolling_palette,
            self.scrolling_color,
            self.scrolling_remove_silence,
            self.scrolling_fade_enabled,
            self.show_rms_meters,
            self.scrolling_fade_ms,
            self.scrolling_drop_audio
        );
        if !self.bridge_windows {
            out += "bridge_windows = false\n";
        }
        for d in &self.dirs {
            out += &format!("dir = {}\n", d.display());
        }
        for d in &self.disabled {
            out += &format!("disabled = {d}\n");
        }
        for m in &self.midi_off {
            out += &format!("midi_off = {m}\n");
        }
        for (port, range) in &self.mpe {
            out += &format!("mpe = {range} {port}\n");
        }
        for (port, range) in &self.mpe_out {
            out += &format!("mpe_out = {range} {port}\n");
        }
        for (id, ch) in &self.drum_channels {
            out += &format!("drum_channel = {ch} {id}\n");
        }
        for (id, n) in &self.drum_tracks {
            out += &format!("drum_track = {n} {id}\n");
        }
        if !self.mpe_setup {
            out += "mpe_setup = false\n";
        }
        for d in &self.favorite_folders {
            out += &format!("favorite_folder = {}\n", d.display());
        }
        if let Some(d) = &self.drag_out_dir {
            out += &format!("drag_out_dir = {}\n", d.display());
        }
        if !self.load_group_routing {
            out += "load_group_routing = false\n";
        }
        if !self.load_group_patterns {
            out += "load_group_patterns = false\n";
        }
        out += &format!("count_in_bars = {}\ninput_quantize = {}\n", self.count_in_bars, self.input_quantize);
        if !self.check_updates {
            out += "check_updates = false\n";
        }
        if !self.last_version.is_empty() {
            out += &format!("last_version = {}\n", self.last_version);
        }
        if !self.whats_new_dismissed.is_empty() {
            out += &format!("whats_new_dismissed = {}\n", self.whats_new_dismissed);
        }
        if self.app_icon != crate::icon::Style::default() {
            out += &format!("app_icon = {}\n", self.app_icon.key());
        }
        // Both or neither: the migration below reads an absent MK3 number as "written before the
        // MK3 had one", so eliding it while the JAM's differs would make that reading wrong —
        // a saved 8788 would migrate itself to jam+1 on the next launch.
        if self.tablet_port != DEFAULT_TABLET_PORT || self.tablet_port_mk3 != DEFAULT_TABLET_MK3_PORT {
            // The marker says "this file knows there are two numbers", so a missing MK3 number can
            // only mean a file written before there were two — not a hand-edited one that lost a
            // line, which would otherwise be migrated and move that panel.
            out += "tablet_ports = 2\n";
            out += &format!("tablet_port = {}\n", self.tablet_port);
            out += &format!("tablet_port_mk3 = {}\n", self.tablet_port_mk3);
        }
        if self.tablet_by_ip {
            out += "tablet_by_ip = true\n";
        }
        if self.tablet_panel != crate::tablet_view::Panel::default() {
            out += &format!("tablet_panel = {}\n", self.tablet_panel.key());
        }
        for d in &self.ni_wine_prefixes {
            out += &format!("ni_wine_prefix = {}\n", d.display());
        }
        for d in &self.library_folders {
            out += &format!("library_folder = {}\n", d.display());
        }
        if !self.sound_midi_focus {
            out += "sound_midi_default = none\n";
        }
        out += &format!(
            "buffer_frames = {}\nmulticore = {}\nexact_timing = {}\nrender_ahead_ms = {}\nlow_latency_cpu_dma = {}\ndisplay_brightness = {}\npad_sensitivity = {}\n",
            self.buffer_frames,
            self.multicore,
            self.exact_timing,
            self.render_ahead_ms,
            self.low_latency_cpu_dma,
            self.display_brightness,
            self.pad_sensitivity
        );
        out += &format!("jam_enabled = {}\n", self.jam_enabled);
        out += &format!(
            "jam_keyboard_layout = {}\njam_iso_layout = {}\njam_iso_type = {}\njam_iso_dir = {}\n",
            self.jam_keyboard_layout, self.jam_iso_layout, self.jam_iso_type, self.jam_iso_dir
        );
        if let Some((x, y)) = self.jam_strip_pos {
            out += &format!("jam_strip_pos = {x},{y}\n");
        }
        out += &format!("mikro_enabled = {}\n", self.mikro_enabled);
        out += &format!("pad_pictures = {}\n", self.pad_pictures);
        if self.file_server {
            out += "file_server = true\n";
        }
        for p in &self.paired_desktops {
            out += &format!("paired_desktop = {} {}\n", p.token, p.name.replace('\n', " "));
        }
        out += &format!("mikro_mk2_enabled = {}\n", self.mikro_mk2_enabled);
        out += &format!("focus_follows = {}\n", self.focus_follows);
        out += &format!("audition = {}\n", self.audition);
        out += &format!("preview_note_drag = {}\n", self.preview_note_drag);
        out += &format!("pad_view = {}\n", self.pad_view);
        out += &format!("scale_fold = {}\n", self.scale_fold);
        out += &format!("focus_pinned = {}\n", self.focus_pinned);
        out += &format!("relative_strips = {}\n", self.relative_strips);
        out += &format!("show_overlay = {}\n", self.show_overlay);
        out += &format!("debug_mode = {}\n", self.debug_mode);
        out += &format!("debug_console = {}\n", self.debug_console);
        out += &format!("debug_workshop = {}\n", self.debug_workshop);
        out += &crate::debug_flags::to_text(&self.flags);
        out += &format!("mk3_panel = {}\n", self.mk3_panel);
        out += &format!("panel_viewport = {}\n", self.panel_viewport);
        out += &format!("jam_panel = {}\n", self.jam_panel);
        out += &format!("jam_panel_viewport = {}\n", self.jam_panel_viewport);
        out += &format!("jam_serve_token = {}\n", self.jam_serve_token);
        if let Some(port) = self.jam_serve {
            out += &format!("jam_serve = {port}\n");
        }
        if let Some(w) = self.dock_width {
            out += &format!("dock_width = {w}\n");
        }
        if let Some([x, y]) = self.jam_panel_pos {
            out += &format!("jam_panel_pos = {x}, {y}\n");
        }
        out += &format!("serve_token = {}\n", self.serve_token);
        if let Some([x, y]) = self.panel_pos {
            out += &format!("panel_pos = {x}, {y}\n");
        }
        if let Some(port) = self.serve {
            out += &format!("serve = {port}\n");
        }
        out += &format!("mikro_enabled = {}\n", self.mikro_enabled);
        for p in &self.pinned_pages {
            out += &format!("pinned_page = {p}\n");
        }
        if let Some(p) = &self.pinned_open
            && self.pinned_pages.contains(p)
        {
            out += &format!("pinned_open = {p}\n");
        }
        out += &format!(
            "metronome_volume = {}\nmetronome_auto = {}\nmetronome_ticks = {}\nmetronome_sound = {}\nmetronome_eighths = {}\nmetronome_swing = {}\nmetronome_advanced = {}\n",
            self.metronome_volume,
            self.metronome_auto,
            self.metronome_ticks,
            self.metronome_sound,
            self.metronome_eighths,
            self.metronome_swing,
            self.metronome_advanced
        );
        let (bars, beats, sixteenths) = self.pattern_length;
        out += &format!(
            "reload_last = {}\nauto_backup = {}\nduplicate_patterns = {}\nlink_duplicates = {}\npattern_length = {bars}:{beats}:{sixteenths}\npattern_grow = {}\ngroup_sound_auto_color = {}\nstems_as_samplers = {}\nstems_gpu = {}\nsmall_screen_workarounds = {}\n",
            self.reload_last,
            self.auto_backup,
            self.duplicate_patterns,
            self.link_duplicates,
            self.pattern_grow,
            self.group_sound_auto_color,
            self.stems_as_samplers,
            self.stems_gpu,
            self.small_screen_workarounds
        );
        if let Some(p) = &self.default_project {
            out += &format!("default_project = {}\n", p.display());
        }
        out += &format!("session_reserve_mb = {}\n", self.session_reserve_mb);
        if let Some(p) = &self.session_dir {
            out += &format!("session_dir = {}\n", p.display());
        }
        if self.stems_offered {
            out += "stems_offered = true\n";
        }
        out += &format!("input_level_1 = {}\ninput_level_2 = {}\n", self.input_levels[0], self.input_levels[1]);
        out += &format!(
            "velocity_scaling = {}\nled_brightness = {}\nstrip_position = {}\ntouch_auto_write = {}\n",
            self.velocity_scaling, self.led_brightness, self.strip_position, self.touch_auto_write
        );
        if let Some(h) = self.song_panel_h {
            out += &format!("song_panel_h = {h}\n");
        }
        out += &format!("mcp_enabled = {}\nmcp_port = {}\n", self.mcp_enabled, self.mcp_port);
        match self.controller {
            ControllerChoice::Automatic => out += "controller = automatic\n",
            ControllerChoice::Deckard => out += "controller = deckard\n",
            ControllerChoice::Scripts => out += "controller = scripts\n",
        }
        if self.controller_theme != CONTROLLER_THEME {
            out += &format!("controller_theme = {}\n", self.controller_theme);
        }
        if self.desktop_theme != "maschine" {
            out += &format!("desktop_theme = {}\n", self.desktop_theme);
        }
        if let Some(c) = self.desktop_background {
            out += &format!("desktop_background = {},{},{}\n", c[0], c[1], c[2]);
        }
        if let Some(c) = self.desktop_text {
            out += &format!("desktop_text = {},{},{}\n", c[0], c[1], c[2]);
        }
        if self.lcd_mode != "yellow" {
            out += &format!("lcd_mode = {}\n", self.lcd_mode);
        }
        let sync = match self.midi_sync {
            MidiSync::Off => "off",
            MidiSync::Send => "send",
            MidiSync::Receive => "receive",
        };
        out += &format!(
            "link = {}\nlink_start_stop = {}\nmidi_sync = {sync}\nclock_send_offset_ms = {}\nclock_receive_offset_ms = {}\n",
            self.link, self.link_start_stop, self.clock_send_offset_ms, self.clock_receive_offset_ms
        );
        if let Some(d) = self.output_chosen() {
            out += &format!("output_device = {d}\n");
        }
        if self.audio_driver == AudioDriver::Asio {
            out += "audio_driver = asio\n";
        }
        if let Some(d) = &self.asio_device {
            out += &format!("asio_device = {d}\n");
        }
        // Every device's routing, every route (so a later change of the defaults
        // leaves them as they were).
        let mut all = self.clone();
        all.keep_routing("in");
        all.keep_routing("out");
        for ((side, device), r) in &all.routings {
            let side = if side == "in" { "input" } else { "output" };
            for (i, ch) in r.routes.iter().enumerate() {
                out += &format!("{side}_route = {device}\t{i}:{}\n", ch.map_or("none".to_string(), |c| c.to_string()));
            }
            for (i, a) in r.aliases.iter().enumerate().filter(|(_, a)| !a.trim().is_empty()) {
                out += &format!("{side}_alias = {device}\t{i}:{}\n", a.trim());
            }
            for i in (0..r.cv_only.len()).filter(|&i| r.cv_only[i] && side == "output") {
                out += &format!("output_cv = {device}\t{i}:1\n");
            }
        }
        out
    }

    /// Whether `e` may be offered (its format is on, and it isn't switched off).
    pub fn allows(&self, e: &Entry) -> bool {
        let format_on = match e.kind {
            Kind::Vst3 => self.use_vst3,
            Kind::Vst2 => self.use_vst2,
            Kind::AudioUnit => self.use_au,
        };
        format_on && !self.disabled.contains(&key(e))
    }
}

/// Installed plug-ins, from the last scan (kept in `plugins.txt`), and a scan running.
#[derive(Default)]
pub struct Catalog {
    pub entries: Vec<Entry>,
    scanning: Option<Receiver<ScanMsg>>,
    pub status: String,
}

enum ScanMsg {
    Progress(String),
    /// The entries, each VST3 bundle with the stamp of its binary, and how many
    /// bundles were actually read (the rest came from the last scan).
    Done(Vec<Entry>, Vec<(String, String)>, usize),
}

impl Catalog {
    /// The catalogue from the last scan; scans if there was none.
    pub fn load(settings: &Settings) -> Catalog {
        let mut c = Catalog::default();
        if let Some(text) = file("plugins.txt").and_then(|f| std::fs::read_to_string(f).ok()) {
            c.entries = without_repeats(text.lines().filter(|l| !l.starts_with('#')).filter_map(Entry::from_line).collect());
        }
        deckard_plugins::module::set_scanned_classes(&c.entries);
        if c.entries.is_empty() || settings.scan_on_start {
            c.rescan(settings);
        }
        c
    }

    pub fn scanning(&self) -> bool {
        self.scanning.is_some()
    }

    /// A scan that just found `entries`, not taken up yet (tests).
    #[cfg(test)]
    pub(crate) fn scanned(entries: Vec<Entry>) -> Catalog {
        let (tx, rx) = channel();
        tx.send(ScanMsg::Done(entries, Vec::new(), 0)).unwrap();
        Catalog { scanning: Some(rx), ..Catalog::default() }
    }

    /// Scan again, in the background. A VST3 already scanned is kept when its binary
    /// and `moduleinfo.json` are unchanged, so a new plug-in is picked up and an
    /// updated one is read again, without loading the rest. Bundles without a
    /// `moduleinfo.json` are loaded by a helper process (this program with
    /// `--scan-vst3 <bundle>`), so a plug-in that crashes can't take the app down.
    pub fn rescan(&mut self, settings: &Settings) {
        if self.scanning.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let s = settings.clone();
        let old = std::fs::read_to_string(file("plugins.txt").unwrap_or_default()).unwrap_or_default();
        std::thread::spawn(move || {
            // Linux: Windows plug-ins installed into Wine are bridged first (yabridge
            // makes a bundle per plug-in in ~/.vst3/yabridge).
            if cfg!(target_os = "linux") && s.bridge_windows && crate::wine::sync_wanted() {
                let _ = tx.send(ScanMsg::Progress("Syncing Windows plug-ins (yabridge)…".into()));
                let _ = crate::wine::sync();
            }
            let known = known_bundles(&old);
            let _ = tx.send(ScanMsg::Progress("Checking plug-ins…".into()));
            let dirs = s.scan_dirs();
            let (entries, bundles, scanned) = collect_vst3(&dirs, &known, |b| {
                let _ = tx.send(ScanMsg::Progress(format!(
                    "Scanning {}",
                    b.file_name().map_or_else(|| b.display().to_string(), |n| n.to_string_lossy().into_owned())
                )));
            });
            let mut all: Vec<Entry> = entries.concat();
            // VST2 is named from its file, and Audio Units come from the system registry.
            // Neither loads the plug-in; listing them is how a new one is found.
            all.extend(scan::vst2_entries(&dirs));
            all.extend(scan::audio_units());
            let _ = tx.send(ScanMsg::Done(all, bundles, scanned));
        });
        self.scanning = Some(rx);
        self.status = "Checking plug-ins…".into();
    }

    /// Take up scan progress (call every frame).
    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.scanning else { return false };
        let mut changed = false;
        while let Ok(m) = rx.try_recv() {
            match m {
                ScanMsg::Progress(p) => self.status = p,
                ScanMsg::Done(entries, bundles, scanned) => {
                    // The cache: per VST3 bundle, the stamp of its binary and its entries.
                    let mut out = String::new();
                    for (b, t) in &bundles {
                        out += &format!("#bundle\t{b}\t{t}\n");
                        for e in entries.iter().filter(|e| e.kind == Kind::Vst3 && e.location == *b) {
                            out += &(e.to_line() + "\n");
                        }
                    }
                    out += "#other\t\t0\n";
                    for e in entries.iter().filter(|e| e.kind != Kind::Vst3) {
                        out += &(e.to_line() + "\n");
                    }
                    if let Some(f) = file("plugins.txt") {
                        if let Some(dir) = f.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(f, out);
                    }
                    self.status = if scanned == 0 {
                        format!("{} plug-ins, nothing new", entries.len())
                    } else {
                        format!("{} plug-ins, {scanned} scanned", entries.len())
                    };
                    deckard_plugins::module::set_scanned_classes(&entries);
                    self.entries = entries;
                    self.scanning = None;
                    changed = true;
                    break;
                }
            }
        }
        changed
    }
}

/// The VST3 bundles of the last scan (`plugins.txt`), with the stamp of their binary
/// and their entries. Only a bundle's own VST3 classes are its entries: the VST2s and
/// Audio Units after `#other` are listed afresh on every scan, and taking them as the
/// last bundle's would add another copy of each every time.
fn known_bundles(old: &str) -> Vec<(String, String, Vec<Entry>)> {
    let mut known: Vec<(String, String, Vec<Entry>)> = Vec::new();
    let mut in_bundle = false;
    for line in old.lines() {
        if let Some(rest) = line.strip_prefix("#bundle\t") {
            let (p, t) = rest.rsplit_once('\t').unwrap_or((rest, "0"));
            known.push((p.to_string(), t.to_string(), Vec::new()));
            in_bundle = true;
        } else if line.starts_with('#') {
            in_bundle = false;
        } else if let (true, Some(e), Some(last)) = (in_bundle, Entry::from_line(line), known.last_mut()) {
            if e.kind == Kind::Vst3 && e.location == last.0 {
                last.2.push(e);
            }
        }
    }
    known
}

/// `entries` with each plug-in once, in the order first seen (a cache written before
/// [`known_bundles`] kept only a bundle's own classes repeats every VST2 and AU).
fn without_repeats(entries: Vec<Entry>) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    entries.into_iter().filter(|e| seen.insert(e.to_line())).collect()
}

/// VST3 bundles in `dirs`: entries kept from `known` when the binary is unchanged,
/// and read otherwise. `on_scan` is told about each bundle that is read. Returns the
/// entries per bundle, each bundle's stamp, and how many were read.
fn collect_vst3(
    dirs: &[PathBuf],
    known: &[(String, String, Vec<Entry>)],
    mut on_scan: impl FnMut(&Path),
) -> (Vec<Vec<Entry>>, Vec<(String, String)>, usize) {
    let mut entries = Vec::new();
    let mut bundles = Vec::new();
    let mut scanned = 0;
    for b in scan::vst3_bundles(dirs) {
        let key = b.display().to_string();
        let stamp = scan::bundle_stamp(&b);
        let found = if let Some(e) = unchanged_scan(known, &key, &b, &stamp) {
            e.clone()
        } else {
            scanned += 1;
            on_scan(&b);
            if let Some(e) = scan::vst3_from_moduleinfo(&b) { e } else { scan_in_helper(&b) }
        };
        bundles.push((key, stamp));
        entries.push(found);
    }
    (entries, bundles, scanned)
}

/// What the last scan found in bundle `key`, if its binary is unchanged. A scan that
/// found nothing doesn't count: the helper was killed or crashed (a plug-in slow to
/// start, say), and the bundle is scanned again rather than left out for good.
fn unchanged_scan<'a>(known: &'a [(String, String, Vec<Entry>)], key: &str, bundle: &Path, stamp: &str) -> Option<&'a Vec<Entry>> {
    known.iter().find(|(p, saved, e)| p == key && !e.is_empty() && scan::stamp_matches(saved, bundle, stamp)).map(|(_, _, e)| e)
}

/// Run `--scan-vst3 <bundle>` in a helper process (20 s at most; 90 s for a yabridge
/// bundle, which starts Wine). What it printed before it hung or crashed still counts.
fn scan_in_helper(bundle: &Path) -> Vec<Entry> {
    let limit = if bundle.to_string_lossy().contains("yabridge") { 90 } else { 20 };
    let Ok(exe) = std::env::current_exe() else { return Vec::new() };
    let Ok(mut child) = std::process::Command::new(exe)
        .arg("--scan-vst3")
        .arg(bundle)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed().as_secs() < limit => std::thread::sleep(std::time::Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break;
            }
        }
    }
    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        use std::io::Read;
        let _ = out.read_to_string(&mut text);
    }
    text.lines().filter_map(Entry::from_line).collect()
}

/// `--scan-vst3 <bundle>`: print the bundle's classes, one [`Entry`] line each.
pub fn scan_vst3_main(bundle: &Path) -> i32 {
    match scan::vst3_by_loading(bundle) {
        // Not println!: if the app quit meanwhile, the pipe is closed and println!
        // would panic, and a panic leaves through the plug-ins' exit-time destructors.
        Ok(entries) => {
            use std::io::Write;
            let mut out = std::io::stdout().lock();
            let ok = entries.iter().all(|e| writeln!(out, "{}", e.to_line()).is_ok()) && out.flush().is_ok();
            if ok { 0 } else { 1 }
        }
        Err(e) => {
            use std::io::Write;
            let _ = writeln!(std::io::stderr(), "{e}");
            1
        }
    }
}

/// Whether DECKARD sets `model`'s LED level and display backlight. Only the MK3 is
/// measured (`docs/mk3-usb.md`: report `0xf3` for the LEDs, `0xf8`/`0xf9` byte 8 for the
/// screens). The Jam has no screens and palette-only LEDs, the Mikro MK3 a different panel
/// set, and the Studio, the Maschine+ and the older models have not been probed.
pub fn sets_brightness(model: &str) -> bool {
    model == "M3"
}

#[cfg(test)]
mod brightness_model_tests {
    use super::sets_brightness;

    /// Only the MK3's two brightnesses are DECKARD's to set, and only because they were
    /// measured: the rest of the models have not been probed (docs/mk3-usb.md).
    #[test]
    fn only_the_mk3_sets_brightness() {
        assert!(sets_brightness("M3"), "the MK3, measured on the rig");
        for other in ["MH1071", "MS1", "MJ1", "MM3", "M2", "M1", "MM2", "MM1"] {
            assert!(!sets_brightness(other), "{other} has no brightness DECKARD sets");
        }
    }
}

#[cfg(test)]
mod routing_tests {
    use super::*;

    /// Each interface keeps its routing: A set up, then B, then A again brings A's
    /// back; the saved text keeps both and the device last picked.
    #[test]
    fn each_device_keeps_its_routing() {
        let mut s = Settings::default();
        assert_eq!(s.output_routing[..3], [Some(0), Some(1), None], "Out 1 on channels 1-2, the rest not connected");
        s.set_output_device(Some("A".into()));
        s.output_routing[2] = Some(4);
        s.output_aliases[2] = "Monitors".into();
        s.set_output_device(Some("B".into()));
        assert_eq!(s.output_routing, default_routing(), "B starts from the defaults");
        s.output_routing[0] = None;
        s.set_output_device(Some("A".into()));
        assert_eq!((s.output_routing[2], s.output_aliases[2].as_str()), (Some(4), "Monitors"), "A's own");
        s.input_aliases[1] = "Vocal".into();
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.output_device.as_deref(), Some("A"), "the last device picked");
        assert_eq!((back.output_routing[2], back.output_aliases[2].as_str()), (Some(4), "Monitors"));
        assert_eq!(back.input_name(1), "Vocal");
        let mut back = back;
        back.set_output_device(Some("B".into()));
        assert_eq!(back.output_routing[0], None, "B's own, saved too");
    }

    #[test]
    fn cv_only_is_kept_per_device_and_makes_a_mask() {
        let mut s = Settings::default();
        s.set_output_device(Some("A".into()));
        s.output_cv_only[2] = true;
        s.output_cv_only[3] = true;
        assert_eq!(s.cv_mask(), 0b1100);
        assert_eq!(s.cv_channels(), vec![2, 3]);
        s.set_output_device(Some("B".into()));
        assert_eq!(s.cv_mask(), 0, "B starts with none");
        s.output_cv_only[0] = true;
        s.set_output_device(Some("A".into()));
        assert_eq!(s.cv_channels(), vec![2, 3], "A's own");
        let mut back = Settings::parse(&s.to_text());
        assert_eq!(back.cv_channels(), vec![2, 3], "A's, saved");
        back.set_output_device(Some("B".into()));
        assert_eq!(back.cv_channels(), vec![0], "B's own, saved too");
    }

    #[test]
    fn a_pair_with_a_cv_only_side_is_not_offered_to_audio() {
        let mut s = Settings::default();
        s.output_routing[2] = Some(2);
        s.output_routing[3] = Some(3);
        assert!(s.output_pair_on(1));
        s.output_cv_only[2] = true;
        assert!(!s.output_pair_on(1));
    }

    #[test]
    fn the_masters_and_cues_channels_cannot_be_marked() {
        let s = Settings::default();
        let p = Project { master_output: AudioDest::Ext(0), cue_output: AudioDest::Ext(4), ..Default::default() };
        assert!(!s.may_mark_cv_only(&p, 1));
        assert!(!s.may_mark_cv_only(&p, 8));
        assert!(s.may_mark_cv_only(&p, 2));
    }

    #[test]
    fn audio_sent_to_a_cv_only_pair_is_found() {
        let mut s = Settings::default();
        let p = Project { master_output: AudioDest::Ext(0), cue_output: AudioDest::Ext(4), ..Default::default() };
        assert!(s.audio_on_cv_only(&p).is_empty());
        s.output_cv_only[9] = true;
        assert_eq!(s.audio_on_cv_only(&p), vec![4]);
    }

    /// The driver asked for and the ASIO driver picked come back; settings that never
    /// asked for ASIO don't mention it.
    #[test]
    fn audio_driver_round_trips() {
        let text = Settings::default().to_text();
        assert!(!text.contains("audio_driver") && !text.contains("asio_device"), "{text}");
        assert_eq!(Settings::parse(&text).audio_driver, AudioDriver::System);
        let mut s = Settings::default();
        s.set_output_device(Some("Speakers (BEHRINGER UMC 204HD 192k)".into()));
        s.set_audio_driver(AudioDriver::Asio);
        s.set_asio_device(Some("UMC ASIO Driver".into()));
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.audio_driver, AudioDriver::Asio);
        assert_eq!(back.asio_device.as_deref(), Some("UMC ASIO Driver"));
        assert_eq!(back.output_device.as_deref(), Some("Speakers (BEHRINGER UMC 204HD 192k)"), "the system driver's device is kept");
        // Back to the system's: ASIO's device is kept for next time, and isn't asked for.
        let mut s = back;
        s.set_audio_driver(AudioDriver::System);
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.audio_driver, AudioDriver::System);
        assert_eq!(back.asio_device.as_deref(), Some("UMC ASIO Driver"));
    }

    /// Each driver's devices keep their routing, and the ASIO driver has one routing for
    /// each side, saved like any other device's.
    #[test]
    fn asio_keeps_its_own_routing() {
        let mut s = Settings::default();
        s.set_output_device(Some("Speakers".into()));
        s.output_routing[0] = Some(1);
        s.set_audio_driver(AudioDriver::Asio);
        s.set_asio_device(Some("UMC ASIO Driver".into()));
        assert_eq!(s.output_routing, default_routing(), "the ASIO driver starts from the defaults");
        s.output_routing[0] = Some(2);
        s.input_routing[0] = Some(3);
        let mut back = Settings::parse(&s.to_text());
        assert_eq!((back.output_routing[0], back.input_routing[0]), (Some(2), Some(3)), "the ASIO driver's own");
        back.set_audio_driver(AudioDriver::System);
        assert_eq!(back.output_routing[0], Some(1), "the system driver's device's own");
        back.set_audio_driver(AudioDriver::Asio);
        assert_eq!(back.output_routing[0], Some(2));
    }

    #[test]
    fn group_load_options_round_trip_and_default_on() {
        let s = Settings::parse("");
        assert!(s.load_group_routing && s.load_group_patterns);
        assert!(!s.to_text().contains("load_group"), "defaults aren't written");
        for (routing, patterns) in [(false, true), (true, false), (false, false)] {
            let s = Settings { load_group_routing: routing, load_group_patterns: patterns, ..Settings::default() };
            let back = Settings::parse(&s.to_text());
            assert_eq!((back.load_group_routing, back.load_group_patterns), (routing, patterns));
        }
    }

    #[test]
    fn small_screen_workarounds_round_trip() {
        let mut s = Settings::default();
        assert!(!Settings::parse(&s.to_text()).small_screen_workarounds);
        s.small_screen_workarounds = true;
        assert!(Settings::parse(&s.to_text()).small_screen_workarounds);
    }

    #[test]
    fn controller_setting_round_trips() {
        // A new install: DECKARD's own layer, in Palenight.
        assert_eq!(Settings::default().controller, ControllerChoice::Deckard);
        assert_eq!(Settings::parse("").controller, ControllerChoice::Deckard);
        assert_eq!(Settings::parse("").controller_theme, "palenight");
        assert_eq!(Settings::parse("").desktop_theme, "maschine");
        for c in [ControllerChoice::Automatic, ControllerChoice::Deckard, ControllerChoice::Scripts] {
            let s = Settings { controller: c, ..Settings::default() };
            assert_eq!(Settings::parse(&s.to_text()).controller, c);
        }
        for theme in ["solarized_dark", "maschine", "palenight"] {
            let s = Settings { controller_theme: theme.into(), ..Settings::default() };
            assert_eq!(Settings::parse(&s.to_text()).controller_theme, theme);
        }
        let lcd = Settings { lcd_mode: "blue".into(), desktop_theme: "lcd".into(), ..Settings::default() };
        assert_eq!(Settings::parse(&lcd.to_text()).lcd_mode, "blue");
        assert_eq!(Settings::parse(&lcd.to_text()).desktop_theme, "lcd");
        assert_eq!(Settings::parse(&lcd.to_text()).controller_theme, "palenight", "the window's theme does not change the controller");
        let painted = Settings { desktop_background: Some([12, 16, 24]), desktop_text: Some([220, 224, 230]), ..Settings::default() };
        let back = Settings::parse(&painted.to_text());
        assert_eq!((back.desktop_background, back.desktop_text), (Some([12, 16, 24]), Some([220, 224, 230])));
        assert_eq!(Settings::parse("lcd_mode = white").lcd_mode, "yellow");
        assert_eq!(Settings::parse("lcd_mode = purple").lcd_mode, "yellow");
    }

    /// Settings saved before devices kept their own routing: the input device's routes
    /// are as they were (straight through, but for the ones listed).
    #[test]
    fn old_input_routes_are_kept() {
        let s = Settings::parse("input_device = Box\ninput_route = 3:none\n");
        assert_eq!(s.input_routing[..5], [Some(0), Some(1), Some(2), None, Some(4)]);
        assert_eq!(s.output_routing, default_routing());
    }

    /// Names: an alias, else the channel's own; a pair is its alias when both sides
    /// share it, else both names. Not connected: not offered.
    #[test]
    fn aliases_name_channels_and_pairs() {
        let mut s = Settings::default();
        assert_eq!((s.input_name(3), s.input_pair_name(1), s.output_pair_name(1)), ("In 2 R".into(), "In 2 L+R".into(), "Ext. 2".into()));
        s.input_aliases[2] = "Synth L".into();
        assert_eq!(s.input_pair_name(1), "Synth L / In 2 R");
        s.output_aliases[0] = "Main".into();
        s.output_aliases[1] = "Main".into();
        assert_eq!(s.output_pair_name(0), "Main");
        assert!(s.input_pair_on(0) && !s.input_pair_on(1) && s.output_pair_on(0) && !s.output_pair_on(1));
    }
}

#[cfg(test)]
mod catalog_tests {
    use super::{Entry, Kind, collect_vst3, unchanged_scan};
    use std::fs;
    use std::path::Path;

    fn entry() -> Entry {
        Entry { kind: Kind::Vst3, vendor: "V".into(), name: "P".into(), instrument: true, location: "a.vst3".into(), cid: "00".into() }
    }

    #[test]
    fn a_scan_that_found_nothing_is_tried_again() {
        let entry = entry();
        let known =
            vec![("a.vst3".to_string(), "5-1+0-0".into(), vec![entry.clone()]), ("failed.vst3".to_string(), "5-1+0-0".into(), Vec::new())];
        let same = Path::new("a.vst3");
        assert_eq!(unchanged_scan(&known, "a.vst3", same, "5-1+0-0"), Some(&vec![entry]));
        assert_eq!(unchanged_scan(&known, "a.vst3", same, "9-2+0-0"), None, "the bundle changed");
        assert_eq!(unchanged_scan(&known, "failed.vst3", Path::new("failed.vst3"), "5-1+0-0"), None);
        assert_eq!(unchanged_scan(&known, "new.vst3", Path::new("new.vst3"), "5-1+0-0"), None);
    }

    /// A folder of bundles: an unchanged one is kept, a new one and a changed one are
    /// read, and a scan that found nothing is read again.
    #[test]
    fn only_new_or_changed_bundles_are_read() {
        let root = std::env::temp_dir().join(format!("deckard-scan-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let info = |name: &str, plug: &str| {
            let bundle = root.join(name);
            let file = bundle.join("Contents/Resources/moduleinfo.json");
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(
                &file,
                format!(
                    r#"{{"Factory Info":{{"Vendor":"V"}},"Classes":[{{"Category":"Audio Module Class","Name":"{plug}","CID":"AA","Sub Categories":["Instrument"]}}]}}"#
                ),
            )
            .unwrap();
            bundle
        };
        let kept = info("Kept.vst3", "Kept");
        let changed = info("Changed.vst3", "Changed");
        info("New.vst3", "New");
        let stamp = |b: &Path| deckard_plugins::scan::bundle_stamp(b);
        let known = vec![
            (kept.display().to_string(), stamp(&kept), vec![entry()]),
            (changed.display().to_string(), "not-the-stamp".into(), vec![entry()]),
            (root.join("Empty.vst3").display().to_string(), stamp(&changed), Vec::new()),
        ];
        // Empty.vst3 is not on disk; its failed scan is not in this folder. The changed
        // bundle is on disk with a stamp that doesn't match.
        let mut read = Vec::new();
        let (entries, _, scanned) =
            collect_vst3(&[root.clone()], &known, |b| read.push(b.file_name().unwrap().to_string_lossy().into_owned()));
        let names: Vec<_> = entries.iter().flatten().map(|e| e.name.clone()).collect();
        assert_eq!(scanned, 2, "the kept bundle is not read");
        assert!(!names.iter().any(|n| n == "Kept"));
        assert!(names.iter().any(|n| n == "P"), "the kept bundle's cached entry");
        assert!(names.iter().any(|n| n == "Changed"));
        assert!(names.iter().any(|n| n == "New"));
        assert_eq!(read, vec!["Changed.vst3".to_string(), "New.vst3".to_string()]);
        let _ = fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
#[path = "plugin_cache_tests.rs"]
mod plugin_cache_tests;

#[cfg(test)]
mod recording_tests {
    #[test]
    fn recording_preferences_are_kept() {
        let mut s = super::Settings::default();
        assert_eq!((s.count_in_bars, s.input_quantize), (1, false));
        s.count_in_bars = 4;
        s.input_quantize = true;
        let back = super::Settings::parse(&s.to_text());
        assert_eq!((back.count_in_bars, back.input_quantize), (4, true));
    }
}

#[cfg(test)]
mod tablet_port_tests {
    /// The tablet's port is remembered: a home-screen icon saves host, port and token together, so
    /// a setting that did not survive a save would bury every saved address.
    #[test]
    fn the_tablet_port_survives_a_save() {
        let mut s = super::Settings::default();
        assert_eq!(s.tablet_port, super::DEFAULT_TABLET_PORT);
        s.tablet_port = 9100;
        assert_eq!(super::Settings::parse(&s.to_text()).tablet_port, 9100, "the port is written and read back");
        // A default needs no line: the file stays as short as it was.
        assert!(!super::Settings::default().to_text().contains("tablet_port"), "the default is implicit");
    }

    /// The choice of panel is remembered too: the daily path is press Start, not choose again.
    #[test]
    fn the_tablet_panel_survives_a_save() {
        let mut s = super::Settings::default();
        assert_eq!(s.tablet_panel, crate::tablet_view::Panel::default(), "the Jam is the default");
        s.tablet_panel = crate::tablet_view::Panel::Both;
        assert_eq!(super::Settings::parse(&s.to_text()).tablet_panel, crate::tablet_view::Panel::Both);
        assert_eq!(super::Settings::parse("tablet_panel = nope\n").tablet_panel, crate::tablet_view::Panel::default());
    }
}

#[cfg(test)]
mod sync_tests {
    use super::{MidiSync, Settings};

    /// The standard folders are scanned whatever the settings say (a settings file
    /// from an older build, or from another platform, listed its own); only folders
    /// added in Preferences are saved.
    #[test]
    fn standard_folders_are_always_scanned_and_only_additions_saved() {
        let standard = Settings::standard_dirs();
        assert!(!standard.is_empty());
        assert!(Settings::default().dirs.is_empty());
        assert_eq!(Settings::default().scan_dirs(), standard);
        let foreign = std::path::PathBuf::from("/Library/Audio/Plug-Ins/VST3 from a Mac");
        let text = format!("dir = {}\ndir = {}\ndir = {}\n", standard[0].display(), foreign.display(), foreign.display());
        let s = Settings::parse(&text);
        assert_eq!(s.dirs, vec![foreign.clone()], "the standard folder isn't an addition; the addition once");
        let scanned = s.scan_dirs();
        assert_eq!(&scanned[..standard.len()], &standard[..]);
        assert_eq!(scanned.last(), Some(&foreign));
        let saved = s.to_text();
        assert!(saved.contains("dir = /Library/Audio/Plug-Ins/VST3 from a Mac\n"));
        assert_eq!(saved.matches("\ndir = ").count(), 1, "only the addition is saved:\n{saved}");
        assert!(!saved.contains("dirs = none"));
        assert_eq!(Settings::parse(&saved).dirs, s.dirs);
        // An old file saying there are no folders at all: the standard ones still.
        assert_eq!(Settings::parse("dirs = none\n").scan_dirs(), standard);
    }

    /// The default project (Preferences ▸ General, BUGS #10): none unless set.
    #[test]
    fn app_icon_round_trips() {
        use crate::icon::Style;
        assert_eq!(Settings::parse("").app_icon, Style::Television);
        let s = Settings { app_icon: Style::Letter, ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_text()).app_icon, Style::Letter);
        assert_eq!(Settings::parse("app_icon = gone").app_icon, Style::Television, "an unknown one: the default");
    }

    #[test]
    fn last_version_round_trips() {
        assert_eq!(Settings::parse("").last_version, "");
        let s = Settings { last_version: "0.2.0".into(), ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_text()).last_version, "0.2.0");
    }

    #[test]
    fn session_settings_round_trip() {
        let mut s = Settings::default();
        assert_eq!(s.session_reserve_mb, 1024);
        assert_eq!(s.session_dir, None);
        s.session_reserve_mb = 2048;
        s.session_dir = Some(std::path::PathBuf::from("/tmp/sets"));
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.session_reserve_mb, 2048);
        assert_eq!(back.session_dir, Some(std::path::PathBuf::from("/tmp/sets")));
    }

    #[test]
    fn default_project_round_trips() {
        assert_eq!(Settings::default().default_project, None);
        let s = Settings::parse("default_project = /Users/me/Template Song.mxprj\n");
        assert_eq!(s.default_project.as_deref(), Some(std::path::Path::new("/Users/me/Template Song.mxprj")));
        assert_eq!(Settings::parse(&s.to_text()).default_project, s.default_project);
        assert_eq!(Settings::parse(&Settings::default().to_text()).default_project, None);
    }

    /// The divider above the pattern editor stays where it was dragged; never dragged, the
    /// window's size decides.
    #[test]
    fn song_panel_height_round_trips() {
        assert_eq!(Settings::parse(&Settings::default().to_text()).song_panel_h, None);
        let s = Settings { song_panel_h: Some(412.5), ..Settings::default() };
        assert_eq!(Settings::parse(&s.to_text()).song_panel_h, Some(412.5));
        assert_eq!(Settings::parse("song_panel_h = nonsense\n").song_panel_h, None);
        assert_eq!(Settings::parse("song_panel_h = inf\n").song_panel_h, None);
    }

    /// Render ahead (Preferences ▸ Audio): off unless chosen (every sound plays live,
    /// as in Maschine); a choice is kept.
    #[test]
    fn render_ahead_is_off_by_default() {
        assert_eq!(Settings::default().render_ahead_ms, 0);
        assert_eq!(Settings::parse("").render_ahead_ms, 0);
        let s = Settings::parse("render_ahead_ms = 20\n");
        assert_eq!(Settings::parse(&s.to_text()).render_ahead_ms, 20);
    }

    /// MPE inputs (Preferences ▸ MIDI): each port's member bend range.
    #[test]
    fn mpe_setting_round_trips() {
        let s = Settings::parse("mpe = 48 Hydrasynth Explorer\nmpe = 24 Seaboard\n");
        assert_eq!(s.mpe.get("Hydrasynth Explorer"), Some(&48));
        assert_eq!(s.mpe.get("Seaboard"), Some(&24));
        let back = Settings::parse(&s.to_text());
        assert_eq!(back.mpe, s.mpe);
        assert!(Settings::default().mpe.is_empty(), "off by default");
    }

    /// MPE outputs (Preferences ▸ MIDI): each port's member bend range; DECKARD sets
    /// MPE synths up unless switched off.
    #[test]
    fn drum_tracks_round_trip() {
        let s = Settings::parse("drum_track = 1 launchpad_pro_mk3\n");
        assert_eq!(s.drum_tracks.get("launchpad_pro_mk3"), Some(&1));
        assert_eq!(Settings::parse(&s.to_text()).drum_tracks, s.drum_tracks);
    }

    #[test]
    fn drum_channels_round_trip() {
        assert!(Settings::default().drum_channels.is_empty(), "off");
        let s = Settings::parse("drum_channel = 10 launchpad_pro_mk3\ndrum_channel = 99 other\n");
        assert_eq!(s.drum_channels.get("launchpad_pro_mk3"), Some(&10));
        assert_eq!(s.drum_channels.get("other"), Some(&16), "clamped");
        assert_eq!(Settings::parse(&s.to_text()).drum_channels, s.drum_channels);
    }

    #[test]
    fn mpe_out_settings_round_trip() {
        let d = Settings::default();
        assert!(d.mpe_out.is_empty() && d.mpe_setup, "normal ports, set-up on");
        let s = Settings::parse("mpe_out = 48 Hydrasynth Explorer\nmpe_setup = false\n");
        assert_eq!(s.mpe_out.get("Hydrasynth Explorer"), Some(&48));
        assert!(!s.mpe_setup);
        let back = Settings::parse(&s.to_text());
        assert_eq!((back.mpe_out, back.mpe_setup), (s.mpe_out, false));
        assert!(Settings::parse(&d.to_text()).mpe_setup);
    }

    /// Link and MIDI sync (Preferences ▸ MIDI): off by default, kept as set; offsets
    /// stay in Maschine's ranges.
    #[test]
    fn sync_preferences_are_kept() {
        let mut s = Settings::default();
        assert_eq!((s.link, s.link_start_stop, s.midi_sync), (false, false, MidiSync::Off));
        assert_eq!((s.clock_send_offset_ms, s.clock_receive_offset_ms), (0, 0));
        s.link = true;
        s.link_start_stop = true;
        s.midi_sync = MidiSync::Send;
        s.clock_send_offset_ms = 12;
        s.clock_receive_offset_ms = -30;
        let back = Settings::parse(&s.to_text());
        assert_eq!((back.link, back.link_start_stop, back.midi_sync), (true, true, MidiSync::Send));
        assert_eq!((back.clock_send_offset_ms, back.clock_receive_offset_ms), (12, -30));
        let s = Settings::parse("midi_sync = receive\nclock_send_offset_ms = 900\nclock_receive_offset_ms = -500\n");
        assert_eq!((s.midi_sync, s.clock_send_offset_ms, s.clock_receive_offset_ms), (MidiSync::Receive, 200, -100));
    }
}

#[cfg(test)]
mod wine_tests {
    use super::Settings;

    /// Syncing Windows plug-ins before a rescan (Linux) is on unless switched off, and
    /// The pattern editor's Audition is on, and its Pad view and the pads' pinned
    /// focus off, unless set: also for a settings file from before them.
    #[test]
    fn audition_is_on_and_the_pad_view_and_pinned_focus_off_unless_set() {
        let mut s = Settings::default();
        assert!(s.audition && !s.pad_view && !s.focus_pinned);
        let old = Settings::parse("");
        assert!(old.audition && !old.pad_view && !old.focus_pinned, "a settings file from before");
        (s.audition, s.pad_view, s.focus_pinned) = (false, true, true);
        let back = Settings::parse(&s.to_text());
        assert!(!back.audition && back.pad_view && back.focus_pinned);
    }

    #[test]
    fn the_focus_follows_unless_switched_off() {
        let mut s = Settings::default();
        assert!(s.focus_follows);
        assert!(Settings::parse("").focus_follows, "a settings file from before");
        s.focus_follows = false;
        assert!(!Settings::parse(&s.to_text()).focus_follows);
    }

    #[test]
    fn touchstrips_are_absolute_unless_switched_on() {
        let mut s = Settings::default();
        assert!(!s.relative_strips);
        assert!(!s.mk3_panel, "no panel unless asked for");
        assert_eq!(s.serve, None, "and nothing served");
        assert!(!Settings::parse("").relative_strips, "a settings file from before");
        s.relative_strips = true;
        assert!(Settings::parse(&s.to_text()).relative_strips);
    }

    #[test]
    fn group_sound_auto_color_is_off_unless_switched_on() {
        let mut s = Settings::default();
        assert!(!s.group_sound_auto_color);
        assert!(!Settings::parse("").group_sound_auto_color, "a settings file from before");
        s.group_sound_auto_color = true;
        assert!(Settings::parse(&s.to_text()).group_sound_auto_color);
    }

    #[test]
    fn stems_as_samplers_is_on_unless_switched_off() {
        let mut s = Settings::default();
        assert!(s.stems_as_samplers);
        assert!(Settings::parse("").stems_as_samplers, "a settings file from before");
        s.stems_as_samplers = false;
        assert!(!Settings::parse(&s.to_text()).stems_as_samplers);
    }

    #[test]
    fn stems_gpu_is_on_unless_switched_off() {
        let mut s = Settings::default();
        assert!(s.stems_gpu);
        assert!(Settings::parse("").stems_gpu, "a settings file from before");
        s.stems_gpu = false;
        assert!(!Settings::parse(&s.to_text()).stems_gpu);
    }

    /// only "off" is written, so other systems' settings files don't change.
    #[test]
    fn bridging_windows_plugins_is_on_unless_switched_off() {
        let mut s = Settings::default();
        assert!(s.bridge_windows);
        assert!(!s.to_text().contains("bridge_windows"));
        s.bridge_windows = false;
        assert!(s.to_text().contains("bridge_windows = false\n"));
        assert!(!Settings::parse(&s.to_text()).bridge_windows);
        assert!(Settings::parse("").bridge_windows);
    }
}

/// The Jam's on-screen overlay, as a preference.
#[cfg(test)]
mod overlay_tests {
    use super::Settings;

    /// The overlay can be switched off, and stays off across a save. (Off does not stop the
    /// pages: it is the overlay that goes, not the controller.)
    #[test]
    fn the_overlay_can_be_switched_off() {
        let mut s = Settings::default();
        assert!(s.show_overlay, "on by default: the overlay is a Jam's only display");
        s.show_overlay = false;
        assert!(s.to_text().contains("show_overlay = false\n"));
        assert!(!Settings::parse(&s.to_text()).show_overlay);
        assert!(Settings::parse("").show_overlay, "and on for anyone who never set it");
    }

    #[test]
    fn drag_out_dir_round_trips() {
        let mut s = Settings::default();
        assert!(s.drag_out_dir.is_none());
        s.drag_out_dir = Some(std::path::PathBuf::from("/tmp/slices"));
        let t = s.to_text();
        assert!(t.contains("drag_out_dir = /tmp/slices\n"));
        assert_eq!(Settings::parse(&t).drag_out_dir, Some(std::path::PathBuf::from("/tmp/slices")));
        assert_eq!(Settings::parse("").drag_out_dir, None);
    }
}
