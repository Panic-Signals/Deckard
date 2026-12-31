//! DECKARD's own MK3 controller layer (docs/superpowers/specs/
//! 2026-10-25-controller-layer-design.md): the MK3 working with no Maschine install.
//!
//! The behaviour is DECKARD's own Lua scripts, one file per page (`lua/`, shipped in the
//! binary), which a user folder can replace file by file. This crate runs them: MK3
//! events and a [`View`] of the app go in; [`Action`]s for the app, the LEDs, the pads'
//! setup and both screens come out. The scripts' API is `docs/controller-api.md`.
//! Nothing here is from NI's controller scripts.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use deckard_mk3::Event;
use deckard_mk3::leds::Leds;
use mlua::{Function, Lua, LuaOptions, StdLib, Table, Value};

mod api;
mod console;
#[cfg(test)]
mod console_tests;
pub mod device;
pub mod lcd;
mod leds;
mod names;
pub mod pad_pictures;
mod screen;
mod screen_pace;
mod sources;
mod sources_watch;
pub mod system_theme;
#[cfg(test)]
mod system_theme_tests;
pub mod theme_file;
pub mod widget;

pub use screen::{DrawOp, FONTS, HEIGHT as SCREEN_HEIGHT, PICTURE_ALPHA, Picture, WIDTH as SCREEN_WIDTH};
pub use sources::SHIPPED;

/// How the last save under a typed name went (the naming page, FILE ▸ SAVE AS and SAVE
/// COPY on the displays).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NamingView {
    /// The name asked for is a project already there: replace it?
    pub taken: String,
    /// Counts the saves made: the page closes when it goes up.
    pub saved: u32,
    /// Why the last one wasn't saved.
    pub error: String,
}

/// A Wi-Fi network around (Settings ▸ WI-FI).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WifiNetwork {
    pub ssid: String,
    /// 0–100.
    pub signal: u8,
    /// It needs a password.
    pub secure: bool,
    /// Connected to it now.
    pub in_use: bool,
    /// Joined before: it connects without the password.
    pub saved: bool,
}

/// Wi-Fi, where DECKARD sets it (the Maschine+).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WifiView {
    /// There is Wi-Fi to set here.
    pub available: bool,
    /// A search or a connection is under way.
    pub busy: bool,
    pub networks: Vec<WifiNetwork>,
    /// How it is ("Connected to Home (192.168.1.23)", "Searching…").
    pub status: String,
    /// The Maschine+ is a hotspot, its network named `hotspot_name`, joined with
    /// `hotspot_password`.
    pub hotspot: bool,
    pub hotspot_name: String,
    pub hotspot_password: String,
    /// The Maschine+'s address on the network it's on (or its hotspot's).
    pub address: String,
    /// SSH can be switched here; it's on; root's password (empty: none kept yet), also
    /// while it's off.
    pub ssh_available: bool,
    pub ssh: bool,
    pub ssh_password: String,
    /// The file server can be switched here; it's on, answering on `files_port`.
    pub files_available: bool,
    pub files: bool,
    pub files_port: u16,
    /// The file pages' password (empty: none kept yet), also while they're off.
    pub files_password: String,
    /// The desktops paired for sync (their names).
    pub paired: Vec<String>,
}

/// The Jam's page, shared with a tablet or phone (Settings ▸ VIRTUAL JAM).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct JamShareView {
    pub on: bool,
    /// Where the page is ("192.168.1.82:8787"), and the code it asks for when it's typed.
    pub address: String,
    pub code: String,
    /// How many are on it.
    pub connected: usize,
    /// What's wrong, if something is.
    pub note: String,
    /// The QR code that joins it, its quiet zone included: a row of '1' (black) and '0'
    /// each. Empty: no address to join at.
    pub qr: std::sync::Arc<Vec<String>>,
}

/// Native Instruments' plug-ins on the Maschine+, activated for the drive with the owner's
/// account (Settings ▸ NI ACCOUNT).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NiView {
    /// They're activated here (elsewhere, Native Access does it).
    pub available: bool,
    pub busy: bool,
    pub status: String,
    /// Signed in as (empty: not signed in).
    pub account: String,
    /// The code to approve, and where (empty: none waits); the same address, the code in
    /// it, as a QR code ([`JamShareView::qr`]).
    pub code: String,
    pub address: String,
    pub qr: std::sync::Arc<Vec<String>>,
    /// Activated since DECKARD started: the plug-ins find it once it starts again.
    pub restart: bool,
    pub products: Vec<NiProduct>,
}

/// An installed product and how it is ("Activated").
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NiProduct {
    pub title: String,
    pub tag: String,
}

/// What Settings ▸ NI ACCOUNT asks for: signing in and activating, signing out, stopping
/// what it does, or DECKARD started again.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NiAsk {
    SignIn,
    SignOut,
    Cancel,
    Restart,
}

/// FILE ▸ FOLDERS: one folder's folders and projects, under the top one (the SD card
/// on the Maschine+, the home folder elsewhere).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct FolderView {
    /// The top folder's name, as shown ("SD card").
    pub root: String,
    /// The folder shown, under the top one ("old songs/2019"; empty at the top).
    pub path: String,
    /// It's the top one: nothing further up.
    pub top: bool,
    /// Its folders, then its projects (without ".mxprj").
    pub entries: Vec<FolderEntry>,
    /// The folder just come back up from, to be chosen again.
    pub from: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct FolderEntry {
    pub name: String,
    pub folder: bool,
}

/// The app's question about unsaved changes (before New, Open, Revert or Quit).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AskView {
    /// As the app's dialog words it.
    pub question: String,
    /// Reverting: there is nothing to save, only to go on or not.
    pub revert: bool,
}

/// A bounce the app is asking about or running (the Bounce page shows over the others).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BounceView {
    /// How far it is (0..1) once allowed; `None` while its question waits.
    pub progress: Option<f64>,
}

/// What the layer shows of the app, filled by the app each frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    pub project: String,
    pub tempo: f64,
    /// The song's swing, 0–100 %.
    pub swing: f64,
    /// The focused sound's Variation settings, when there is a sound to show.
    pub variation: Option<VariationView>,
    /// The master level as stored (0..1, 0.75 unity).
    pub master_volume: f64,
    /// The master level in dB (−∞ silent).
    pub master_db: f64,
    /// The audio thread's load (0..1, whole percents) for the CPU meter; `None` with no
    /// audio out.
    pub cpu_load: Option<f32>,
    pub playing: bool,
    pub recording: bool,
    pub looping: bool,
    pub metronome: bool,
    pub auto_write: bool,
    /// When the Smart Strip shows the play position with no strip mode on: 0 never, 1
    /// while recording, 2 while playing (HARDWARE's SHOW POSITION).
    pub strip_position: i64,
    /// Touch Auto-write: a knob touched with Auto-write on writes its modulation.
    pub touch_auto_write: bool,
    /// The focus stays where it's put: picking another group's pattern doesn't move it.
    pub keep_focus: bool,
    /// The pads' Focus mode is Pinned: a pad's hit doesn't focus its sound (On Trigger
    /// does). The app's, as its Pad view's On Focus shows it.
    pub focus_pinned: bool,
    /// A touchstrip moves its value by the finger's travel instead of setting it where it lands.
    pub relative_strips: bool,
    pub fixed_velocity: bool,
    /// The velocity the pads play with Fixed Velocity on (0–127).
    pub velocity: i64,
    /// The master channel's and cue bus's meters (left, right; amplitude), the cue's level
    /// as stored, and the first two stereo inputs' meters and levels as stored, for a
    /// controller with meters of its own.
    pub master_meter: (f32, f32),
    pub cue_meter: (f32, f32),
    pub cue_level: f64,
    pub input_meters: [(f32, f32); 2],
    pub input_levels: [f64; 2],
    /// Keyboard and Chords mode's root (MIDI note).
    pub scale_root: i64,
    /// Keyboard and Chords mode's scale: its bank (0 Main … 7 Minor) and its place in
    /// the bank (0..15), as `deckard_model::scale_tables` lists them.
    pub scale_bank: i64,
    pub scale_kind: i64,
    /// The software's piano roll is folded to the scale (Fold to Scale): Keyboard mode's
    /// rows on the screens are too.
    pub scale_fold: bool,
    /// The user chords: 16 sets of 12, each the semitones above the root it plays
    /// (none: an empty chord).
    pub user_chords: Vec<Vec<Vec<i64>>>,
    /// Follow: the software's views follow the playhead.
    pub follow: bool,
    /// The grids the Grid page (SHIFT + FOLLOW) sets.
    pub grid: GridView,
    /// The projects opened lately, most recent first (their names).
    pub recent: Vec<String>,
    /// The question about unsaved changes that waits for its answer, if one does.
    pub ask: Option<AskView>,
    /// The bounce asked about or running, if one is.
    pub bounce: Option<BounceView>,
    /// The project has a file: SAVE saves it there (else it's named first).
    pub project_file: bool,
    pub wifi: WifiView,
    pub jam_share: JamShareView,
    pub ni: NiView,
    pub naming: NamingView,
    /// FILE ▸ FOLDERS.
    pub folders: FolderView,
    /// A message for a few seconds, shown in the info bar in the name's place (a
    /// project's plug-ins that aren't available).
    pub notice: Option<String>,
    /// What the Settings page (SETTINGS) shows.
    pub settings: SettingsView,
    /// Lock's snapshots and settings.
    pub lock: LockView,
    /// The project's LFOs (by pad), and the pad the software panel and the MK3 show.
    pub lfos: Vec<LfoView>,
    pub lfo_focus: usize,
    /// The mod matrix page's slots: every route in the project (by group, sound and the
    /// route's place on the sound), then the slot being made or an empty one.
    pub mod_slots: Vec<ModSlotView>,
    /// Note Repeat's and the Arp's settings (NOTE REPEAT).
    pub note_repeat: RepeatView,
    /// Ticks (960 a quarter) into what plays, while playing.
    pub position: Option<i64>,
    /// How far through its pattern the focused group is (0..1), while playing.
    pub progress: Option<f64>,
    pub numerator: i64,
    pub denominator: i64,
    pub groups: Vec<GroupView>,
    /// The focused scene's name and palette colour.
    pub scene_name: String,
    pub scene_color: usize,
    /// The scenes, and the focused one (from 0).
    pub scenes: Vec<SceneView>,
    pub scene: usize,
    /// The scene playing (in the Ideas view, while playing), and the one queued next.
    pub playing_scene: Option<usize>,
    pub queued_scene: Option<usize>,
    /// ARRANGE shows the Song view (the sections), not the Ideas view.
    pub song_view: bool,
    /// The arrangement's sections, and the focused one (from 0).
    pub sections: Vec<SectionView>,
    pub section: Option<usize>,
    /// The focused group's focused pattern (from 0): where it starts and how long it is
    /// (ticks), its notes, and where playback is in it.
    pub pattern: usize,
    pub pattern_start: i64,
    pub pattern_length: i64,
    /// Its length grows as it's recorded into (none chosen).
    pub pattern_auto: bool,
    pub notes: Vec<NoteView>,
    pub pattern_position: Option<i64>,
    pub group: usize,
    pub sound: usize,
    pub control: ControlView,
    /// The library as BROWSE shows it.
    pub browser: BrowserView,
    /// The desktop library panel is open, so the strip is hidden: a script must not set
    /// an edit nobody can see there (one that survives the panel closing).
    pub browser_open: bool,
    /// The controller page the app is showing (`control`, `step`, `song`…), as the MK3's
    /// scripts leave it: the fact NI hands a device when the controller's page changes,
    /// which is what closes a static OSO.
    pub page: String,
    /// What the Sampling page (SAMPLE) shows.
    pub sampling: SamplingView,
    /// A group or sound is loading: the name, shown over both screens until it's in.
    pub loading: Option<String>,
    /// The focused group's pads' pictures, while Pad mode's page shows ([`pad_pictures`]).
    pub pad_pictures: Vec<pad_pictures::PadPicture>,
}

/// The app's sampler and recorder as the Sampling page's tabs show them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SamplingView {
    /// The tab: 0 RECORD, 1 EDIT, 2 SLICE, 3 ZONE, 4 LAYERS.
    pub tab: usize,
    /// Each tab's knob pages (SLICE's knobs are its slicer's: `slice`).
    pub pages: [Vec<KnobPage>; 5],
    pub slice: Vec<SamplingKnob>,
    /// The focused zone's sample, if it has one.
    pub sample: Option<SampleView>,
    pub record: RecordState,
    /// How many recordings have been taken, and the one focused.
    pub takes: usize,
    pub take: Option<usize>,
    /// RECORD's LAYER was turned for the focused take, and APPLY hasn't put it there yet.
    pub layer_pending: bool,
    /// The focused sound's Sampler Preview mode (0 Original, 1 Advanced, 2 Layers); None:
    /// it isn't one.
    pub sampler: Option<u8>,
    /// A mode asked for that waits for its confirmation (changing it loses the sound's
    /// changes).
    pub sampler_ask: Option<u8>,
    /// Each take's mini waveform: (min, max) columns.
    pub take_waves: Vec<std::sync::Arc<Vec<(f32, f32)>>>,
    /// A stem separation running.
    pub stems: Option<StemsRun>,
    /// Why there's no sample to work on, when there isn't (C64): what the sound plays.
    pub no_sample: Option<NoSample>,
}

/// What the Sampling page says on a sound with no sample: a title ("NOT A SAMPLE",
/// "NO SAMPLE") and a line under it ("Massive X is an instrument").
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoSample {
    pub title: String,
    pub detail: String,
}

/// The library as BROWSE shows it: the content kind (from 0: Projects, Groups,
/// Sounds, Instruments, Effects, Loops, One-shots), user content (else factory), the
/// products and the one chosen, the filter rows, the results (name, a favourite) and
/// the one focused.
#[derive(Debug, Clone, PartialEq)]
pub struct BrowserView {
    /// Revision of the catalog choices used to decode input indices.
    pub filter_revision: u64,
    pub kind: usize,
    pub user: bool,
    pub vendors: Vec<String>,
    pub vendor: Option<usize>,
    pub products: Vec<String>,
    pub product: Option<usize>,
    pub banks: [(Vec<String>, Option<usize>); 2],
    /// Choices and focused selection for Type, Sub-Type and either third-level Type or Character.
    pub attributes: [(Vec<String>, Option<usize>); 3],
    /// All selected indices in each attribute row. Older producers can supply only the focus.
    pub attribute_selected: [Vec<usize>; 3],
    pub results: Vec<(String, bool)>,
    pub focus: usize,
    /// A search is running.
    pub busy: bool,
    /// Only favourites are shown.
    pub favorites: bool,
    /// Load a group with its sound routing (`+ ROUTING`).
    pub routing: bool,
    /// Load a group with its patterns (`+ PATTERNS`).
    pub patterns: bool,
    /// The Browser revision of the current Reaktor Rack rejection, if any.
    pub rack_import_failure: Option<u64>,
}

impl Default for BrowserView {
    fn default() -> BrowserView {
        BrowserView {
            filter_revision: 0,
            kind: 0,
            user: false,
            vendors: Vec::new(),
            vendor: None,
            products: Vec::new(),
            product: None,
            banks: Default::default(),
            attributes: Default::default(),
            attribute_selected: Default::default(),
            results: Vec::new(),
            focus: 0,
            busy: false,
            favorites: false,
            routing: true,
            patterns: true,
            rack_import_failure: None,
        }
    }
}

/// What BROWSE asks of the library.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Browse {
    Kind(usize),
    User(bool),
    Vendor(Option<usize>),
    Product(Option<usize>),
    /// Bank (0) or Sub-bank (1), selected by index (None: all).
    Bank(usize, Option<usize>),
    /// Attribute row `.0` to value `.1` (`None`: clear the row).
    Attribute(usize, Option<usize>),
    /// Move the result focus by this much.
    Focus(i64),
    /// Load the focused result.
    Load,
    Favorites,
    /// Make the focused result a favourite, or not.
    SetFavorite,
    /// Prehear the focused result.
    Prehear,
    /// Load a group with (`true`) or without (`false`) its routing (`+ ROUTING`).
    Routing(bool),
    /// Load a group with (`true`) or without (`false`) its patterns (`+ PATTERNS`).
    Patterns(bool),
    /// Show the library at the focused sound's sample, or else its preset.
    Locate,
    /// Quick Browse on the Control page: the list that found the focused sound's sample
    /// or preset, scrolled to it (`true`), or closed (`false`).
    Quick(bool),
}

/// The song's grids, as Maschine's Grid page lists them (each value its place in the
/// list, from 0).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GridView {
    /// The Perform Grid scene and section changes wait for: 0 Off, then 1 Bar, 1/2,
    /// 1/4, 1/8, 1/16 and Section.
    pub perform: i64,
    /// The Arrange Grid (1 Bar, 1/2, 1/4, 1/8, 1/16), on or off, and Quick lengths.
    pub arrange: i64,
    pub arrange_snap: bool,
    pub quick: bool,
    /// The Step Grid (1 Bar .. 1/128, then the triplets), on or off.
    pub step: i64,
    pub step_snap: bool,
    /// The Step Grid's step (ticks).
    pub step_ticks: i64,
    /// The Nudge Grid: the step over 1, 2, 4, 8 or 16.
    pub nudge: i64,
}

/// An LFO as the page shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LfoView {
    /// Its pad, 1-16.
    pub pad: usize,
    pub shape: String,
    pub sync: bool,
    /// The rate as written: "1/4", or "2.50 Hz".
    pub rate: String,
    /// Degrees, 0-360.
    pub phase: f64,
    /// 0..1.
    pub level: f64,
    /// Steps per cycle; 0 is Off.
    pub quantize: i64,
    /// "Off", or "A1 / S3" (group A1, as Maschine names them, sound 3).
    pub trigger: String,
    /// Beats, 0-16.
    pub fade: f64,
    /// Muted: its routes leave their targets alone.
    pub muted: bool,
    /// Envelope mode (docs/superpowers/specs/2026-10-29-lfo-envelope-design.md): its
    /// trigger's notes play an ADSR.
    pub env: bool,
    /// The envelope's times as written: "12 ms", "1.20 s".
    pub attack: String,
    pub decay: String,
    pub release: String,
    /// 0..1.
    pub sustain: f64,
    /// Each new note restarts the attack.
    pub retrigger: bool,
    /// "LFO 3", or "ENV 3" in Envelope mode.
    pub name: String,
    /// Its wave (240 samples) across two beats or two seconds, the right edge now;
    /// an envelope's ADSR.
    pub points: Vec<f32>,
    /// The lowest and highest the wave was in each column while it travelled since the
    /// screen last showed it (as `points`, or empty), and how far that was (0..1 of the
    /// width): the page draws the smear under a glowing line.
    pub lo: Vec<f32>,
    pub hi: Vec<f32>,
    pub blur: f32,
    /// Unused. The time lines are gone, so this is empty.
    pub marks: Vec<f32>,
    /// Where an envelope's picture shows the note off (0..1 of its width).
    pub note_off: Option<f32>,
}

/// A mod matrix slot as its column shows it: Source, Group ("A1 – name", "A1" unnamed), Sound
/// ("S3 – name"), Module, Destination and Depth ("+50%"), "—" where unset. `midi`: a CC
/// route (its Group "MIDI"), whose rows 3–5 are Port, Channel ("1"–"16") and CC ("0"–"119").
/// `cv`: a CV route (its Group "CV"), whose rows are Out (" !" after it when it writes
/// nothing), a blank, Low and High.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModSlotView {
    pub rows: [String; 6],
    pub midi: bool,
    pub cv: bool,
}

/// Lock (LOCK, SHIFT + LOCK).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LockView {
    /// LOCK lit: a snapshot taken, to recall at the next press.
    pub active: bool,
    /// The slots holding a snapshot, and the focused one (from 0; 16 a bank).
    pub slots: Vec<usize>,
    pub focus: Option<usize>,
    /// The bank shown (from 0) and how many there are (1-4).
    pub bank: usize,
    pub banks: usize,
    /// Morph on; its mode (0 Travel, 1 Target), Travel's time (1/2 Bar, 1 Bar, 2, 4, 8,
    /// 16 Bars) and Target's grid (1/8, 1/4, 1/2, Bar), as places in those lists.
    pub morph: bool,
    pub mode: usize,
    pub time: usize,
    pub grid: usize,
}

/// Note Repeat and the Arp (NOTE REPEAT).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RepeatView {
    /// Each setting, by the name [`Action::Repeat`] sets it by: `type`, `rate`,
    /// `rate_unit`, `sequence`, `octaves`, `dynamic`, `gate`, `retrigger`, `repeat`,
    /// `offset`, `inversion`, `min_key`, `max_key`.
    pub settings: Vec<RepeatSetting>,
    /// The four presets' names (display buttons 5-8), and the one chosen (from 0).
    pub presets: Vec<String>,
    pub preset: usize,
    /// HOLD: the notes keep repeating once let go.
    pub hold: bool,
    /// LOCK: on off the page too; and on now.
    pub locked: bool,
    pub active: bool,
}

/// A Note Repeat setting: its knob's name, its value shown and as a number, its range
/// and step, and how far a knob turns for a step.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RepeatSetting {
    pub key: String,
    pub name: String,
    pub text: String,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub step: f64,
    pub turn: f64,
}

/// The app's settings as the Settings page shows them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SettingsView {
    /// Each setting's value as shown, by the name [`Action::Setting`] steps it by
    /// (`count_in` "1 Bar", `buffer_size` "256", `in_route` 3 as `in_route_3` …).
    pub values: std::collections::BTreeMap<String, String>,
    /// The MIDI ports, and whether each is switched on.
    pub midi_inputs: Vec<(String, bool)>,
    pub midi_outputs: Vec<(String, bool)>,
    /// The lines beside AUDIO's knobs: the device's status, its latencies.
    pub audio_status: Vec<String>,
    /// The interfaces DEVICE chooses among, in its order.
    pub audio_devices: Vec<AudioDevice>,
    /// Link joined, and the other applications in its session.
    pub link: bool,
    pub link_peers: u64,
}

/// An audio interface, and how many channels it has each way.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioDevice {
    pub name: String,
    pub ins: usize,
    pub outs: usize,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct GroupView {
    pub name: String,
    pub rgb: [u8; 3],
    /// Its palette index (0..17, 16 white), as the lights show it.
    pub color: usize,
    pub muted: bool,
    /// It has a pattern in the scene playing (while playing).
    pub playing: bool,
    /// The Mixer: its level (dB, −∞ silent), pan (−1..1), meters (left, right;
    /// amplitude), headroom (its loudest since reset; amplitude) and plug-ins.
    pub mix: MixView,
    /// Its Perform FX, if it has one: the strip on it (touched), and where (0..1).
    pub perform: Option<(bool, f64)>,
    /// Its Perform FX's mode, and that mode's name.
    pub perform_mode: Option<(usize, String)>,
    pub sounds: Vec<SoundView>,
    /// It has no colour of its own.
    pub default_color: bool,
    /// Its patterns, and the one the focused scene plays (from 0).
    pub patterns: Vec<PatternView>,
    pub scene_pattern: Option<usize>,
    /// How far through its pattern in the scene the song is (0..1), while it plays.
    pub progress: Option<f64>,
    /// As `progress`, in the scene playing rather than the one focused (which, launched,
    /// is focused before it plays).
    pub playing_progress: Option<f64>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundView {
    pub name: String,
    pub rgb: [u8; 3],
    /// Its palette index (0..17, 16 white), as the lights show it.
    pub color: usize,
    pub muted: bool,
    /// It has something in it: a plug-in, a name, notes or a MIDI output.
    pub used: bool,
    /// One of its notes is sounding.
    pub playing: bool,
    /// The pitches of its notes that have just started (sequenced or played): what its
    /// pad, and in Keyboard mode each note's pad, flashes white for.
    pub hits: Vec<i64>,
    /// The pitches held down live (pads, a MIDI keyboard, the software's keys): with
    /// `hits`, the rows the MK3's piano rolls light, as the software's does.
    pub held: Vec<i64>,
    /// Velocities for recent note starts (parallel to `hits`).
    pub hit_vels: Vec<u8>,
    /// Pitches currently held (sustained).
    pub held_notes: Vec<i64>,
    /// The Mixer: its level (dB, −∞ silent), pan (−1..1), meters (left, right;
    /// amplitude), headroom (its loudest since reset; amplitude) and plug-ins.
    pub mix: MixView,
    /// Pad mode's Choke and Link: group 0 none, else 1–8; mode 0 Send, 1 Receive.
    pub choke_group: i64,
    pub choke_mode: i64,
    pub link_group: i64,
    pub link_mode: i64,
    /// Pad mode's base key (MIDI note; 60 C3).
    pub base_key: i64,
    /// It has no colour of its own (it takes its group's).
    pub default_color: bool,
    /// Its Pad Touch (`deckard_model::pad_touch`): mode 0 Velocity, 1 Poly AT,
    /// 2 Aftertouch, 3 CC; the CC number; curve, min and max in percent.
    pub touch_mode: i64,
    pub touch_cc: i64,
    pub touch_curve: i64,
    pub touch_min: i64,
    pub touch_max: i64,
    /// PROB LOCK: its notes' chances rolled once and kept.
    pub prob_locked: bool,
    /// SELECT has it in the selection (the focused sound always is).
    pub selected: bool,
    /// Its Audio plug-in's loop in the focused pattern (focused group only).
    pub audio: Option<LoopView>,
    /// Its Audio plug-in plays in Loop mode with the pattern.
    pub loop_mode: bool,
    /// A loop on this sound is active now (an enabled Loop-mode Audio plug-in in the
    /// active pattern, or an unmuted looped Sampler / New Sampler voice playing).
    pub loop_playing: bool,
}

/// A sound's Audio plug-in loop as the pattern editors draw it (Maschine's
/// `ClipAudioLane`): the take's peaks (min, max) across its play range, its length and
/// where its first pass starts (ticks from 1.1.1, the cue's offset), whether it's on in
/// the pattern, and Gate mode (heard only under the sound's notes).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LoopView {
    pub peaks: std::sync::Arc<Vec<(f32, f32)>>,
    pub ticks: i64,
    pub offset: i64,
    pub on: bool,
    pub gate: bool,
}

/// A scene: its name and palette colour.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneView {
    pub name: String,
    pub color: usize,
    /// Its colour as RGB, for the lights.
    pub rgb: [u8; 3],
    /// Its colour is the default (none chosen).
    pub default_color: bool,
    /// The pattern each group plays in it (from 0), by group.
    pub patterns: Vec<Option<usize>>,
}

/// A section of the arrangement: the scene it plays (from 0), where it starts and how
/// long it is (ticks); its length follows its scene's (Auto).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SectionView {
    pub scene: Option<usize>,
    pub start: i64,
    pub length: i64,
    pub auto: bool,
}

/// A pattern: its name, palette colour and length in bars.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PatternView {
    pub name: String,
    pub color: usize,
    /// Its colour as RGB, for the lights.
    pub rgb: [u8; 3],
    /// Its colour is the default (its group's).
    pub default_color: bool,
    pub bars: f64,
    /// Its place among the group's patterns, from 0 (there can be empty places).
    pub slot: usize,
}

/// A note of the focused pattern: its sound (from 0), where it starts and how long it
/// is (ticks), its pitch (MIDI), velocity (1–127) and probability (0–100 %), and
/// whether it's selected.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NoteView {
    pub sound: usize,
    pub position: i64,
    pub length: i64,
    pub pitch: i64,
    pub velocity: i64,
    pub probability: i64,
    pub selected: bool,
    /// Played as several hits inside its length (DECKARD's own).
    pub ratchet: deckard_model::ratchet::Ratchet,
}

/// A channel as the Mixer shows it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MixView {
    pub level: f64,
    pub pan: f64,
    pub meter: (f32, f32),
    pub headroom: f32,
    /// Its plug-ins in order: (an instrument, on).
    pub plugins: Vec<(bool, bool)>,
    /// Its aux sends' levels as stored (0..1, 0.75 unity).
    pub aux: [f64; 2],
    /// Its swing amount, 0–100 %.
    pub swing: f64,
    /// Its Sampler's tune in semitones (a group: its first Sampler's), if it has one.
    pub tune: Option<f64>,
}

/// The focused sound's Variation page (work-item 35): what the Jam's RANDOMIZER shows
/// and sets. `mode` is 0 Humanize or 1 Random; the distributions are 0 Equal, 1 Gauss,
/// 2 ½ Gauss, 3 Fixed; `keyboard` says whether the pads are in a keyboard layout, which
/// shows Note Range and Chords (pad mode hides them).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct VariationView {
    pub mode: i64,
    pub velocity_lo: i64,
    pub velocity_hi: i64,
    /// Per cent of a grid step, 0–50.
    pub time_shift: f64,
    /// Per cent, 10–100.
    pub probability: i64,
    pub note_lo: i64,
    pub note_hi: i64,
    pub note_count: i64,
    /// A note's length in grid steps, 1–6.
    pub steps: f64,
    pub dist_note_count: i64,
    pub dist_notes: i64,
    pub dist_note_length: i64,
    /// The generator's Euclidean settings, which `Euclid` (mode 2) shows.
    pub euclid_steps: i64,
    pub fills: i64,
    pub rotate: i64,
    /// Its Division, as `layout::channel::DIVISIONS` lists it (0 Grid … 10 Fit Bar).
    pub division: i64,
    pub keyboard: bool,
}

/// The app's Control area: what the eight knobs turn.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ControlView {
    /// 0 master, 1 group, 2 sound.
    pub level: usize,
    /// Plug-ins shown (else the channel's properties).
    pub modules_visible: bool,
    /// Quick Browse's list shows over the right screen (the browser's results are in
    /// [`View::browser`]).
    pub quick_browse: bool,
    pub page_group: usize,
    pub page_groups: usize,
    /// The focused slot's name, if any.
    pub slot: Option<String>,
    /// How many slots the chain has, and which is focused (from 0).
    pub slot_count: usize,
    pub slot_index: Option<usize>,
    /// The chain's slots, in order.
    pub chain: Vec<SlotView>,
    pub pages: Vec<String>,
    pub page: usize,
    /// Eight positions; `None` where the page has no knob.
    pub knobs: Vec<Option<KnobView>>,
    /// What the plug-in browser (the Module page) lists, in order (only while it
    /// shows).
    pub modules: Vec<ModuleView>,
    /// The focused built-in EQ, drawn on the right screen on both of its pages.
    pub eq: Option<EqCurveView>,
    /// The focused built-in Filter, drawn the same way. One band: the cutoff.
    pub filter: Option<EqCurveView>,
    /// Any other focused built-in effect, drawn on the right screen on every page.
    pub picture: Option<EqCurveView>,
    /// The focused hosted plug-in's live output spectrum (0..1, -90 to 0 dBFS, 20 Hz to
    /// 20 kHz), behind the response in the `filter` pictures over its knobs. Sent only
    /// while one is drawn ([`Surface::drew_filter_picture`]).
    pub output_spectrum: Vec<f32>,
    /// The focused Zhora: its tuner on the right screen, its buttons on both.
    pub zhora: Option<ZhoraView>,
    /// The focused Tuner effect: its dial on the right screen.
    pub tuner: Option<TunerView>,
    /// The focused built-in synth (Replicant, Plaits, an internal instrument): its
    /// patch's preview beside its picture.
    pub scope: Option<ScopeView>,
    /// The sound's Generate page in Euclidean mode: its circle on the right screen.
    pub euclid: Option<EuclidView>,
    /// The sound's Generate page in Random mode: its notes on the right screen.
    pub random: Option<RandomView>,
}

/// What Random Generate made, as the right screen's piano roll draws it: the
/// pattern's grid steps (`steps`, `beat` of them a beat), the sound's notes there
/// (step, pitch, velocity), the pitches shown (`range`, low to high), where playback is
/// (steps, fractional; `None` when stopped), and the knobs that shape the odds:
/// Probability (%), Velocity's amount (%), Distribution (0 Even, 1 Natural, 2 Skewed).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RandomView {
    pub steps: usize,
    pub beat: usize,
    pub notes: Vec<(usize, i64, i64)>,
    pub position: Option<f64>,
    pub probability: f64,
    pub velocity_amount: f64,
    pub distribution: usize,
    pub range: (i64, i64),
}

/// A Euclidean rhythm as the right screen draws it: which of its steps get a note
/// (`hits`, already turned by Rotate), its Fills and Rotate, and where playback is in
/// it (steps from the first, fractional; `None` when stopped).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EuclidView {
    pub hits: Vec<bool>,
    pub fills: usize,
    pub rotate: usize,
    pub position: Option<f64>,
}

/// What the Tuner effect's screen shows: the note heard and its `cents` above it
/// (`in_tune` within 5), A4's pitch (`reference`, "440 Hz"), and whether Mute is on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TunerView {
    pub note: Option<String>,
    pub cents: Option<f32>,
    pub in_tune: bool,
    pub reference: String,
    pub muted: bool,
}

/// A synth's preview on the right screen: `wave` is `columns` pairs of (low, high),
/// each -1..1, 0 being the middle line; `envelope` is the preview note's level in each
/// column, 0..1.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ScopeView {
    pub wave: Vec<(f32, f32)>,
    pub envelope: Vec<f32>,
}

/// What Zhora's screens show. `note` is the note heard on its input and `cents` how far
/// above it; `in_tune` within 5 cents. The bar reads `status` (when it was tuned), with
/// `right` (what's held, or Live's state) at its end; `message` replaces it. `tune`,
/// `check`, `live` and `hold` light their buttons. `input` is what it listens on.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ZhoraView {
    pub note: Option<String>,
    pub cents: Option<f32>,
    pub in_tune: bool,
    pub status: String,
    pub right: String,
    pub tune: bool,
    pub check: bool,
    pub live: bool,
    pub hold: bool,
    pub message: Option<String>,
    pub input: String,
    /// On its ENV page, its envelope's picture (0..1 samples, drawn by its knobs as the
    /// LFO page's envelope is) for the left screen, and where it shows the note off.
    /// Empty on other pages.
    pub env: Vec<f32>,
    pub env_note_off: f32,
}

/// A curve for the right screen. `points` run across the plot, each 0..1 (0.5 is the
/// middle). For a frequency picture they are 20 Hz to 20 kHz over ±12 dB. `bands` sit on
/// that axis. The Filter also sends where Amount fully open sits (`extent`), one LFO
/// cycle (`lfo`), and the side-chain filter (`side`; `side_live` when an input is routed
/// to it).
///
/// `kind` is empty for that frequency plot. `"law"` is an input-to-output transfer,
/// `"time"` is level over time, and `"dots"` is a cloud of marks. `dim` draws the curve
/// quiet (Perform FX with Engage off). `preview` marks a picture the engine does not
/// actually apply yet (the Cabinet).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EqCurveView {
    /// Live input and output spectra behind a built-in EQ's response.
    pub spectrum: [Vec<f32>; 2],
    pub points: Vec<f32>,
    pub bands: Vec<(f32, f32)>,
    pub extent: Vec<f32>,
    pub lfo: Vec<f32>,
    pub side: Vec<f32>,
    pub side_live: bool,
    pub kind: String,
    pub dim: bool,
    pub preview: bool,
}

/// One instrument, effect or plug-in the plug-in browser can load.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ModuleView {
    pub name: String,
    pub instrument: bool,
    /// "Internal" (Maschine's and DECKARD's own), "VST3", "Audio Units", "VST".
    pub format: String,
    /// The maker ("Native Instruments" counts as Maschine's own, NI).
    pub vendor: String,
}

/// A slot of the focused chain.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SlotView {
    pub name: String,
    /// An instrument (else an effect).
    pub instrument: bool,
    /// Switched on (not bypassed).
    pub active: bool,
    /// A hosted plug-in (it has an editor window).
    pub plugin: bool,
    /// DECKARD's picture of it ([`Surface::add_picture`]'s key), for one of its own.
    pub picture: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct KnobView {
    /// Where its parameter is with modulation applied (0..1), when it is modulated.
    pub mod_position: Option<f64>,
    /// The knob's text with its parameter at `mod_position` (set with it).
    pub mod_text: Option<String>,
    /// Its plug-in parameter's id, if it's a plug-in's (mappings find parameters by it).
    pub param_id: Option<u32>,
    /// The values it picks among, if it's a choice of a few (a filter type, a switch).
    pub choices: Vec<String>,
    pub name: String,
    /// The section of the plug-in it's in ("Voice Settings").
    pub section: String,
    pub text: String,
    /// 0..1.
    pub value: f64,
    /// Its movements can be written as modulation (a continuous knob of a sound's or
    /// group's plug-in).
    pub modulatable: bool,
    /// On the Step Mod page: its modulation in the step shown (a deviation, "+25%"),
    /// if the step has one.
    pub step_mod: Option<String>,
    /// With Auto-write on, its modulation where the song is, as Maschine shows it while
    /// writing ("+25%", "0%"); `None` when off or not modulatable.
    pub auto_mod: Option<String>,
    /// A macro controls its parameter (the macro icon at the top right of its name).
    pub in_macro: bool,
    /// Its parameter has modulation in the active pattern (an indicator at the top right
    /// of its name).
    pub modulated: bool,
}

pub use deckard_model::sampling_view::{KnobPage, RecordPress, RecordState, SampleView, SamplingCall, SamplingKnob, StemsRun};

/// What [`Action::Color`] colours (and [`Action::Rename`] renames).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColorOf {
    Pattern,
    Scene,
    Group,
    Sound,
}

/// What the layer asks of the app.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    Play,
    Stop,
    Record {
        on: bool,
        count_in: bool,
    },
    Restart,
    /// Move the playhead when stopped (relative pattern tick, or song tick in Song view).
    Seek(i64),
    Loop(bool),
    Metronome(bool),
    AutoWrite(bool),
    /// Set the tempo (BPM), the swing (0–100 %) or the master level (0..1).
    Tempo(f64),
    Swing(f64),
    Volume(f64),
    /// The master level in dB (at most +10).
    VolumeDb(f64),
    /// Set one of the focused sound's Variation settings (work-item 35): `field` as the
    /// page names it (`mode`, `velocity_lo`, …, `dist_notes`), `value` as it shows it.
    Variation {
        field: &'static str,
        value: f64,
    },
    /// The Variation page's Apply: vary the focused sound's notes in the focused pattern.
    ApplyVariation,
    FocusGroup(usize),
    /// Focus sound `.0` of the focused group.
    FocusSound(usize),
    /// SELECT + a pad. `multi` is Button 8: on, the pad joins or leaves the selection
    /// and the focus stays; off, an unselected pad becomes the only one selected.
    SelectPad {
        index: usize,
        multi: bool,
    },
    /// SELECT + ALL: every sound of the focused group, focus unchanged.
    SelectAllSounds,
    /// SELECT + NONE: only the focused sound stays selected.
    SelectNoSounds,
    /// Mute or unmute group `.0` (or sound `.0` of the focused group); solo it.
    MuteGroup(usize),
    SoloGroup(usize),
    MuteSound(usize),
    SoloSound(usize),
    /// Erase sound `.0`'s notes from the focused pattern.
    EraseSound(usize),
    /// PROB LOCK of the focused sound on or off.
    ProbLock(bool),
    /// Sound `.0` of the focused group removed: an empty sound in its place (SHIFT +
    /// ERASE + its pad).
    ResetSound(usize),
    /// Turn Control knob `knob` (0..8) by `inc` (a fraction of a turn).
    Turn {
        knob: usize,
        inc: f64,
        fine: bool,
    },
    /// ERASE + Control knob `.0` (0..8): remove its modulation.
    EraseKnob(usize),
    /// Step Control knob `knob` (0..8) by discrete detent clicks (`steps`), moving choices
    /// and toggles one option per click and continuous parameters 5% (1% when `fine`).
    StepKnob {
        knob: usize,
        steps: i64,
        fine: bool,
    },
    /// The next (true) or previous page.
    Page(bool),
    /// The focused plug-in's page `.0` (from 0).
    PluginPage(usize),
    /// A press of the focused Zhora's `tune`, `check`, `live` or `hold`.
    Zhora(&'static str),
    /// Show the master (0), group (1) or sound (2) chain.
    Level(usize),
    /// Focus the slot `.0` places on.
    Slot(i64),
    ModulesVisible(bool),
    PageGroup(usize),
    FixedVelocity(bool),
    /// The pads' Focus mode: Pinned (a pad's hit leaves the focus) or On Trigger.
    FocusPinned(bool),
    KeyboardMode(bool),
    /// Set one of the focused sound's Pad mode settings: `choke_group`, `link_group`
    /// (0 none, 1–8), `choke_mode`, `link_mode` (0 Send, 1 Receive).
    SoundSetting(&'static str, i64),
    /// Set group `group`'s level (or its sound `sound`'s; both from 0) to `db` (−∞ for
    /// silence), or its pan (−1..1).
    ChannelLevel {
        group: usize,
        sound: Option<usize>,
        db: f64,
    },
    ChannelPan {
        group: usize,
        sound: Option<usize>,
        pan: f64,
    },
    /// Focus scene `.0` (while a scene plays, it plays next).
    FocusScene(usize),
    /// Launch scene `.0`: as clicking it in the Ideas view (focused; while a scene
    /// plays, it starts when the playing one ends).
    LaunchScene(usize),
    /// A new pattern in this group, in the focused scene. The focused group stays; in
    /// that group, the new pattern is focused.
    NewPatternIn(usize),
    /// A new pattern in empty place `slot` (from 0) of group `group`.
    NewPatternAt {
        group: usize,
        slot: usize,
    },
    /// The Ideas view's scene tabs scroll to start at this scene (a controller's own
    /// scenes scrolled).
    ShowScenes(usize),
    /// The focused group plays its pattern `.0` in the focused scene, focused.
    PickPattern(usize),
    /// Group `group` plays pattern `pattern` in the focused scene, or none (both from 0).
    ScenePattern {
        group: usize,
        pattern: Option<usize>,
    },
    /// The focused pattern from tick `start` for `length` ticks; or a length chosen for
    /// it (no longer Auto).
    PatternSpan {
        start: i64,
        length: i64,
    },
    PatternLength(i64),
    /// Colour the focused pattern, scene, group or sound: a palette colour (0–15), or
    /// `None` for the default.
    Color {
        of: ColorOf,
        color: Option<u8>,
    },
    /// The velocity the pads play with Fixed Velocity on (0–127).
    VelocityValue(i64),
    /// Keyboard and Chords mode's scale: the root (MIDI note), bank and kind (from 0).
    Scale {
        root: i64,
        bank: i64,
        kind: i64,
    },
    /// One of the focused sound's Pad Touch settings (`mode`, `cc`, `curve`, `min`,
    /// `max`), as [`SoundView`]'s `touch_` fields.
    PadTouch(&'static str, i64),
    /// Follow playback on or off.
    Follow(bool),
    /// A FILE page command: `new`, `save` (the project), `save_copy`, `export_audio`,
    /// `save_group` / `save_sound` (the focused one), or `load` recent project `n`
    /// (from 0, as [`View::recent`]).
    File(&'static str, usize),
    /// The answer to [`View::ask`]: `save` (then go on), `discard` (go on without
    /// saving) or `cancel`.
    Ask(&'static str),
    /// Save the project under the name typed on the naming page ([`Surface::take_name`]),
    /// in the user folder's Projects: as a copy, or as its file; `replace`: over a
    /// project of that name.
    SaveNamed {
        copy: bool,
        replace: bool,
    },
    /// FILE ▸ FOLDERS shown: read the folder again.
    FolderLook,
    /// FILE ▸ FOLDERS: open entry `n` (from 0, as [`FolderView::entries`]): into a
    /// folder, or load a project.
    FolderOpen(usize),
    /// FILE ▸ FOLDERS: back up a folder.
    FolderUp,
    /// Unpair every desktop paired for sync (Settings ▸ WI-FI, SHIFT + HOTSPOT).
    SyncForget,
    /// Search for Wi-Fi networks.
    WifiScan,
    /// List the Wi-Fi networks seen last, without a search (opening the tab: a search lets
    /// the Wi-Fi move to another access point, and get another address there).
    WifiLook,
    /// Join the network the page chose ([`Surface::take_wifi`]: its name, and the
    /// password typed, if one was).
    WifiConnect,
    /// Leave the network it's on, until one is joined again (or the next start).
    WifiDisconnect,
    /// Turn the Maschine+'s hotspot on or off.
    WifiHotspot(bool),
    /// SSH on (with the password the page typed, if one was: [`Surface::take_ssh_password`];
    /// else the one kept) or off.
    Ssh(bool),
    /// The file server on (with the password the page typed, if one was:
    /// [`Surface::take_files_password`]) or off.
    Files(bool),
    /// Share the Jam's page with a tablet or phone, or stop.
    JamShare(bool),
    /// Settings ▸ NI ACCOUNT.
    Ni(NiAsk),
    /// Name one of DECKARD's input (or output) channels, from 0 (In 1 L), as the page
    /// typed it ([`Surface::take_channel_name`]; empty: its own name again).
    ChannelName {
        input: bool,
        channel: usize,
    },
    /// Rename the focused pattern, scene, group or sound, as the page typed it
    /// ([`Surface::take_rename`]).
    Rename(ColorOf),
    /// Bounce a sound in place (Pad mode's SHIFT + BOUNCE; the app asks first).
    Bounce {
        group: usize,
        sound: usize,
    },
    /// One of the song's grids (`perform`, `arrange`, `arrange_snap`, `quick`, `step`,
    /// `step_snap`, `nudge`), as [`GridView`]'s fields (on / off as 1 / 0).
    Grid(&'static str, i64),
    /// A step up or down (`step` ±1; on / off for a switch) of one of the app's
    /// settings (the Settings page): `count_in`, `numerator`, `denominator`, `quantize`,
    /// `device`, `buffer_size`, `in_route` / `out_route` (channel `index`, from 0),
    /// `midi_sync`, `clock_offset`, `default_input`, `midi_in` / `midi_out` (port
    /// `index`), `link`, `link_start_stop`, `sensitivity`, `display_brightness`, `metronome_volume`, `metronome_auto`.
    Setting(&'static str, usize, i64),
    /// Set Macro (SHIFT + MACRO, a knob touched): knob `knob`'s parameter (from 0)
    /// becomes a macro of the master (`level` 0), the focused group (1) or sound (2), or
    /// stops being one.
    SetMacro {
        knob: usize,
        level: usize,
    },
    /// Lock: `button` (LOCK), `pad` (pad `.1` of the bank shown, from 0: recall or
    /// take), `update`, `delete` (the focused snapshot), `delete_slot` (slot `.1`),
    /// `bank` (1 the next, 0 the previous), or a setting: `morph` (1 on), `morph_mode`,
    /// `morph_time`, `morph_grid` (places in their lists).
    Lock(&'static str, usize),
    /// An LFO edit: (what, pad, value). `what` is "focus", "create", "remove", "mute",
    /// "env" (Envelope mode), "retrigger" (each toggles), "shape" (1-5), "sync" (0/1),
    /// "trigger_focused" (0 Off, 1 the focused sound), or a knob turned `value` steps:
    /// "rate", "phase", "level", "quantize", "trigger", "fade", "attack", "decay",
    /// "sustain", "release".
    Lfo(&'static str, usize, f64),
    /// A mod matrix slot's row (0 Source, 1 Group, 2 Sound, 3 Module, 4 Destination,
    /// 5 Depth) turned some steps: (slot, row, steps). 0 steps erases the slot.
    ModSlot(usize, usize, i64),
    /// The mod matrix page closed: the slot being made is dropped (no route changes).
    ModSlotsClosed,
    /// Note Repeat: setting `.0` ([`RepeatSetting::key`]) to `.1`; `hold` and `locked`
    /// (1 on), `preset` (1-4).
    Repeat(&'static str, f64),
    /// The Smart Strip: `pitch` (bend, -1..1, 0 the middle) or `mod` (the mod wheel,
    /// 0..1) of the focused sound; the focused group's Perform FX touched
    /// (`perform_touch`), moved (`perform`) or let go (`perform_release`) at `.1` (0..1).
    Strip(&'static str, f64),
    /// The Smart Strip's NOTES: a note of the focused group's sound `sound` (from 0)
    /// starts (`on`) or stops.
    StripNote {
        sound: usize,
        pitch: i64,
        velocity: i64,
        on: bool,
    },
    /// SHIFT + PERFORM: the focused group's Perform FX shown (one loaded if it has
    /// none).
    PerformFx,
    /// An edit of the project: `undo` / `redo` (a whole take, as the recording made
    /// it), `undo_step` / `redo_step` (one edit), `copy` / `paste` (the selected notes),
    /// `clear_modulation` (the focused pattern's: the focused sound's in Keyboard mode).
    Edit(&'static str),
    /// The focused sound's channel properties, Groove page `.0` (0 Swing, 1 Variation,
    /// 2 Generate).
    GroovePage(usize),
    /// Apply the active Groove page's button (Variation's Apply or Generate's Generate).
    GrooveApply,
    /// The Events page's edits of the selected notes (`.1` a step up or down):
    /// `nudge` / `nudge_fine` (by the Nudge Grid, or the finest step), `pitch`,
    /// `velocity`, `length` / `length_fine` (by the Step Grid, or the finest step),
    /// `probability`; of the selection or, with none, the notes shown: `nudge_shown` /
    /// `nudge_shown_fine`, `transpose` (`.1` semitones), `quantize` / `quantize_half`;
    /// `clear_all` (the group's notes; `.1` 1: the focused sound's); the selection:
    /// `select_all`, `select_none`, `select_sound` (sound `.1`'s notes, from 0, in or out
    /// of it, focused), `select_pitch` (the focused sound's notes of pitch `.1`),
    /// `erase_pitch` (delete those), `select_step` (the focused sound's next or previous
    /// note alone).
    Events(&'static str, i64),
    /// Step mode: a step of the focused sound at tick `at`, `length` long: with no note
    /// starting in it, a new one there at the sound's base key and `velocity`
    /// (selected); else its notes go.
    StepToggle {
        at: i64,
        length: i64,
        velocity: i64,
    },
    /// The step grid in Keyboard and Chords mode: `pitches` of the focused sound in the
    /// step at tick `at`, `length` long: all there already, they go; else the missing
    /// ones go in at `velocity` (and all of them are selected). 128 is no pitch, as in
    /// [`PadSetup::chords`].
    StepNotes {
        at: i64,
        length: i64,
        velocity: i64,
        pitches: [i64; 16],
    },
    /// The Step Mod page shows the modulation of the step at `.0` (`.1` long), or is
    /// gone (`None`).
    StepModAt(Option<(i64, i64)>),
    /// The Step Mod page: knob `knob` (0..8) turned by `inc` sets the modulation of the
    /// steps held (`pads`, bit 0 the first pad's; pad `n` the step at `from + n × length`).
    StepMod {
        from: i64,
        length: i64,
        pads: u16,
        knob: usize,
        inc: f64,
    },
    /// The focused sound's notes starting in any step marked in `pads` (bit 0 the first
    /// pad's; pad `n` the step at `from + n × length`, `length` long) become the selection.
    SelectSteps {
        from: i64,
        length: i64,
        pads: u16,
    },
    /// Touch Auto-write: Control knob `.0` (0..8) is held, Auto-write on, so its value
    /// is written as modulation where the song is (as often as the pages tick).
    TouchWrite(usize),
    /// The Sampling page shown (the focused sound's sample loaded into it), or gone.
    Sampling(bool),
    /// Its tab: 0 RECORD, 1 EDIT, 2 SLICE, 3 ZONE.
    SamplingTab(usize),
    /// Knob `knob` (from 0) of the tab's page `page` set to `value` (on SLICE, knob
    /// `knob` of [`SamplingView::slice`]).
    SamplingKnob {
        page: usize,
        knob: usize,
        value: f64,
    },
    /// What a Sampling page button asks of the sample, its slices or zones.
    SamplingCall(SamplingCall),
    /// RECORD's START / STOP, or the recording cancelled.
    RecordSample(RecordPress),
    /// RECORD's take `index` (from 0) focused (loaded into the focused sound), or
    /// removed from the list.
    Take {
        index: usize,
        delete: bool,
    },
    /// The focused sound's notes starting from `start` to `end` (ticks) with pitches
    /// from `low` to `high` become the selection.
    EventsRange {
        start: i64,
        end: i64,
        low: i64,
        high: i64,
    },
    /// Add `note` (semitones above the root) to user chord `slot` of set `set` (both
    /// from 0), or take it out if it's there.
    UserChordNote {
        set: usize,
        slot: usize,
        note: i64,
    },
    /// Start (`on`) or end hearing a user chord played from `root`.
    UserChordPreview {
        set: usize,
        slot: usize,
        root: i64,
        on: bool,
    },
    /// Swap a user chord with the one before or after (`next`) it in its set.
    UserChordMove {
        set: usize,
        slot: usize,
        next: bool,
    },
    UserChordDelete {
        set: usize,
        slot: usize,
    },
    /// A new empty group after the last, focused.
    AddGroup,
    /// Group `.0` deleted (the last: reset), SHIFT + ERASE + its button.
    DeleteGroup(usize),
    /// The Pattern page's edits of the focused group's focused pattern: `create` (a new
    /// empty one, in the scene), `double`, `duplicate`, `delete`.
    PatternEdit(&'static str),
    /// The Scene page's edits of the focused scene: `create` (a new one after the
    /// last), `insert` (a new one after it), `duplicate`, `delete`, `clear` (no group
    /// plays a pattern in it), `append` (a section playing it at the end of the
    /// arrangement).
    SceneEdit(&'static str),
    /// ARRANGE shows the Song view (else the Ideas view).
    SongView(bool),
    /// MIX shows the software's Mixer view (else closes it).
    MixerView(bool),
    /// SETTINGS shows or closes the desktop Preferences window.
    Preferences(bool),
    /// Focus section `.0` (while the song plays, it plays next).
    FocusSection(usize),
    /// The Song view's edits of the focused section: `create` (a new one after it),
    /// `duplicate`, `delete`.
    SectionEdit(&'static str),
    /// The focused section swaps places with the next (`true`) or the previous one.
    SectionMove(bool),
    /// The focused section plays the next (`true`) or the previous scene.
    SectionScene(bool),
    /// The focused section's length (ticks); no longer Auto.
    SectionLength(i64),
    Browse(Browse),
    /// A filter index from the indicated Browser view.
    BrowseAt(Browse, u64),
    /// The Plug-in page's SHIFT layer, on the focused slot: `edit` (its plug-in's
    /// window), `move_left` / `move_right` (swap it with the slot before or after),
    /// `bypass` (on or off), `remove`.
    SlotEdit(&'static str),
    /// The plug-in browser's LOAD: entry `.0` of [`ControlView::modules`] (from 0) in
    /// place of the focused slot, or into the "+"; `None` takes the focused slot out.
    LoadModule(Option<usize>),
    /// Every voice that's sounding ends at once (Maschine's Choke All Notes). Nothing changes
    /// state: the next notes play as usual.
    ChokeAll,
    /// Pattern `pattern` of group `group` deleted (both from 0).
    DeletePattern {
        group: usize,
        pattern: usize,
    },
    /// Sound `sound` of group `group` (both from 0): its Audio plug-in's loop switched on
    /// or off in the pattern the group plays.
    ToggleAudioLoop {
        group: usize,
        sound: usize,
    },
    /// Group `group`'s pattern `to` becomes a copy of its pattern `from`; past the last, a
    /// new pattern goes there.
    CopyPattern {
        group: usize,
        from: usize,
        to: usize,
    },
    /// Scene `.0` deleted (not the last one); its patterns stay.
    DeleteScene(usize),
    /// Scene `to` plays what scene `from` plays; past the last, a new scene goes there.
    CopyScene {
        from: usize,
        to: usize,
    },
    /// Group `to` is replaced by a copy of group `from`; past the last, a new group.
    CopyGroup {
        from: usize,
        to: usize,
    },
    /// Move a Group one slot, exchanging places with its neighbour.
    MoveGroup {
        from: usize,
        to: usize,
    },
    /// The answer to [`View::bounce`]'s question (`no`, `once`, `always`), or `cancel`
    /// for the bounce running.
    BounceAnswer(&'static str),
    /// Move a Sound of `group` one slot, exchanging places with its neighbour.
    MoveSound {
        group: usize,
        from: usize,
        to: usize,
    },
    /// Sound `to` of the focused group is replaced by a copy of its sound `from`, with its
    /// notes.
    CopySound {
        from: usize,
        to: usize,
    },
    /// Copy a Sound between (group, pad) pairs, optionally replacing pattern events.
    DuplicateSound {
        source: (usize, usize),
        destination: (usize, usize),
        with_events: bool,
    },
    /// Duplicate the focused Song clip.
    DuplicateClip,
    /// Duplicate an Ideas scene or Song section to the next empty pad.
    DuplicateSceneTo {
        from: usize,
        to: usize,
    },
    DuplicateSectionTo {
        from: usize,
        to: usize,
    },
    /// Copy a Group to an occupied slot or the next unused Group button.
    DuplicateGroup {
        from: usize,
        to: usize,
        with_events: bool,
    },
    /// Channel's aux send `aux` (0 or 1): its level as stored, 0..1 (0.75 unity).
    SetSend {
        group: usize,
        sound: Option<usize>,
        aux: usize,
        level: f64,
    },
    /// Channel's swing amount, 0–100 %: a sound's, a group's, or with no group the song's.
    SetChannelSwing {
        group: Option<usize>,
        sound: Option<usize>,
        amount: f64,
    },
    /// A sound's Sampler's tune to `semitones`; with no sound, every Sampler in the group
    /// moved by the same amount so that its first is at `semitones`.
    SetTune {
        group: usize,
        sound: Option<usize>,
        semitones: f64,
    },
    /// The cue channel's level in dB.
    CueDb(f64),
    /// Stereo input `.0`'s level in dB (the first two have one).
    InputDb(usize, f64),
    /// The inputs' meters wanted: the input stays open for them, with no sound taking it.
    WatchInput(bool),
    /// The library panel of the main window shown or not, for a controller with no screens.
    Library(bool),
    /// Control knob `.0` (from 0) back to its default.
    ResetKnob(usize),
    /// Group `group`'s Perform FX's mode (0 Filter … 7 Scratcher; `View::perform_modes`).
    PerformMode {
        group: usize,
        mode: usize,
    },
    /// The Settings page's values kept filled while a controller without that page wants them.
    SettingsWanted(bool),
}

/// One OSO slot as the Jam script publishes it (`deckard.oso`): what the strip draws,
/// and nothing else. `value` is the display text, `sub` the transcribed third-row
/// sub-label (`None` where the reference leaves the row blank), `group` the spanning
/// header (`None` where the reference shows none). Holes are `None` in the page's
/// `slots`. The script's own key for the parameter (`RootNote`) stays in the script: no
/// host code looks a slot up by name, and a required field nobody reads only failed
/// scripts that had a slot the host ignored.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OsoSlot {
    pub value: String,
    pub sub: Option<String>,
    pub group: Option<String>,
}

/// The Jam script's focused OSO page (`deckard.oso`): the title without its counter,
/// the 1-based `page` and total `pages` for the `n/N` counter, the page-scoped slots
/// (`None` is a hole), and the script's own cursor — `focus`, a 0-based page slot with
/// holes counted, and whether it is being changed (`editing`).
///
/// The cursor is the script's on every page, menu or tab: the strip draws it and routes
/// the ENCODER to the script, which owns the press and the turn alike. A viewer-side
/// cursor existed once and drifted from the script's (three places kept a copy and the
/// underline sat on a slot the encoder was not on). Stored so the viewer reads it
/// without Lua.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OsoPage {
    pub title: String,
    pub page: usize,
    pub pages: usize,
    pub slots: Vec<Option<OsoSlot>>,
    pub focus: usize,
    pub editing: bool,
}
/// Where the pads play.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PadSetup {
    /// Hits play sounds (not while SELECT, MUTE, SOLO or ERASE is held).
    pub play: bool,
    /// A temporary picker releases to this same playable pad map.
    pub resume_on: Option<&'static str>,
    /// Keyboard mode: every pad plays this sound at its own pitch.
    pub keys: Option<(usize, [i64; 16])>,
    /// Chords mode: every pad plays its chord's notes instead (128: none).
    pub chords: Option<[[i64; 16]; 16]>,
}
/// The page shown when the scripts start.
pub const FIRST_PAGE: &str = "control";

/// The theme the screens draw with unless another is picked (`themes/<name>.lua`).
pub const THEME: &str = "maschine";

/// How often the user folder is checked for edited scripts.
const RELOAD_EVERY: Duration = Duration::from_millis(500);

/// What the scripts and the engine share while a handler runs.
pub(crate) struct Shared {
    /// What the scripts see, and a count that goes up when it changes. (Shared: a
    /// `deckard.state()` table fills in its parts from the view it was made for.)
    pub view: Rc<View>,
    pub view_id: u64,
    /// Seconds since the surface started.
    pub now: f64,
    /// Until when (seconds on the `now` clock) the page asked for the screens to keep
    /// being redrawn (`deckard.redraw_until`), for a timer that ends with no event.
    pub redraw_until: f64,
    /// Buttons held (the scripts' names: `SHIFT`, `PLAY`…), and pads held (0..16).
    pub held: HashSet<String>,
    pub pads: [bool; 16],
    pub actions: Vec<Action>,
    pub page: String,
    pub leds: Leds,
    pub pinned: BTreeSet<String>,
    pub shown_pin: Option<(String, String)>,
    /// The Jam script's focused OSO page, as `deckard.oso` last published it.
    pub oso: Option<OsoPage>,
    /// The name typed for [`Action::SaveNamed`], until the app takes it.
    pub name: Option<String>,
    /// The network and password for [`Action::WifiConnect`], until the app takes them.
    pub wifi: Option<(String, Option<String>)>,
    /// Root's password for [`Action::Ssh`], until the app takes it.
    pub ssh_password: Option<String>,
    /// The file pages' password for [`Action::Files`], until the app takes it.
    pub files_password: Option<String>,
    /// The name for [`Action::ChannelName`], until the app takes it.
    pub channel_name: Option<String>,
    /// The name for [`Action::Rename`], until the app takes it.
    pub rename: Option<String>,
    /// What the scripts keep across a reload (`deckard.remember`, `deckard.recall`): a
    /// new theme reloads them, and a page stays as it was.
    pub memo: Rc<RefCell<HashMap<String, String>>>,
}

impl Shared {
    /// A new view for the scripts: `deckard.state()` makes its table again.
    pub(crate) fn set_view(&mut self, view: Rc<View>) {
        self.view = view;
        self.view_id = self.view_id.wrapping_add(1);
    }
}

/// The loaded scripts.
struct Run {
    lua: Lua,
    shared: Rc<RefCell<Shared>>,
}

pub struct Surface {
    sources: sources::Sources,
    /// The theme's name (`themes/<name>.lua`).
    theme: String,
    /// LCD colour (`yellow`, `red` or `blue`). Read by `themes/lcd.lua`.
    lcd_mode: String,
    run: Option<Run>,
    /// The last script error, shown in the app and on the screens.
    error: RefCell<Option<String>>,
    epoch: Instant,
    checked: Option<Instant>,
    /// The desktop colours' generation the System theme last loaded with.
    system_seen: u64,
    /// The last picture sent, and how many were sent.
    picture: Option<Vec<[u8; 4]>>,
    last_ops: Option<([u8; 3], Vec<screen::DrawOp>)>,
    /// A picture was added since: the same drawing commands may now look different.
    pictures_changed: std::cell::Cell<bool>,
    /// The last picture drew a `filter` picture over the knobs.
    filter_drawn: std::cell::Cell<bool>,
    frames: u64,
    /// Pictures the scripts can draw ([`Surface::add_picture`]).
    pictures: screen::Pictures,
    external_picture_revision: std::cell::Cell<u64>,
    /// Held-page buttons pinned open (`EVENTS`, `SCENE`, `PATTERN`…), kept across script
    /// reloads and saved in preferences.
    pinned: BTreeSet<String>,
    shown_pin: Option<(String, String)>,
    /// [`Shared::memo`], kept here across reloads.
    memo: Rc<RefCell<HashMap<String, String>>>,
    /// How often [`outputs`](Surface::outputs) draws the screens.
    pace: screen_pace::ScreenPace,
}

impl Default for Surface {
    fn default() -> Surface {
        Surface::new()
    }
}

impl Surface {
    /// The shipped scripts only.
    pub fn new() -> Surface {
        Surface::with_user_dir(None)
    }

    /// The shipped scripts, with the files in `user` (if any) in place of theirs.
    pub fn with_user_dir(user: Option<PathBuf>) -> Surface {
        let mut s = Surface {
            sources: sources::Sources::new(user),
            theme: THEME.to_string(),
            lcd_mode: "yellow".to_string(),
            run: None,
            error: RefCell::new(None),
            epoch: Instant::now(),
            checked: None,
            system_seen: system_theme::generation(),
            picture: None,
            last_ops: None,
            pictures_changed: std::cell::Cell::new(false),
            filter_drawn: std::cell::Cell::new(false),
            frames: 0,
            pictures: Default::default(),
            external_picture_revision: std::cell::Cell::new(0),
            pinned: BTreeSet::new(),
            shown_pin: None,
            memo: Rc::default(),
            pace: Default::default(),
        };
        s.load();
        s
    }

    /// Draw with theme `name` (`themes/<name>.lua`); a theme that doesn't load leaves
    /// the last one.
    pub fn set_theme(&mut self, name: &str) {
        if name == self.theme {
            return;
        }
        let old = std::mem::replace(&mut self.theme, name.to_string());
        if !self.load() {
            self.theme = old;
        }
    }

    /// Load the current theme again, even when its name did not change. Saving over
    /// the theme that is already showing would otherwise leave the old colours up.
    pub fn reload_theme(&mut self) -> bool {
        self.load()
    }

    /// A named colour of the theme that is showing, if that theme set one.
    pub fn rgb(&self, name: &str) -> Option<[u8; 3]> {
        self.run.as_ref()?.lua.app_data_ref::<screen::ThemeCache>()?.rgb(name)
    }

    /// Paint `look` onto the theme that is showing, and drop the last picture so the
    /// screens take the new colours on the next draw. Nothing is written to disk.
    pub fn apply_look(&mut self, look: theme_file::Look) -> bool {
        let Some(run) = &self.run else { return false };
        let lua = &run.lua;
        let Ok(theme) = lua.named_registry_value::<Table>("deckard.theme") else { return false };
        let Ok(colors) = theme.get::<Table>("colors") else { return false };
        for (name, rgb) in theme_file::painted(&look) {
            let Ok(t) = rgb_table(lua, rgb) else { return false };
            if colors.set(name, t).is_err() {
                return false;
            }
        }
        let Ok(cache) = screen::ThemeCache::from_theme(&theme) else { return false };
        lua.set_app_data(cache);
        self.last_ops = None;
        true
    }

    /// The LCD's colour. Reloads when that theme is the one showing, so the screens
    /// pick the pair up.
    pub fn set_lcd(&mut self, mode: &str) {
        let mode = lcd::mode(mode).to_string();
        if self.lcd_mode == mode {
            return;
        }
        let old_mode = std::mem::replace(&mut self.lcd_mode, mode);
        if self.theme == "lcd" && !self.load() {
            self.lcd_mode = old_mode;
        }
    }

    pub fn theme(&self) -> &str {
        &self.theme
    }

    /// The themes there are: DECKARD's, and the user's own.
    pub fn themes(&self) -> Vec<String> {
        self.sources.list("themes")
    }

    /// The last script error, if there is one.
    pub fn error(&self) -> Option<String> {
        self.error.borrow().clone()
    }

    /// The page shown.
    /// The name typed for the last [`Action::SaveNamed`] (once).
    pub fn take_name(&self) -> Option<String> {
        self.run.as_ref().and_then(|r| r.shared.borrow_mut().name.take())
    }

    /// The name for the last [`Action::ChannelName`] (once).
    pub fn take_channel_name(&self) -> Option<String> {
        self.run.as_ref().and_then(|r| r.shared.borrow_mut().channel_name.take())
    }

    /// The name for the last [`Action::Rename`] (once).
    pub fn take_rename(&self) -> Option<String> {
        self.run.as_ref().and_then(|r| r.shared.borrow_mut().rename.take())
    }

    /// The password for the last [`Action::Ssh`] (once).
    pub fn take_ssh_password(&self) -> Option<String> {
        self.run.as_ref().and_then(|r| r.shared.borrow_mut().ssh_password.take())
    }

    /// The password typed for the last [`Action::Files`] (once).
    pub fn take_files_password(&self) -> Option<String> {
        self.run.as_ref().and_then(|r| r.shared.borrow_mut().files_password.take())
    }

    /// The network (and password) for the last [`Action::WifiConnect`] (once).
    pub fn take_wifi(&self) -> Option<(String, Option<String>)> {
        self.run.as_ref().and_then(|r| r.shared.borrow_mut().wifi.take())
    }

    pub fn page(&self) -> String {
        self.run.as_ref().map_or(FIRST_PAGE.to_string(), |r| r.shared.borrow().page.clone())
    }

    fn set_error(&self, e: impl std::fmt::Display) {
        *self.error.borrow_mut() = Some(e.to_string().lines().next().unwrap_or_default().to_string());
    }

    /// Load the scripts; on an error the last working ones stay.
    fn load(&mut self) -> bool {
        if let Some(r) = &self.run {
            let sh = r.shared.borrow();
            self.pinned = sh.pinned.clone();
            self.shown_pin = sh.shown_pin.clone();
        }
        let page = self.run.as_ref().map_or(FIRST_PAGE.to_string(), |r| r.shared.borrow().page.clone());
        match start(
            &self.sources,
            page,
            &self.theme,
            lcd::look(&self.lcd_mode),
            self.pinned.clone(),
            self.shown_pin.clone(),
            self.memo.clone(),
        ) {
            Ok(run) => {
                run.lua.set_app_data(self.pictures.clone());
                let mapping_error = run.lua.app_data_ref::<MappingErrors>().and_then(|e| e.0.first().cloned());
                self.run = Some(run);
                *self.error.borrow_mut() = None;
                if let Some(e) = mapping_error {
                    self.set_error(e);
                }
                self.picture = None;
                self.last_ops = None;
                true
            }
            Err(e) => {
                self.set_error(e);
                false
            }
        }
    }

    /// Held-page buttons whose pins (`SCREEN_1`) are switched on.
    pub fn pinned(&self) -> BTreeSet<String> {
        self.run.as_ref().map_or_else(|| self.pinned.clone(), |r| r.shared.borrow().pinned.clone())
    }

    /// The pinned button whose page is currently open on screen, if any.
    pub fn pinned_open(&self) -> Option<String> {
        match &self.run {
            Some(r) => {
                let sh = r.shared.borrow();
                let (btn, _) = sh.shown_pin.as_ref()?;
                (sh.pinned.contains(btn) && hold_page(btn) == Some(sh.page.as_str())).then(|| btn.clone())
            }
            None => self.shown_pin.as_ref().and_then(|(b, _)| self.pinned.contains(b).then(|| b.clone())),
        }
    }

    /// Fast zero-allocation check whether [`Surface::pinned`] and [`Surface::pinned_open`]
    /// match `pinned` and `open`.
    pub fn pins_match(&self, pinned: &BTreeSet<String>, open: Option<&str>) -> bool {
        match &self.run {
            Some(r) => {
                let sh = r.shared.borrow();
                let cur_open = sh
                    .shown_pin
                    .as_ref()
                    .and_then(|(b, _)| (sh.pinned.contains(b) && hold_page(b) == Some(sh.page.as_str())).then_some(b.as_str()));
                sh.pinned == *pinned && cur_open == open
            }
            None => {
                let cur_open = self.shown_pin.as_ref().and_then(|(b, _)| self.pinned.contains(b).then_some(b.as_str()));
                self.pinned == *pinned && cur_open == open
            }
        }
    }

    /// Restore saved page pins (and `open` on screen if it is pinned).
    pub fn set_pinned(&mut self, pinned: BTreeSet<String>, open: Option<&str>) {
        let open = open.filter(|b| pinned.contains(*b)).and_then(|b| Some((b, hold_page(b)?)));
        let base = self.run.as_ref().map_or_else(
            || FIRST_PAGE.to_string(),
            |r| {
                let sh = r.shared.borrow();
                sh.shown_pin
                    .as_ref()
                    .filter(|(b, _)| hold_page(b) == Some(sh.page.as_str()))
                    .map_or_else(|| sh.page.clone(), |(_, back)| back.clone())
            },
        );
        self.pinned = pinned;
        self.shown_pin = open.map(|(b, _)| (b.to_string(), base.clone()));
        if let Some(r) = &self.run {
            let target_page = open.map_or(base, |(_, pg)| pg.to_string());
            {
                let mut sh = r.shared.borrow_mut();
                sh.pinned = self.pinned.clone();
                sh.shown_pin = self.shown_pin.clone();
            }
            let _ = sync_lua_pin(&r.lua, self.shown_pin.as_ref());
            r.shared.borrow_mut().page = target_page;
        }
    }

    /// Draw the screens in [`outputs`](Surface::outputs) at most once every `gap`, but at
    /// once after the controller's input (zero, the default: on every call).
    pub fn set_screen_gap(&mut self, gap: Duration) {
        self.pace.gap = gap;
    }

    /// How long until a screen picture [`outputs`](Surface::outputs) put off is due, if
    /// it put one off: the app wakes then.
    pub fn screen_owed(&self) -> Option<Duration> {
        self.pace.owed(Instant::now())
    }

    /// Whether a button or pad is held (the pages may be timing it: `tick` wants
    /// calling often).
    pub fn holding(&self) -> bool {
        self.run.as_ref().is_some_and(|r| {
            let sh = r.shared.borrow();
            !sh.held.is_empty() || sh.pads.iter().any(|&p| p)
        })
    }

    /// Whether the theme moves by itself (a `chase` border): the screens want drawing
    /// often, even with nothing happening.
    pub fn animates(&self) -> bool {
        self.run.as_ref().is_some_and(|r| {
            r.lua.app_data_ref::<screen::ThemeCache>().is_some_and(|c| c.animates) || {
                let sh = r.shared.borrow();
                sh.redraw_until > sh.now
            }
        })
    }

    /// The pages' timer: `tick()` for the page shown, then `global.lua` (as for events),
    /// as often as the app updates.
    pub fn tick(&mut self, v: &View, now: Instant) -> Vec<Action> {
        let r = self.with(v, Some(now), |run| {
            self.dispatch(run, "tick", ());
        });
        r.map(|(_, a)| a).unwrap_or_default()
    }

    /// Load the scripts again if the user's files changed (checked at most twice a
    /// second). Whether they were reloaded.
    pub fn poll(&mut self, now: Instant) -> bool {
        if self.checked.is_some_and(|t| now.duration_since(t) < RELOAD_EVERY) {
            return false;
        }
        self.checked = Some(now);
        // The System theme follows the desktop: new colours there load it again.
        let generation = system_theme::generation();
        if std::mem::replace(&mut self.system_seen, generation) != generation && self.theme == "system" {
            self.sources.changed_lately();
            return self.load();
        }
        self.sources.changed_lately() && self.load()
    }

    /// Load the scripts again if the user's files changed.
    pub fn reload(&mut self) -> bool {
        self.sources.changed() && self.load()
    }

    /// Set what the scripts see, run `f`, and take the actions they asked for.
    fn with<R>(&self, v: &View, now: Option<Instant>, f: impl FnOnce(&Run) -> R) -> Option<(R, Vec<Action>)> {
        let run = self.run.as_ref()?;
        {
            let mut sh = run.shared.borrow_mut();
            // (The view given by `share_view` is the one held: nothing to compare.)
            if !std::ptr::eq(&*sh.view, v) && *sh.view != *v {
                sh.set_view(Rc::new(v.clone()));
            }
            if let Some(now) = now {
                sh.now = now.saturating_duration_since(self.epoch).as_secs_f64();
            }
        }
        let r = f(run);
        let actions = std::mem::take(&mut run.shared.borrow_mut().actions);
        Some((r, actions))
    }

    /// The shown page's script, then `global.lua`: each handler that exists gets the
    /// call until one returns `true`. Whether one did.
    fn dispatch(&self, run: &Run, handler: &str, args: impl mlua::IntoLuaMulti + Clone) -> bool {
        for t in self.tables(run) {
            let Ok(Some(f)) = t.get::<Option<Function>>(handler) else { continue };
            match f.call::<Value>(args.clone()) {
                Ok(Value::Boolean(true)) => return true,
                Ok(_) => {}
                Err(e) => {
                    self.set_error(e);
                    return true;
                }
            }
        }
        false
    }

    /// `global.lua`'s handler alone, if it has it: whether it returned `true`.
    fn call_global(&self, run: &Run, handler: &str, args: impl mlua::IntoLuaMulti) -> bool {
        let Ok(g) = run.lua.named_registry_value::<Table>("deckard.global") else { return false };
        let Ok(Some(f)) = g.get::<Option<Function>>(handler) else { return false };
        match f.call::<Value>(args) {
            Ok(v) => matches!(v, Value::Boolean(true)),
            Err(e) => {
                self.set_error(e);
                true
            }
        }
    }

    /// The shown page's table (if it loads) and the global one, in that order.
    fn tables(&self, run: &Run) -> Vec<Table> {
        // (A question about unsaved changes shows over the page until it's answered.)
        let page = {
            let sh = run.shared.borrow();
            // (Saving a new project from the question names it first, over the question.)
            if sh.view.ask.is_some() && sh.page != "name" {
                "ask".to_string()
            } else if sh.view.bounce.is_some() {
                "bounce".to_string()
            } else {
                sh.page.clone()
            }
        };
        self.page_tables(run, &page)
    }

    fn page_tables(&self, run: &Run, page: &str) -> Vec<Table> {
        let mut out = Vec::new();
        match page_table(&run.lua, page) {
            Ok(Some(t)) => out.push(t),
            Ok(None) => {}
            Err(e) => self.set_error(e),
        }
        if let Ok(g) = run.lua.named_registry_value::<Table>("deckard.global") {
            out.push(g);
        }
        out
    }

    /// The page shown and the pads' mode ("pad", "keyboard", "chords", "step"), kept
    /// with a saved project (BUGS #6).
    pub fn screen(&self) -> Option<(String, String)> {
        let run = self.run.as_ref()?;
        let require: Function = run.lua.globals().get("require").ok()?;
        let mode: String = require.call::<Table>("lib.pads").ok()?.get("mode").ok()?;
        let cur = self.page();
        let back = require.call::<Table>("lib.pin").ok().and_then(|p| p.get::<Option<Table>>("shown").ok().flatten()).and_then(|s| {
            let btn: String = s.get("button").ok()?;
            (hold_page(&btn) == Some(cur.as_str())).then(|| s.get::<String>("back").ok())?
        });
        Some((back.unwrap_or(cur), mode))
    }

    /// Come back to a saved project's [`Surface::screen`]: `global.lua`'s `restore`.
    pub fn restore(&mut self, page: &str, mode: &str, v: &View, now: Instant) -> Vec<Action> {
        let reopen = self.pinned_open();
        let r = self.with(v, Some(now), |run| {
            if reopen.is_some() {
                let _ = sync_lua_pin(&run.lua, None);
            }
            self.call_global(run, "restore", (page, mode));
            if let Some(btn) = &reopen
                && let Some(pg) = hold_page(btn)
            {
                let back = run.shared.borrow().page.clone();
                let pair = (btn.clone(), back);
                if sync_lua_pin(&run.lua, Some(&pair)).is_ok() {
                    run.shared.borrow_mut().page = pg.to_string();
                }
            }
        });
        r.map(|(_, a)| a).unwrap_or_default()
    }

    /// One MK3 event, at `now`: what the app should do.
    pub fn event(&mut self, ev: &Event, v: &View, now: Instant) -> Vec<Action> {
        self.pace.input = true;
        let r = self.with(v, Some(now), |run| match *ev {
            Event::Button(hw, down) => {
                let name = names::button(hw);
                // A shortcut such as SHIFT + MUTE consumes the press before it becomes a held modifier.
                let shift = run.shared.borrow().held.contains("SHIFT");
                if down && shift && self.call_global(run, "shift_button", name.as_str()) {
                    return;
                }
                {
                    let mut sh = run.shared.borrow_mut();
                    if down {
                        sh.held.insert(name.clone());
                    } else if !sh.held.remove(&name) {
                        return; // The shortcut consumed the press, even if SHIFT was released first.
                    }
                }
                if !self.call_global(run, "before_button", (name.as_str(), down)) {
                    self.dispatch(run, "button", (name, down));
                }
            }
            Event::PadOn(pad, velocity) if (1..=16).contains(&pad) => {
                if self.call_global(run, "before_pad", pad) {
                    return;
                }
                run.shared.borrow_mut().pads[pad - 1] = true;
                // (With SHIFT held, global.lua's `shift_pad` first: the shortcuts printed
                // on the pads, before any page, as Maschine's.)
                let shift = run.shared.borrow().held.contains("SHIFT");
                if !(shift && self.call_global(run, "shift_pad", (pad, velocity))) {
                    self.dispatch(run, "pad", (pad, velocity));
                }
            }
            Event::PadOff(pad) if (1..=16).contains(&pad) => {
                run.shared.borrow_mut().pads[pad - 1] = false;
                if !self.call_global(run, "before_pad_off", pad) {
                    self.dispatch(run, "pad_off", pad);
                }
            }
            Event::Knob(k, amount) if k < 8 => {
                self.call_global(run, "knob_turned", ());
                self.dispatch(run, "knob", (k + 1, amount));
            }
            Event::Wheel(steps) if !self.call_global(run, "wheel_mode", steps) => {
                self.dispatch(run, "wheel", steps);
            }
            // (Fingers from 1; "down", "move" or "up".)
            Event::Touch(finger, kind, pos) => {
                let kind = ["down", "move", "up"].get(kind as usize).copied().unwrap_or("move");
                self.dispatch(run, "touch", (finger + 1, kind, pos));
            }
            _ => {}
        });
        r.map(|(_, a)| a).unwrap_or_default()
    }

    /// Where the pads play now: the page's `pads()`, else the global one's; with
    /// neither, every pad plays its sound.
    pub fn pads(&self, v: &View) -> PadSetup {
        let all = PadSetup { play: true, resume_on: None, keys: None, chords: None };
        let r = self.with(v, None, |run| self.pads_in(run, all));
        r.map_or(all, |(p, _)| p)
    }

    fn pads_in(&self, run: &Run, all: PadSetup) -> PadSetup {
        let mut setup = self.pad_setup_in(run, self.tables(run), all, None);
        if !setup.play
            && let Some((button, back)) = self.pick_release(run)
        {
            let resumed = self.pad_setup_in(run, self.page_tables(run, &back), all, button.strip_prefix("BUTTON_"));
            if resumed.play && resumed.keys == setup.keys && resumed.chords == setup.chords {
                setup.resume_on = Some(button);
            }
        }
        setup
    }

    fn pick_release(&self, run: &Run) -> Option<(&'static str, String)> {
        let sh = run.shared.borrow();
        if sh.view.ask.is_some() || sh.view.bounce.is_some() {
            return None;
        }
        drop(sh);
        let global: Table = run.lua.named_registry_value("deckard.global").ok()?;
        let f: Function = global.get("pick_release").ok()?;
        let (button, back) = f.call::<(Option<String>, Option<String>)>(()).ok()?;
        match button.as_deref() {
            Some("PATTERN") => Some(("BUTTON_PATTERN", back?)),
            Some("SCENE") => Some(("BUTTON_SCENE", back?)),
            _ => None,
        }
    }

    fn pad_setup_in(&self, run: &Run, tables: Vec<Table>, all: PadSetup, releasing: Option<&str>) -> PadSetup {
        let mut setup = all;
        for t in tables {
            let Ok(Some(f)) = t.get::<Option<Function>>("pads") else { continue };
            match f.call::<Option<Table>>(releasing) {
                Ok(Some(p)) => {
                    setup = pad_setup(&p).unwrap_or(all);
                    break;
                }
                Ok(None) => {}
                Err(e) => {
                    self.set_error(e);
                    break;
                }
            }
        }
        // (With SHIFT held the pads run the shortcuts printed under them, never playing:
        // nothing is heard or recorded.)
        if run.shared.borrow().held.contains("SHIFT") {
            setup.play = false;
        }
        setup
    }

    /// Both LED reports: every LED dark first, then what
    /// `global.lua`'s `leds()` and the page's set.
    pub fn leds(&self, v: &View) -> Leds {
        let r = self.with(v, None, |run| self.leds_in(run));
        r.map_or_else(leds::blank, |(l, _)| l)
    }

    fn leds_in(&self, run: &Run) -> Leds {
        run.shared.borrow_mut().leds = leds::blank();
        for t in self.tables(run).into_iter().rev() {
            let Ok(Some(f)) = t.get::<Option<Function>>("leds") else { continue };
            if let Err(e) = f.call::<()>(()) {
                self.set_error(e);
            }
        }
        self.call_global(run, "after_leds", ());
        let mut out = run.shared.borrow().leds.clone();
        // Pads and groups are one colour on an LCD: the mode's hue, keeping whatever
        // shade the page chose (bright, dim, or off). The strip still shows play position.
        if self.theme == "lcd" {
            one_colour(&mut out, lcd::look(&self.lcd_mode).led);
        }
        out
    }

    /// Pads, LEDs and screens together for one view (comparing [`View`] once instead of
    /// three times).
    pub fn outputs(&mut self, v: &View) -> (PadSetup, Leds, Option<(u64, screen::Picture)>) {
        let all = PadSetup { play: true, resume_on: None, keys: None, chords: None };
        let draw = self.pace.due(Instant::now(), self.pictures_changed.get());
        let Some((pads, leds, p)) = self
            .with(v, None, |run| (self.pads_in(run, all), self.leds_in(run), draw.then(|| self.draw_picture_in(run, v))))
            .map(|(res, _)| res)
        else {
            return (all, leds::blank(), None);
        };
        (pads, leds, p.and_then(|p| self.changed_picture(p)))
    }

    /// What the scripts see, from now on `v`: the app's one copy of this frame's view,
    /// which the calls given `&*v` then take as it is, not compared and copied again.
    pub fn share_view(&mut self, v: &Rc<View>) {
        let Some(run) = &self.run else { return };
        let mut sh = run.shared.borrow_mut();
        if Rc::ptr_eq(&sh.view, v) {
            return;
        }
        if *sh.view == **v {
            // (The same values: what the scripts made from them stays.)
            sh.view = v.clone();
        } else {
            sh.set_view(v.clone());
        }
    }

    fn changed_picture(&mut self, p: screen::Picture) -> Option<(u64, screen::Picture)> {
        let changed =
            self.pictures_changed.replace(false) || self.last_ops.as_ref().is_none_or(|(bg, ops)| *bg != p.background || *ops != p.ops);
        if !changed {
            return None;
        }
        self.last_ops = Some((p.background, p.ops.clone()));
        self.frames += 1;
        Some((self.frames, p))
    }

    /// Both screens' drawing commands, if they changed since the last call: a count that
    /// goes up with each new picture, and the picture to rasterize off the UI thread.
    pub fn screen_picture(&mut self, v: &View) -> Option<(u64, screen::Picture)> {
        let p = self.draw_picture(v);
        self.changed_picture(p)
    }

    /// Both screens, if they changed since the last call: a count that goes up with each
    /// new picture, and the picture (960 × 272 RGBA, the left screen first).
    pub fn screens(&mut self, v: &View) -> Option<(u64, Vec<[u8; 4]>)> {
        let mut p = self.draw_picture(v);
        let changed =
            self.pictures_changed.replace(false) || self.last_ops.as_ref().is_none_or(|(bg, ops)| *bg != p.background || *ops != p.ops);
        if !changed {
            return None;
        }
        self.last_ops = Some((p.background, p.ops.clone()));
        p.rasterize();
        let px = p.px;
        if self.picture.as_ref() == Some(&px) {
            return None;
        }
        self.picture = Some(px.clone());
        self.frames += 1;
        Some((self.frames, px))
    }

    /// Both screens as they are now, changed or not (960 × 272 RGBA).
    pub fn picture(&self, v: &View) -> Vec<[u8; 4]> {
        self.draw(v)
    }

    /// The text both screens show now, in the order drawn (for tests).
    #[cfg(test)]
    pub fn screen_text(&self, v: &View) -> Vec<String> {
        self.draw_picture(v).texts
    }

    /// `global.lua`'s `draw(screen, theme)`, then the page's; a script error over them.
    fn draw(&self, v: &View) -> Vec<[u8; 4]> {
        let mut p = self.draw_picture(v);
        p.rasterize();
        p.px
    }

    /// Give the scripts picture `key` to draw (`screen:image`): a plug-in's thumbnail
    /// (`thumb`) or its logo, RGBA, `w` × `h`.
    pub fn add_picture(&self, key: &str, thumb: bool, w: usize, h: usize, px: Vec<[u8; 4]>) {
        if px.len() == w * h {
            self.pictures.borrow_mut().insert((key.to_string(), thumb), std::sync::Arc::new(screen::Image { w, h, px }));
            self.pictures_changed.set(true);
        }
    }

    /// Drop cached external assets on catalog refresh while retaining the app's built-ins.
    pub fn refresh_external_pictures(&self, revision: u64, keep: &[&str]) {
        if self.external_picture_revision.replace(revision) != revision {
            self.pictures.borrow_mut().retain(|(key, _), _| keep.contains(&key.as_str()));
            self.pictures_changed.set(true);
        }
    }

    /// Whether the surface already has picture `key` (`thumb`: thumbnail, else logo).
    pub fn has_picture(&self, key: &str, thumb: bool) -> bool {
        self.pictures.borrow().contains_key(&(key.to_string(), thumb))
    }

    /// The knob pages of the mapping for plug-in `name`, if one matches and has pages
    /// (`mappings/` in the controller scripts; the user's win).
    pub fn mapping_pages(&self, name: &str) -> Option<Vec<widget::mapping::PageParams>> {
        let run = self.run.as_ref()?;
        let all = run.lua.app_data_ref::<widget::Mappings>()?;
        let pages = widget::mapping::find(&all.0, name, "", "")?.page_params();
        (!pages.is_empty()).then_some(pages)
    }

    /// Whether the last picture drew a `filter` picture over the knobs: then it can show
    /// the plug-in's output spectrum ([`ControlView::output_spectrum`]).
    pub fn drew_filter_picture(&self) -> bool {
        self.filter_drawn.get()
    }

    /// Whether the focused plug-in's mapping requests an EQ spectrum.
    pub fn mapping_shows_eq(&self, name: &str, vendor: &str, id: &str) -> bool {
        self.run
            .as_ref()
            .and_then(|run| {
                let all = run.lua.app_data_ref::<widget::Mappings>()?;
                let mapping = widget::mapping::find(&all.0, name, vendor, id)?;
                Some(mapping.kind == "eq" && (mapping.matches.builtin.is_none() || (vendor.is_empty() && id.is_empty())))
            })
            .unwrap_or(false)
    }

    /// The widgets' look in the theme shown now (for the widgets' golden tests).
    #[cfg(test)]
    pub(crate) fn widget_look(&self) -> Option<widget::Look> {
        self.run.as_ref().and_then(|r| r.lua.app_data_ref::<screen::ThemeCache>().map(|c| widget::Look::from_cache(&c)))
    }

    fn draw_picture(&self, v: &View) -> screen::Picture {
        let Some(p) = self.with(v, None, |run| self.draw_picture_in(run, v)).map(|(p, _)| p) else {
            let mut p = screen::Picture::new([0, 0, 0]);
            if let Some(name) = &v.loading {
                p.loading(name, None);
            }
            if let Some(e) = self.error() {
                p.error(&e);
            }
            return p;
        };
        p
    }

    fn draw_picture_in(&self, run: &Run, v: &View) -> screen::Picture {
        let res: mlua::Result<screen::Picture> = (|| {
            let theme: Table = run.lua.named_registry_value("deckard.theme")?;
            widget::set_theme_style(run.lua.app_data_ref::<screen::ThemeCache>().and_then(|c| c.picture_style));
            // (A theme in the focused group's colour: its accent, and what's lit, follow it.
            // Not `on_colour`: that's also the text on a row filled in the text colour,
            // as Browse's focused result.)
            if theme.get::<Option<bool>>("accent_from_group").ok().flatten() == Some(true)
                && let Some(g) = v.groups.get(v.group)
            {
                let rgb = g.rgb;
                let lum = 0.2126 * f32::from(rgb[0]) + 0.7152 * f32::from(rgb[1]) + 0.0722 * f32::from(rgb[2]);
                let on = if lum > 110.0 { [0x08, 0x10, 0x16] } else { [0xf2, 0xf6, 0xfa] };
                if let Some(mut cache) = run.lua.app_data_mut::<screen::ThemeCache>() {
                    cache.set_colour("accent", rgb);
                    cache.set_colour("button_selected", rgb);
                    cache.set_colour("button_selected_text", on);
                    cache.accent = rgb;
                }
                let colors: Table = theme.get("colors")?;
                for (k, c) in [("accent", rgb), ("button_selected", rgb), ("button_selected_text", on)] {
                    colors.set(k, run.lua.create_sequence_from(c)?)?;
                }
            }
            let (field, text, accent) = match run.lua.app_data_ref::<screen::ThemeCache>() {
                Some(cache) => (cache.background, cache.text, cache.accent),
                None => {
                    let colors: Table = theme.get("colors")?;
                    (
                        screen::colour(&run.lua, &colors.get::<Value>("background")?)?,
                        screen::colour(&run.lua, &colors.get::<Value>("text")?)?,
                        screen::colour(&run.lua, &colors.get::<Value>("accent")?)?,
                    )
                }
            };
            // Plug-in pictures take the accent on their orange knobs and sit on the
            // field. Their light pixels stay white or black with that field: the Text
            // colour is for labels, not for the picture. The LCD theme is the exception,
            // because its one ink is the only colour that reads on its paper.
            let ink = plug_picture_ink(&self.theme, field, text);
            let mut pic = screen::Picture::new(field);
            pic.restyle_plugs = true;
            pic.plug_field = field;
            pic.plug_ink = ink;
            pic.plug_accent = accent;
            pic.caps = run.lua.app_data_ref::<screen::ThemeCache>().is_some_and(|c| c.caps);
            let ud = run.lua.create_userdata(pic)?;
            widget::begin_frame(&v.control.output_spectrum);
            for t in self.tables(run).into_iter().rev() {
                let Ok(Some(f)) = t.get::<Option<Function>>("draw") else { continue };
                if let Err(e) = f.call::<()>((ud.clone(), theme.clone())) {
                    self.set_error(e);
                }
            }
            if let Ok(g) = run.lua.named_registry_value::<Table>("deckard.global")
                && let Ok(Some(f)) = g.get::<Option<Function>>("after_draw")
                && let Err(e) = f.call::<()>((ud.clone(), theme.clone()))
            {
                self.set_error(e);
            }
            self.filter_drawn.set(widget::filter_drawn());
            ud.take::<screen::Picture>()
        })();
        let mut p = match res {
            Ok(p) => p,
            Err(e) => {
                self.set_error(e);
                screen::Picture::new([0, 0, 0])
            }
        };
        if let Some(name) = &v.loading {
            p.loading(name, run.lua.app_data_ref::<screen::ThemeCache>().map(|c| c.default_style));
        }
        if let Some(e) = self.error() {
            p.error(&e);
        }
        p
    }

    /// Run a Lua expression in the scripts' state (for tests).
    #[cfg(test)]
    fn eval<T: mlua::FromLua>(&self, code: &str) -> mlua::Result<T> {
        self.run.as_ref().expect("scripts loaded").lua.load(code).eval()
    }
}

/// A fresh Lua state with the API, `require` and the scripts loaded.
/// How deep themes may build on each other (`base = "…"`).
const THEME_BASES: usize = 4;

/// Theme `name`: what it leaves out of `colors`, `styles` (each style's fields too)
/// and the rest comes from its `base` theme, if it names one.
fn load_theme(lua: &Lua, sources: &sources::Sources, name: &str, depth: usize) -> mlua::Result<Table> {
    let theme: Table = sources::run(lua, sources, &format!("themes/{name}.lua"))?;
    let Some(base) = theme.get::<Option<String>>("base")? else { return Ok(theme) };
    if depth >= THEME_BASES {
        return Err(mlua::Error::runtime(format!("theme \"{name}\": its bases go too deep (a loop?)")));
    }
    let base = load_theme(lua, sources, &base, depth + 1)?;
    for pair in theme.pairs::<Value, Value>() {
        let (k, v) = pair?;
        let key = match &k {
            Value::String(s) => s.to_str()?.to_string(),
            _ => String::new(),
        };
        let merged = match (key.as_str(), &v, base.get::<Value>(k.clone())?) {
            ("colors", Value::Table(t), Value::Table(b)) => merge(lua, &b, t, false)?,
            ("styles", Value::Table(t), Value::Table(b)) => merge(lua, &b, t, true)?,
            _ => v,
        };
        base.set(k, merged)?;
    }
    Ok(base)
}

/// `over`'s entries over `base`'s (a copy); `deep`: tables in both merge too.
fn merge(lua: &Lua, base: &Table, over: &Table, deep: bool) -> mlua::Result<Value> {
    let out = lua.create_table()?;
    for pair in base.pairs::<Value, Value>() {
        let (k, v) = pair?;
        out.set(k, v)?;
    }
    for pair in over.pairs::<Value, Value>() {
        let (k, v) = pair?;
        let v = match (deep, &v, out.get::<Value>(k.clone())?) {
            (true, Value::Table(t), Value::Table(b)) => merge(lua, &b, t, false)?,
            _ => v,
        };
        out.set(k, v)?;
    }
    Ok(Value::Table(out))
}

/// The light parts of a plug-in picture. Not the theme's text colour.
pub(crate) fn plug_picture_ink(theme: &str, field: [u8; 3], text: [u8; 3]) -> [u8; 3] {
    if theme == "lcd" {
        return text;
    }
    let light = u16::from(field[0]) * 3 + u16::from(field[1]) * 6 + u16::from(field[2]);
    if light > 1400 { [0, 0, 0] } else { [255, 255, 255] }
}

/// The desktop's colours as `themes/system.lua` reads them: `mode` and each colour
/// by name as `{r, g, b}`.
fn system_table(lua: &Lua, p: &system_theme::Palette) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("mode", if p.dark { "dark" } else { "light" })?;
    for (name, rgb) in &p.colors {
        t.set(name.as_str(), rgb_table(lua, *rgb)?)?;
    }
    Ok(t)
}

/// `{r, g, b}` as a Lua array (1-based), which `themes/lcd.lua` mixes.
fn rgb_table(lua: &Lua, c: [u8; 3]) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set(1, c[0])?;
    t.set(2, c[1])?;
    t.set(3, c[2])?;
    Ok(t)
}

/// Pads and group buttons take `colour` (an MK3 palette index). A lit one keeps its
/// shade; one that was off stays off.
fn one_colour(leds: &mut Leds, colour: i64) {
    let names = deckard_mk3::leds::PAD_LEDS.iter().copied().chain(deckard_mk3::leds::BUTTON_LEDS);
    for name in names {
        let pad = name.strip_prefix("LED_PAD_").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()));
        if !pad && !name.starts_with("LED_GROUP_") {
            continue;
        }
        let Some(b) = leds.get(name) else { continue };
        if b == 0 {
            continue;
        }
        // The low two bits are the shade: 0 dim, 2 bright, 3 flash (mixed with white,
        // a second colour): bright and flash are both the hue's bright shade.
        let state = if b & 3 >= 2 { 4 } else { 2 };
        leds.set(name, deckard_mk3::leds::palette(colour, state));
    }
}

fn hold_page(button: &str) -> Option<&'static str> {
    match button {
        "MUTE" | "SOLO" | "SELECT" => Some("hold"),
        "PATTERN" => Some("pattern"),
        "SCENE" => Some("scene"),
        "FOLLOW" => Some("grid"),
        "EVENTS" => Some("events"),
        "NOTE_REPEAT" => Some("note_repeat"),
        _ => None,
    }
}

fn sync_lua_pin(lua: &Lua, shown: Option<&(String, String)>) -> mlua::Result<()> {
    let require: Function = lua.globals().get("require")?;
    let pin: Table = require.call("lib.pin")?;
    match shown {
        Some((button, back)) => {
            let t = lua.create_table()?;
            t.set("button", button.as_str())?;
            t.set("back", back.as_str())?;
            pin.set("shown", t)?;
            if let Some(pg) = hold_page(button)
                && matches!(pg, "events" | "note_repeat")
                && let Some(pt) = page_table(lua, pg)?
                && let Some(f) = pt.get::<Option<Function>>("shown")?
            {
                let _ = f.call::<()>(());
            }
        }
        None => pin.set("shown", Value::Nil)?,
    }
    Ok(())
}

/// The plug-in mappings that didn't load (Lua app data), first shown as the error.
struct MappingErrors(Vec<String>);

fn start(
    sources: &sources::Sources,
    page: String,
    theme: &str,
    look: lcd::Look,
    pinned: BTreeSet<String>,
    shown_pin: Option<(String, String)>,
    memo: Rc<RefCell<HashMap<String, String>>>,
) -> mlua::Result<Run> {
    // No file, process or OS access: the scripts only get the `deckard` API.
    let lua = Lua::new_with(StdLib::TABLE | StdLib::STRING | StdLib::UTF8 | StdLib::MATH, LuaOptions::default())?;
    let shared = Rc::new(RefCell::new(Shared {
        view: Rc::default(),
        view_id: 1,
        now: 0.0,
        redraw_until: 0.0,
        held: HashSet::new(),
        pads: [false; 16],
        actions: Vec::new(),
        page,
        leds: leds::blank(),
        pinned,
        shown_pin,
        oso: None,
        name: None,
        wifi: None,
        ssh_password: None,
        files_password: None,
        channel_name: None,
        rename: None,
        memo,
    }));
    api::install(&lua, &shared)?;
    sources::install_require(&lua, sources.clone())?;
    // themes/lcd.lua reads these. Other themes ignore them.
    lua.globals().set("LCD_PAPER", rgb_table(&lua, look.paper)?)?;
    lua.globals().set("LCD_INK", rgb_table(&lua, look.ink)?)?;
    // themes/system.lua reads this: the desktop's colours, or nil.
    if let Some(p) = system_theme::current() {
        lua.globals().set("SYSTEM", system_table(&lua, &p)?)?;
    }
    let global: Table = sources::run(&lua, sources, "global.lua")?;
    lua.set_named_registry_value("deckard.global", global)?;
    let theme = load_theme(&lua, sources, theme, 0)?;
    lua.set_app_data(screen::ThemeCache::from_theme(&theme)?);
    // The plug-in mappings; one that doesn't load is reported and left out.
    let (mappings, errors) = widget::mapping::load_all(&lua, sources);
    lua.set_app_data(widget::Mappings(std::rc::Rc::new(mappings)));
    lua.set_app_data(MappingErrors(errors));
    lua.set_named_registry_value("deckard.theme", theme)?;
    lua.set_named_registry_value("deckard.pages", lua.create_table()?)?;
    // The first page loads now, so its errors show at once.
    let first = shared.borrow().page.clone();
    page_table(&lua, &first)?;
    Ok(Run { lua, shared })
}

/// Page `name`'s table (`pages/<name>.lua`), loaded once and the one
/// `require("pages.<name>")` gives the scripts; `None` if there's no such page.
fn page_table(lua: &Lua, name: &str) -> mlua::Result<Option<Table>> {
    let pages: Table = lua.named_registry_value("deckard.pages")?;
    if let Some(t) = pages.get::<Option<Table>>(name)? {
        return Ok(Some(t));
    }
    let sources: sources::Sources = lua.app_data_ref::<sources::Sources>().map(|s| s.clone()).unwrap_or_default();
    if sources.get(&format!("pages/{name}.lua")).is_none() {
        return Ok(None);
    }
    let require: mlua::Function = lua.globals().get("require")?;
    let t: Table = require.call(format!("pages.{name}"))?;
    pages.set(name, t.clone())?;
    Ok(Some(t))
}

/// `{ play = bool, keys = { sound = n, notes = {16 pitches} } }` as a [`PadSetup`].
fn pad_setup(t: &Table) -> mlua::Result<PadSetup> {
    let play = t.get::<Option<bool>>("play")?.unwrap_or(true);
    let keys = match t.get::<Option<Table>>("keys")? {
        Some(k) => {
            let sound = k.get::<usize>("sound")?.max(1) - 1;
            let notes: Table = k.get("notes")?;
            let mut out = [128i64; 16];
            for (i, n) in out.iter_mut().enumerate() {
                *n = notes.get::<Option<i64>>(i + 1)?.map_or(128, |n| n.clamp(0, 128));
            }
            Some((sound, out))
        }
        None => None,
    };
    let chords = match t.get::<Option<Table>>("keys")?.map(|k| k.get::<Option<Table>>("chords")).transpose()?.flatten() {
        Some(c) => {
            let mut out = [[128i64; 16]; 16];
            for (i, pad) in out.iter_mut().enumerate() {
                let Some(notes) = c.get::<Option<Table>>(i + 1)? else { continue };
                for (k, n) in pad.iter_mut().enumerate() {
                    *n = notes.get::<Option<i64>>(k + 1)?.map_or(128, |n| n.clamp(0, 128));
                }
            }
            Some(out)
        }
        None => None,
    };
    Ok(PadSetup { play, resume_on: None, keys, chords })
}

#[cfg(test)]
mod audio_page_tests;
#[cfg(test)]
mod bounce_page_tests;
#[cfg(test)]
mod browse_gesture_tests;
#[cfg(test)]
mod chain_strip_tests;
#[cfg(test)]
mod chord_tests;
#[cfg(test)]
mod cpu_meter_tests;
#[cfg(test)]
mod device_tests;
#[cfg(test)]
mod duplicate_tests;
#[cfg(test)]
mod folders_page_tests;
#[cfg(test)]
mod jam_share_page_tests;
#[cfg(test)]
mod jam_tests;
#[cfg(test)]
mod launchpad_tests;
#[cfg(test)]
mod mikro_sampling_tabs_tests;
#[cfg(test)]
mod mikro_tests;
#[cfg(test)]
mod mute_mark_tests;
#[cfg(test)]
mod naming_tests;
#[cfg(test)]
mod ni_page_tests;
#[cfg(test)]
mod pad_pictures_tests;
#[cfg(test)]
mod pad_shift_tests;
#[cfg(test)]
mod pitch_rows_tests;
#[cfg(test)]
mod rename_tests;
#[cfg(test)]
mod sampling_mikro_tune_tests;
#[cfg(test)]
mod sampling_tests;
#[cfg(test)]
mod screen_pace_tests;
#[cfg(test)]
mod settings_page_tests;
#[cfg(test)]
mod solo_pulse_tests;
#[cfg(test)]
mod step_velocity_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_support;
#[cfg(test)]
mod wifi_page_tests;

#[cfg(test)]
mod sources_tests;
#[cfg(test)]
mod sources_watch_tests;
#[cfg(test)]
mod state_tests;
