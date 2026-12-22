# Maschine+ Image, Step 1: Boots and Plays — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A USB stick image, built in CI, that boots a Maschine+ straight into DECKARD running windowless on the unit's panel, screens and audio, playing projects and content from the SD card and the unit's own NI content.

**Architecture:** The same `deckard` binary gains `--appliance`: no window, the app's existing headless frame (`App::background`) driven by its own loop. `crates/mk3` gains a usbfs link to the panel (the unit has no hidraw) and a framebuffer screen output. A script under `scripts/maschine-plus/` takes NI's pinned developer image, adds the Linux build, a systemd service, a read-only mount of the unit's `ni` partition, and the lockdown, and writes `deckard-<v>-maschine-plus.wic.bz2` + `.wic.bmap`.

**Tech Stack:** Rust (eframe/egui, nusb 0.2, hidapi, cpal/alsa), bash, systemd, losetup/mount, bmaptool, GitHub Actions (`ubuntu-22.04`, glibc 2.35).

**Spec:** `docs/superpowers/specs/2026-12-16-maschine-plus-image-design.md` (delivery step 1). Later steps (working alone, updates, file server, VST2) get their own plans.

## Global Constraints

- Panel: USB `17cc:1820`, HID interface **5**, interrupt IN **0x84**, interrupt OUT **0x03**; reports as `deckard_mk3::Decoder` reads them (input `0x01`, pads `0x02`; LEDs `0x80`/`0x81`). On open send output report `0xF4` = `F4 01 40 02` then zeros to 33 bytes (standalone mode).
- Screens: framebuffers named (in `/sys/class/graphics/fb*/name`) `ni_mh1071_dsp_l` / `ni_mh1071_dsp_r` (dual, 480×272 each) or `ni_mh1071_displ` (single, 960×272). Pixels XRGB8888, `0x00RRGGBB`, little-endian in memory (bytes B, G, R, 0).
- Audio: the built-in card is ALSA id `Plus`; buffer 128 frames. **USB class-compliant audio and MIDI interfaces work out of the box** (the unit's kernel has `snd-usb-audio`, `snd-usbmidi-lib` and the ALSA sequencer, checked 2026-12-16): at start the appliance uses a connected external USB audio interface for output and input, and the built-in `Plus` otherwise; a device the user saved in settings wins. USB MIDI devices reach DECKARD through midir/ALSA sequencer like on the desktop. (DECKARD opens at 48 kHz today and has no rate setting: step 1 stays at 48 kHz, which the card supports.)
- Build target: x86-64 baseline, no `target-cpu`; glibc ≤ 2.35 (build on `ubuntu-22.04`).
- Never write the unit's eMMC: `/dev/mmcblk1p6` (label `ni`) is mounted `ro,noload,nofail,nodev,nosuid` at `/ni`; nothing else on `mmcblk1` is touched.
- Leave `ni-system-tools-watchdog` enabled. Don't run `ni-factory-reset`, `ni-boot-selector`, `ni-barebox-editenv`.
- AGENTS.md: tests in their own `*_tests.rs` files, never inline in `main.rs` or a `lib.rs`; `main.rs` (16142/16250 lines) gets only the `--appliance` branch; no raised limits in `scripts/file-size-limits.txt`.
- Run single tests with `mise exec -- cargo test --offline -p <crate> <filter>` (no full workspace runs per task).
- Public docs never mention reverse-engineering tools.

## Review Focus

0. **An interface unplugged while running, or plugged in after start** — step 1 doesn't switch on the fly: unplugged, the engine's existing fallback must keep DECKARD running (record what happens in Task 6); plugged in later, it's used from the next start. Choosing and switching from the unit's Settings is step 2.

1. **No SD card, or a card without NI folders** — DECKARD still starts on the panel with an empty library; nothing panics. (Task 5 test `content_folders_tolerates_missing_dirs`.)
2. **Settings already present on a later boot** — appliance defaults are written only when `settings.txt` doesn't exist, never over the user's changes. (Task 5 test `defaults_are_only_seeded_once`.)
3. **The unit's `ni` partition missing or unmountable** — the stick still boots and DECKARD runs. (Task 7 check `ni.mount has nofail`.)
4. **Power-off (SIGTERM) mid-session** — the session is kept and devices shut down before exit. (Task 5 test `the_loop_stops_on_the_stop_flag`.)
5. **The framebuffer driver loaded in single layout** — both halves land in the right place. (Task 3 test `single_layout_offsets_the_right_half`.)

---

### Task 1: Pick an ALSA card by its id, and list cards with their ids

`hw:Plus`'s display name is not known in advance; the id `Plus` is stable. The appliance (Task 5) also needs each card's id to tell the built-in card from an external interface.

**Files:**
- Modify: `crates/engine/src/devices.rs:252` (the Linux `open`'s card match)
- Create: `crates/engine/src/tests/devices_names.rs` (declare it in `crates/engine/src/tests/mod.rs`)

**Interfaces:**
- Produces: `pub(crate) fn card_matches(wanted: &str, name: &str, id: &str) -> bool` in `devices.rs`, outside `mod linux` so it compiles and tests on every OS. Settings may then say `output_device = Plus`.
- Produces: `pub fn card_ids(dir: Dir) -> Vec<(String /* name */, String /* id */, usize /* channels */)>` beside the existing name/channel listing (line ~241); empty off Linux. Cards with 0 channels in `dir` are left out.

- [ ] **Step 1: Write the failing test**

```rust
use crate::devices::card_matches;
#[test]
fn a_card_is_found_by_name_or_id() {
    assert!(card_matches("Maschine Plus, USB Audio", "Maschine Plus, USB Audio", "Plus"));
    assert!(card_matches("Plus", "Maschine Plus, USB Audio", "Plus"));
    assert!(!card_matches("plus", "Maschine Plus, USB Audio", "Plus"));
    assert!(!card_matches("Other", "Maschine Plus, USB Audio", "Plus"));
}
```

- [ ] **Step 2: Run it, expect a compile failure** — `mise exec -- cargo test --offline -p deckard-engine a_card_is_found_by_name_or_id`
- [ ] **Step 3: Implement `card_matches` (exact match on name or id) and use it in the Linux `open`'s `find`**
- [ ] **Step 4: Run it, expect PASS**
- [ ] **Step 5: Commit** — `git commit -m "engine: pick an ALSA card by its id too"`

---

### Task 2: Reach the panel through usbfs when there's no hidraw

**Files:**
- Create: `crates/mk3/src/usb_hid.rs`, `crates/mk3/src/usb_hid_tests.rs` (declared from `usb_hid.rs` with `#[cfg(test)] #[path = "usb_hid_tests.rs"] mod tests;`)
- Modify: `crates/mk3/src/lib.rs` (`pub mod usb_hid;`, `Device` holds a link enum, `open` falls back)

**Interfaces:**
- Produces in `usb_hid.rs`:
  - `pub const HID_INTERFACE: u8 = 5; pub const EP_IN: u8 = 0x84; pub const EP_OUT: u8 = 0x03;`
  - `pub fn standalone_report() -> [u8; 33]`
  - `pub struct SetupPacket { pub request_type: u8, pub request: u8, pub value: u16, pub index: u16 }`
  - `pub fn get_feature_setup(id: u8) -> SetupPacket` (0xA1, GET_REPORT 0x01, value `0x0300 | id`, index 5) and `pub fn set_feature_setup(id: u8) -> SetupPacket` (0x21, SET_REPORT 0x09, value `0x0300 | id`, index 5)
  - `pub struct UsbHid` with `pub fn open(product: u16) -> Result<UsbHid, String>`, `pub fn read(&mut self, timeout_ms: i32, buf: &mut [u8]) -> Result<usize, String>` (0 on timeout), `pub fn write(&self, report: &[u8]) -> Result<(), String>`, `pub fn get_feature(&self, id: u8) -> Result<Vec<u8>, String>`, `pub fn set_feature(&self, report: &[u8]) -> Result<(), String>`
- Produces in `lib.rs`: `Device`'s public methods unchanged (`open`, `model`, `poll`, `write`, `write_leds`, `read_feature`, `write_feature`, the setters). `Mk3Io` needs no change.

- [ ] **Step 1: Write the failing tests**

```rust
use super::*;
#[test]
fn the_standalone_command_is_f4_01_40_02_padded() {
    let r = standalone_report();
    assert_eq!(&r[..4], &[0xF4, 0x01, 0x40, 0x02]);
    assert!(r[4..].iter().all(|&b| b == 0));
}
#[test]
fn feature_reports_are_hid_class_requests_on_interface_5() {
    let g = get_feature_setup(0xd0);
    assert_eq!((g.request_type, g.request, g.value, g.index), (0xA1, 0x01, 0x03d0, 5));
    let s = set_feature_setup(0xf8);
    assert_eq!((s.request_type, s.request, s.value, s.index), (0x21, 0x09, 0x03f8, 5));
}
```

- [ ] **Step 2: Run, expect FAIL** — `mise exec -- cargo test --offline -p deckard-mk3 usb_hid`
- [ ] **Step 3: Implement the constants and setup functions; then `UsbHid` over nusb**: find `17cc:product` with `nusb::list_devices()`, `detach_and_claim_interface(HID_INTERFACE)` (the unit's kernel HID driver may hold it), interrupt endpoints `EP_IN`/`EP_OUT`, control transfers built from the setup packets. `read` keeps one IN transfer queued and waits up to `timeout_ms`.
- [ ] **Step 4: In `lib.rs`, make `Device` hold `enum Link { Hid(hidapi::HidDevice), Usb(usb_hid::UsbHid) }`** and route each method through it. `Device::open()`: hidapi first, as now; if no model is found **and** `cfg(target_os = "linux")`, try `UsbHid::open(p)` for each model's product; on success with product `0x1820`, write `standalone_report()`.
- [ ] **Step 5: Run the mk3 tests, expect PASS** — `mise exec -- cargo test --offline -p deckard-mk3`
- [ ] **Step 6: Commit** — `git commit -m "mk3: reach the Maschine+ panel through usbfs when there's no hidraw"`

---

### Task 3: Draw the screens to the unit's framebuffers

**Files:**
- Create: `crates/mk3/src/framebuffer.rs`, `crates/mk3/src/framebuffer_tests.rs`
- Create: `apps/viewer/src/mk3_fb.rs` (the framebuffer display loop), declared in `main.rs` beside `mod mk3_io;`
- Modify: `apps/viewer/src/mk3_io.rs` (`run_displays`: on Linux, if `Framebuffers::open()` succeeds, hand over to `mk3_fb::run(fb, shared, wake)` and return)

**Interfaces:**
- Produces in `framebuffer.rs`:
  - `pub enum Layout { Dual { left: PathBuf, right: PathBuf }, Single(PathBuf) }`
  - `pub fn find_layout(fbs: &[(PathBuf /* /dev/fbN */, String /* sysfs name */)]) -> Option<Layout>`
  - `pub fn xrgb([r, g, b, _]: [u8; 4]) -> [u8; 4]` → `[b, g, r, 0]`
  - `pub fn offset(layout: &Layout, display: usize, x: usize, y: usize) -> (usize /* which file: 0 or 1 */, usize /* byte offset */)`; stride 480×4 for dual, 960×4 for single
  - `pub struct Framebuffers` with `pub fn open() -> Result<Framebuffers, String>` (reads `/sys/class/graphics/fb*/name`) and `pub fn show(&mut self, display: usize, half: &[[u8; 4]]) -> Result<(), String>` (a 480×272 RGBA half; writes only rows that changed since the last call, with `pwrite`)
- Consumes: `Shared`'s screen frame and condvar exactly as `run_displays` does (read it; copy its wait-for-new-frame and `ScreenFrame` rasterizing, not its RGB565 conversion).

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn dual_layout_is_found_by_driver_names() {
    let fbs = vec![("/dev/fb0".into(), "ni_mh1071_dsp_l".into()), ("/dev/fb1".into(), "ni_mh1071_dsp_r".into())];
    assert!(matches!(find_layout(&fbs), Some(Layout::Dual { .. })));
}
#[test]
fn single_layout_offsets_the_right_half() {
    let l = find_layout(&[("/dev/fb0".into(), "ni_mh1071_displ".into())]).unwrap();
    assert_eq!(offset(&l, 1, 0, 0), (0, 480 * 4));
    assert_eq!(offset(&l, 1, 2, 3), (0, (3 * 960 + 480 + 2) * 4));
}
#[test]
fn dual_layout_writes_each_display_to_its_own_file() {
    let fbs = vec![("/dev/fb0".into(), "ni_mh1071_dsp_l".into()), ("/dev/fb1".into(), "ni_mh1071_dsp_r".into())];
    let l = find_layout(&fbs).unwrap();
    assert_eq!(offset(&l, 1, 2, 3), (1, (3 * 480 + 2) * 4));
}
#[test]
fn other_framebuffers_are_ignored() {
    assert!(find_layout(&[("/dev/fb0".into(), "inteldrmfb".into())]).is_none());
}
#[test]
fn pixels_are_little_endian_xrgb() {
    assert_eq!(xrgb([0x11, 0x22, 0x33, 0xff]), [0x33, 0x22, 0x11, 0x00]);
}
```

- [ ] **Step 2: Run, expect FAIL** — `mise exec -- cargo test --offline -p deckard-mk3 framebuffer`
- [ ] **Step 3: Implement `framebuffer.rs`** (`#[cfg(test)] #[path = "framebuffer_tests.rs"] mod tests;`)
- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Implement `mk3_fb::run` and the branch at the top of `run_displays`**; the hidden bottom two rows need nothing (the pages already keep text above them).
- [ ] **Step 6: Build the viewer** — `mise exec -- cargo build -p deckard` — expect success
- [ ] **Step 7: Commit** — `git commit -m "mk3: draw the screens to the Maschine+ framebuffers"`

---

### Task 4: Let the environment add VST3 folders

**Files:**
- Modify: `crates/plugins/src/module.rs:91` (`default_search_paths`)
- Create: `crates/plugins/src/module_paths_tests.rs` (declared from `module.rs`)

**Interfaces:**
- Produces: `pub fn with_env_paths(mut base: Vec<PathBuf>, env: Option<&std::ffi::OsStr>) -> Vec<PathBuf>` (appends each entry of a `:`-separated list, skipping empty ones and ones already present); `default_search_paths()` applies it to `DECKARD_VST3_PATH`. VST2 already honours `VST_PATH`.

- [ ] **Step 1: Write the failing test**

```rust
#[test]
fn env_folders_are_added_after_the_defaults() {
    let base = vec![PathBuf::from("/usr/lib/vst3")];
    let got = with_env_paths(base, Some(OsStr::new("/ni/plugins/vst::/usr/lib/vst3:/sd/VST")));
    assert_eq!(got, vec![PathBuf::from("/usr/lib/vst3"), PathBuf::from("/ni/plugins/vst"), PathBuf::from("/sd/VST")]);
}
```

- [ ] **Step 2: Run, expect FAIL** — `mise exec -- cargo test --offline -p deckard-plugins env_folders`
- [ ] **Step 3: Implement**
- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Commit** — `git commit -m "plugins: add VST3 folders from DECKARD_VST3_PATH"`

---

### Task 5: The windowless appliance mode

**Files:**
- Create: `apps/viewer/src/appliance.rs`, `apps/viewer/src/appliance_tests.rs`
- Modify: `apps/viewer/src/main.rs` — `mod appliance;` with the other `mod`s, and after the early exits (~line 430): `if args.iter().any(|a| a == "--appliance") { return appliance::run(); }` (match `main`'s return type). Nothing else in `main.rs`.
- Modify: `apps/viewer/Cargo.toml` — `[target.'cfg(unix)'.dependencies] libc = "0.2"` (already in the lockfile via `deckard-plugins`)

**Interfaces:**
- Consumes: `App` (`Default`), `App::boot_to_end()`, `App::background(&mut self, ctx: &egui::Context)`, `App::on_exit`'s shutdown work (call the same methods it calls: `end_session`, `mk3.shut_down()` and the other controllers' shutdowns — move them into `fn shut_down_all(&mut self)` in `appliance.rs`'s `impl App` only if `on_exit` can call it with a one-line change; otherwise call them directly), `App.user_dir_override: Option<PathBuf>`, `settings::Settings` fields `output_device`, `buffer_frames`, `library_folders`, `menu::settings_dir()`.
- Produces:
  - `pub struct ApplianceEnv { pub settings_dir: PathBuf, pub user_dir: PathBuf, pub content_roots: Vec<PathBuf> }` and `pub fn from_env() -> ApplianceEnv` — `DECKARD_SETTINGS` (as `menu::settings_dir`), `DECKARD_USER_DIR` (default `/run/media/mmcblk0p1/Native Instruments/Maschine 3`), `DECKARD_CONTENT` (`:`-separated; default `/run/media/mmcblk0p1/Native Instruments:/ni/content/Native Instruments`)
  - `pub fn content_folders(roots: &[PathBuf]) -> Vec<PathBuf>` — every directory directly under each root, except `Maschine 3`, `Maschine 2`, `Maschine Resources`, `NTKDaemon`, `VST`, `User Content`, `Downloads`; sorted; missing roots skipped
  - `pub fn choose_card(cards: &[(String, String, usize)], saved: Option<&str>) -> Option<String>` — the saved device if connected (by name or id, `card_matches`); else the first card whose id isn't `Plus` (an external interface); else `Plus`'s name; `None` with no cards. Used for output and input alike, applied to the in-memory settings at start (not saved), so a choice saved later in settings wins.
  - `pub fn seed_settings(dir: &Path, folders: &[PathBuf]) -> std::io::Result<bool>` — if `dir/settings.txt` doesn't exist, writes one with `buffer_frames = 128` and a `library_folder = <path>` line per folder (the keys `settings.rs` reads); returns whether it wrote
  - `pub fn run() -> std::process::ExitCode` (or `main`'s error type) — seeds, builds `App { user_dir_override: Some(env.user_dir), ..Default::default() }` plus whatever `main`'s literal sets that isn't a desktop/window option (scripts, model `"M3"`), `boot_to_end()`, then loops `while step(&mut app, &ctx, &stop) {}` and shuts down
  - `fn step(app: &mut App, ctx: &egui::Context, stop: &AtomicBool) -> bool` — `ctx.run(egui::RawInput::default(), |ctx| app.background(ctx))`, sleeps to a 16 ms frame, returns `!stop.load(..)`
  - SIGTERM and SIGINT set `stop` (`libc::signal` with an `extern "C"` handler storing to a static `AtomicBool`)

- [ ] **Step 1: Write the failing tests** (`appliance_tests.rs`, using `tempfile`)

```rust
#[test]
fn content_folders_skip_maschines_own_and_system_folders() {
    let sd = tempfile::tempdir().unwrap();
    for d in ["24K Drums", "Maschine 3", "Maschine Resources", "NTKDaemon", "VST", "User Content", "Molten Veil"] {
        std::fs::create_dir(sd.path().join(d)).unwrap();
    }
    std::fs::write(sd.path().join("nipkg.db"), b"").unwrap();
    let got = content_folders(&[sd.path().to_path_buf()]);
    assert_eq!(got, vec![sd.path().join("24K Drums"), sd.path().join("Molten Veil")]);
}
#[test]
fn content_folders_tolerates_missing_dirs() {
    assert!(content_folders(&[PathBuf::from("/nonexistent/Native Instruments")]).is_empty());
}
#[test]
fn defaults_are_only_seeded_once() {
    let dir = tempfile::tempdir().unwrap();
    assert!(seed_settings(dir.path(), &[PathBuf::from("/sd/24K Drums")]).unwrap());
    let text = std::fs::read_to_string(dir.path().join("settings.txt")).unwrap();
    assert!(text.contains("buffer_frames = 128") && text.contains("/sd/24K Drums") && !text.contains("output_device"));
    std::fs::write(dir.path().join("settings.txt"), "buffer_frames = 256\n").unwrap();
    assert!(!seed_settings(dir.path(), &[]).unwrap());
    assert_eq!(std::fs::read_to_string(dir.path().join("settings.txt")).unwrap(), "buffer_frames = 256\n");
}
#[test]
fn seeded_settings_load_as_the_appliance_wants() {
    let dir = tempfile::tempdir().unwrap();
    seed_settings(dir.path(), &[PathBuf::from("/sd/24K Drums")]).unwrap();
    let s = crate::settings::Settings::parse(&std::fs::read_to_string(dir.path().join("settings.txt")).unwrap());
    assert_eq!((s.output_device.as_deref(), s.buffer_frames), (None, 128));
    assert_eq!(s.library_folders.len(), 1);
}
fn cards() -> Vec<(String, String, usize)> {
    vec![("Maschine Plus, USB Audio".into(), "Plus".into(), 4), ("UltraLite-mk5, USB Audio".into(), "UltraLitemk5".into(), 22)]
}
#[test]
fn an_external_interface_is_preferred_to_the_built_in_card() {
    assert_eq!(choose_card(&cards(), None).as_deref(), Some("UltraLite-mk5, USB Audio"));
}
#[test]
fn the_built_in_card_is_used_alone() {
    assert_eq!(choose_card(&cards()[..1], None).as_deref(), Some("Maschine Plus, USB Audio"));
}
#[test]
fn a_saved_device_wins_when_connected_and_is_skipped_when_not() {
    assert_eq!(choose_card(&cards(), Some("Plus")).as_deref(), Some("Maschine Plus, USB Audio"));
    assert_eq!(choose_card(&cards(), Some("Gone")).as_deref(), Some("UltraLite-mk5, USB Audio"));
    assert_eq!(choose_card(&[], None), None);
}
#[test]
fn the_loop_stops_on_the_stop_flag() {
    let mut app = App::default();
    let ctx = egui::Context::default();
    let stop = AtomicBool::new(true);
    assert!(!step(&mut app, &ctx, &stop));
}
```

- [ ] **Step 2: Run, expect FAIL** — `mise exec -- cargo test --offline -p deckard appliance`
- [ ] **Step 3: Implement `appliance.rs`** (`#[cfg(test)] #[path = "appliance_tests.rs"] mod tests;` — or declare `appliance_tests` from `main.rs` beside the other `*_tests` declarations, whichever the file-size check allows; `main.rs` has 108 lines of headroom)
- [ ] **Step 4: Run, expect PASS**
- [ ] **Step 5: Run it windowless on the Mac with an MK3 or nothing** — `DECKARD_SETTINGS=$(mktemp -d) mise exec -- cargo run -p deckard -- --appliance`; expect it to start without a window, drive an MK3 if one is plugged in, and exit cleanly on Ctrl-C
- [ ] **Step 6: `mise run lint`, expect PASS** (file sizes, formatting)
- [ ] **Step 7: Commit** — `git commit -m "viewer: run windowless with --appliance"`

---

### Task 6: Try it on the unit before there's an image

The stock system can hand the screens to the framebuffer driver (`ni-mh1071-display on`), so the Linux build runs on the user's unit as it is. This task is the hardware check for Tasks 1–5.

**Files:**
- Create: `scripts/maschine-plus/try-on-unit.sh`

**Interfaces:**
- `scripts/maschine-plus/try-on-unit.sh <path-to-linux-deckard> [host]` (host default `maschine-plus.local`). Uses plain `ssh`/`scp` as root (the user's own credentials; the script never stores a password).

- [ ] **Step 1: Write the script**: copy the binary to `/ni/deckard-dev/deckard` (NI: programs go to `/ni`); on the unit: `systemctl stop maschine` (this starts the watchdog stand-in), `ni-mh1071-display on`, run `DECKARD_SETTINGS=/ni/deckard-dev/settings DECKARD_VST3_PATH=/usr/lib/vst VST_PATH=/usr/lib/vst /ni/deckard-dev/deckard --appliance` in the foreground; on exit or Ctrl-C (trap): `ni-mh1071-display off`, `systemctl start maschine`. `shellcheck` clean.
- [ ] **Step 2: Build Linux x86-64 in the release environment** — on a Linux x86-64 machine or in `docker run --platform linux/amd64 ubuntu:22.04` with mise: `mise run release:linux`; take `target/release/deckard`
- [ ] **Step 3: Check its libraries exist on the unit** — `objdump -p target/release/deckard | grep NEEDED`; each must exist under `/lib` or `/usr/lib` on the unit (`ls` over ssh). A missing one is fixed now (static or feature change), not in the image.
- [ ] **Step 4: Run on the unit** — `scripts/maschine-plus/try-on-unit.sh target/release/deckard`. Expect, and record in the PR:
  - both screens show DECKARD's pages; pads light; buttons, knobs, the 4-D encoder and the Smart Strip move the pages
  - pads sound through the main outputs with no audible delay; `chrt -p $(pidof deckard)` threads show SCHED_FIFO for audio
  - the browser lists the SD card's expansions and the unit's factory libraries; a project from `Native Instruments/Maschine 3/Projects` opens and plays
  - whether Kontakt / Massive load (record the result; unavailable is acceptable)
  - with the user's MOTU (class-compliant) plugged into the unit's USB port before start: `cat /proc/asound/cards` lists it; DECKARD plays through it and records from its inputs; a USB MIDI keyboard plays the focused sound; a bus-powered interface that browns out is noted for the owners' doc (use a powered hub)
  - Ctrl-C returns the unit to stock Maschine
- [ ] **Step 5: Fix what the run found** in the owning task's files, with a test where the fault is testable, and re-run Step 4
- [ ] **Step 6: Commit** — `git commit -m "maschine-plus: try a Linux build on a unit's stock system"`

---

### Task 7: Build the stick image

**Files:**
- Create: `scripts/maschine-plus/base-image.env` (`BASE_URL`, `BASE_SHA256` of NI's `ni-maschine-plus-developer-congatec-sda-MAS_STA_BOARD_v1-2.4.0.wic.bz2`; compute the hash once and pin it)
- Create: `scripts/maschine-plus/build-image.sh`, `scripts/maschine-plus/check-image.sh`
- Create: `scripts/maschine-plus/rootfs/` (copied over the image's root):
  - `etc/systemd/system/deckard.service`
  - `etc/systemd/system/ni.mount`
  - `etc/systemd/system/deckard-ssh-keys.path`, `deckard-ssh-keys.service`, `usr/lib/deckard/ssh-keys.sh`
  - `etc/tmpfiles.d/deckard.conf` (`d /data/deckard 0750 deckard deckard`)
  - `etc/hostname` (`deckard-plus`)
  - `usr/share/doc/deckard/NOTICE` (the base system is NI's Maschine+ developer image 2.4.0; its licences are in `/usr/share/common-licenses/`; DECKARD's licence)
- Modify: `mise.toml` — task `release:plus` running `scripts/maschine-plus/build-image.sh`
- Modify: `DEVELOPMENT.md` — a short "Maschine+ image" section (what the script does, how to run it, how to try on a unit)

**Interfaces:**
- `scripts/maschine-plus/build-image.sh <path-to-linux-deckard> [version]` → `dist/deckard-<version>-maschine-plus.wic.bz2` and `.wic.bmap`. Linux with root (loop devices); on macOS it re-runs itself in `docker run --privileged --platform linux/amd64 ubuntu:22.04`.
- `scripts/maschine-plus/check-image.sh <image.wic>` exits non-zero with a message per failed check.
- `deckard.service`: `User=deckard`, `SupplementaryGroups=audio video disk`, `Environment=DECKARD_SETTINGS=/data/deckard/settings`, `DECKARD_VST3_PATH=/ni/plugins/vst:/run/media/mmcblk0p1/Native Instruments/VST`, `VST_PATH=` the same, `ExecStart=/usr/lib/deckard/deckard --appliance`, `LimitRTPRIO=95`, `LimitMEMLOCK=infinity`, `Restart=on-failure`, `Conflicts=ni-maschine-plus-demo.service ni-mh1071-console.service`, `After=ni.mount sound.target`, `WantedBy=multi-user.target`.
- `ni.mount`: `What=/dev/disk/by-label/ni`, `Where=/ni`, `Type=ext4`, `Options=ro,noload,nodev,nosuid,nofail`, `WantedBy=local-fs.target`.
- SSH (my call, recorded for the user): off by default; `deckard-ssh-keys.path` watches `/run/media/mmcblk0p1/DECKARD/authorized_keys`; when present, `ssh-keys.sh` installs it as root's `authorized_keys`, sets `PasswordAuthentication no` in a `sshd_config.d` drop-in, and starts `sshd.socket`. Key-only, and only for someone with the card. Step 2's Settings ▸ SSH replaces it.

- [ ] **Step 1: Write `check-image.sh`** — loop-mounts the image's root partition (find it with `sfdisk -J`/`lsblk` by label; inspect NI's image once and pin the partition label in `base-image.env`) and checks:
  - `/usr/lib/deckard/deckard` exists and is executable
  - `multi-user.target.wants/deckard.service` exists; `ni-maschine-plus-demo.service`, `ni-mh1071-console.service` and `sshd.socket` are not enabled
  - root's password field in `/etc/shadow` starts with `!` or `*`
  - `ni.mount` has `nofail` and `ro` and `noload`
  - `ni-system-tools-watchdog` is still enabled
  - user `deckard` exists, in groups `audio`, `video`, `disk`
  - `/etc/hostname` is `deckard-plus`
- [ ] **Step 2: Run it on NI's unmodified image, expect it to FAIL** on every DECKARD check (and pass the watchdog check)
- [ ] **Step 3: Write `build-image.sh`**: download to a cache, verify `BASE_SHA256`, `bunzip2`, `losetup -P`, mount root, `install` the binary and `rootfs/`, `useradd --root` the `deckard` user, `systemctl --root` enable/disable/mask, `passwd --root -l root`, unmount, `check-image.sh`, `bzip2 -9`, `bmaptool create`. `set -euo pipefail`, cleanup trap for mounts and loop devices, `shellcheck` clean.
- [ ] **Step 4: Build and check** — `mise run release:plus target/release/deckard` → `check-image.sh` passes; the `.wic.bz2` is under 2 GiB
- [ ] **Step 5: Boot it on the unit** (user, with the stick): DECKARD comes up on the panel with no computer; the Task 6 checklist holds; `ssh root@deckard-plus.local` is refused; with `DECKARD/authorized_keys` on the card, key login works; unplugging the stick boots stock Maschine
- [ ] **Step 6: `mise run lint`, expect PASS**
- [ ] **Step 7: Commit** — `git commit -m "maschine-plus: build a bootable DECKARD stick image"`

---

### Task 8: Build the image in the release workflow

**Files:**
- Modify: `.github/workflows/release.yml` — a `maschine-plus` job on `ubuntu-22.04`

**Interfaces:**
- Same triggers and `VERSION` as `build`. Steps: checkout, `jdx/mise-action@v2`, `rust-cache`, `sudo apt-get install -y pkg-config libasound2-dev bmap-tools`, `mise run release:linux "$VERSION"`, `sudo -E mise run release:plus target/release/deckard "$VERSION"`, `upload-artifact@v4` of `dist/*.wic.bz2` and `dist/*.wic.bmap`, and on a release event `gh release upload "$TAG" … --clobber` as `build` does. Cache the downloaded base image (`actions/cache`, key = `BASE_SHA256`).

- [ ] **Step 1: Add the job**
- [ ] **Step 2: `mise run lint` (actionlint), expect PASS**
- [ ] **Step 3: Run it** — `gh workflow run release.yml -f version=<test version>` on the branch; expect both files as artifacts and `check-image.sh` passing in the log
- [ ] **Step 4: Commit** — `git commit -m "release: build the Maschine+ stick image"`

---

### Task 9: Tell owners how to use it

**Files:**
- Create: `docs/maschine-plus.md` — for owners: what it is, unlocking Advanced (Settings ▸ System ▸ Advanced ▸ Unlock, per NI), writing the stick with balenaEtcher, first boot, where projects and content come from, plug-ins, SSH by key file, going back to stock by unplugging, the warranty caution NI gives, and that NI's base system is redistributed with its licences
- Modify: `README.md` — one line under the controllers pointing to it

- [ ] **Step 1: Write both** (follow the public-docs rule; no screenshots of the MK3 dev panel)
- [ ] **Step 2: Commit** — `git commit -m "docs: DECKARD on the Maschine+"`
