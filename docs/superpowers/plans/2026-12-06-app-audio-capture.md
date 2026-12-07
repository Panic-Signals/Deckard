# Sampling from another application's audio — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A 4th Sampling ▸ RECORD source, **App**, that records what another application (or All apps but DECKARD) plays, on macOS, Windows and Linux.

**Architecture:** A new crate `crates/app-capture` (`deckard-app-capture`) lists apps with audio and opens a live-target capture stream that calls back with interleaved f32, one backend module per OS over shared pure logic (app book, silence pump, node mixer). The recorder gets an `open_app` beside `open_input` in a new file `apps/viewer/src/recorder_app.rs`, feeding the same `incoming`/`peaks` the Ext. path feeds, so Detect/Sync/Loop and the meter work unchanged.

**Tech Stack:** Rust 2024; macOS Core Audio process taps via `objc2`/`objc2-foundation` + symbols resolved with `dlsym`; Windows WASAPI process loopback (`wasapi` crate or `windows` crate — builder's pick); Linux PipeWire via `libloading` (`dlopen` of `libpipewire-0.3.so.0`) and hand-written FFI.

**Spec:** `docs/superpowers/specs/2026-12-06-app-audio-capture-design.md`

## Global Constraints

- macOS: process taps need **macOS 14.2+**; the app's deployment target stays **12.0** (`scripts/build-macos.sh`), so tap symbols and `CATapDescription` are looked up at run time. Below 14.2, opening App fails with exactly `App capture needs macOS 14.2 or later`.
- macOS Info.plist gains `NSAudioCaptureUsageDescription` = `DECKARD records audio other applications play when you sample from an app.`
- Windows: process loopback, **Windows 10 2004 (build 19041)+**; older: `App capture needs Windows 10 version 2004 or later`.
- Linux: PipeWire **loaded at run time** (`libpipewire-0.3.so.0`), works with **PipeWire 0.3.48**; no new build or package dependency, no bindgen. Without it: `PipeWire isn't running`.
- Tap mute behaviour on macOS: **unmuted**. Never change another app's volume or routing.
- "All apps" never contains DECKARD's own output (on Linux: every `Stream/Output/Audio` node except DECKARD's, not the sink monitor).
- Live target: `open` succeeds for a silent/absent app; silence is emitted at a steady rate while nothing arrives.
- MONITOR is hidden and treated as off with Source App. Auto can't start with Source App.
- AGENTS.md: no new fields on `App`/`Engine`; tests in their own files (`src/<topic>_tests.rs` or `src/tests/`); `layout/sampling.rs` gets only short calls (it is 3342/3750 lines); don't raise `scripts/file-size-limits.txt`. Run tasks via `mise run build|test|lint` (single-crate runs: `mise exec -- cargo test -p <crate> [filter]`, so the pinned Rust is used), plus `mise run check-platforms` for Linux/Windows type-checks from macOS.
- Copy: SOURCE names `["Ext. Ster.", "Ext. Mono", "Internal", "App"]`; the field is `APP`; its first entry `All apps`; info bar while the app has no stream: `Waiting for <name>...` (three dots, as the existing info strings).

## Review Focus

1. **The app quits or pauses mid-take** — the take keeps going with silence and ends normally; no error line. (Task 1 pump test, Task 2 recorder test.)
2. **Permission denied / OS too old / PipeWire missing** — the error shows once in RECORD's error line; the idle meter does not retry every frame. (Task 2: failing opener sets `view.error` once with `meter_key` kept.)
3. **Mono or >2-channel capture formats** — mono duplicated to L and R; more than 2 channels takes the first two. (Task 2 callback test.)
4. **Turning APP while the idle meter runs** — the meter reopens on the new app (meter key includes the app). (Task 2 test.)
5. **Monitor left on from an Ext. source, then switching to App** — nothing is monitored. (Task 2 test: the App callback never writes the monitor buffer; Task 3 test: MONITOR not shown.)

---

## File structure

- `crates/app-capture/Cargo.toml`, `src/lib.rs` — public API, `cfg`-dispatch to a backend.
- `crates/app-capture/src/book.rs` — `AppBook`: merges live app sightings, de-dupes by name, remembers recently seen apps, excludes DECKARD.
- `crates/app-capture/src/pump.rs` — `Pump`: forwards audio to the callback, fills silence when nothing arrives.
- `crates/app-capture/src/mixer.rs` — `Mixer`: sums several sources' interleaved blocks (Linux nodes) into one stream.
- `crates/app-capture/src/{macos,windows,linux,unsupported}.rs` — backends; Linux also `linux/pod.rs` (SPA format pod bytes) and `linux/ffi.rs`.
- `crates/app-capture/src/{book,pump,mixer}_tests.rs`, `src/linux/pod_tests.rs`.
- `apps/viewer/src/recorder_app.rs` — `impl Recorder` for App: open, callback, app list refresh, APP field data.
- `apps/viewer/src/recorder_app_tests.rs`.
- Modified: `Cargo.toml` (members), `apps/viewer/Cargo.toml`, `apps/viewer/src/recorder.rs`, `apps/viewer/src/layout/sampling.rs`, `apps/viewer/src/record_knobs.rs`, `apps/viewer/src/main.rs` (two `mod` lines only), `scripts/build-macos.sh`, `DEVELOPMENT.md`, `docs/recording-software.md`.

---

### Task 1: The crate, its API and the shared logic

**Files:**
- Create: `crates/app-capture/Cargo.toml`, `src/lib.rs`, `src/book.rs`, `src/pump.rs`, `src/mixer.rs`, `src/unsupported.rs`, `src/book_tests.rs`, `src/pump_tests.rs`, `src/mixer_tests.rs`
- Modify: `Cargo.toml` (add `"crates/app-capture"` to `members`; add `[profile.dev.package.deckard-app-capture] opt-level = 2`, as audio-thread code)

**Interfaces:**
- Produces (`deckard_app_capture`):
  ```rust
  #[derive(Clone, Debug, PartialEq, Eq, Hash)]
  pub struct AppId(pub String);           // bundle ID / exe stem / application.name
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub enum Target { All, App(AppId) }
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub struct AppInfo { pub id: AppId, pub name: String }
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub struct Format { pub rate: u32, pub channels: usize }
  pub struct CaptureStream { /* backend guard; Drop stops capture */ }
  pub fn apps() -> Result<Vec<AppInfo>, String>;
  pub fn open<D, E>(target: &Target, data: D, error: E) -> Result<(CaptureStream, Format), String>
  where D: FnMut(&[f32]) + Send + 'static, E: FnMut(String) + Send + 'static;
  pub const ALL_APPS: &str = "All apps";
  ```
- Produces (crate-internal, for backends): `book::AppBook`, `pump::Pump`, `mixer::Mixer` below.

- [ ] **Step 1: Write the failing tests**

`book_tests.rs`:
```rust
#[test] fn same_name_from_several_processes_is_one_entry() {
    let mut b = AppBook::new(4242);
    b.saw(&[(100, AppId("com.google.Chrome".into()), "Google Chrome".into()),
            (101, AppId("com.google.Chrome".into()), "Google Chrome".into())], t(0));
    assert_eq!(b.list(t(0)), vec![AppInfo { id: AppId("com.google.Chrome".into()), name: "Google Chrome".into() }]);
}
#[test] fn deckard_itself_is_never_listed() {
    let mut b = AppBook::new(4242);
    b.saw(&[(4242, AppId("deckard".into()), "DECKARD".into())], t(0));
    assert!(b.list(t(0)).is_empty());
}
#[test] fn an_app_seen_earlier_stays_listed_after_its_stream_goes() {
    let mut b = AppBook::new(1);
    b.saw(&[(7, AppId("spotify".into()), "Spotify".into())], t(0));
    b.saw(&[], t(600));
    assert_eq!(b.list(t(600)).len(), 1);
}
#[test] fn sorted_by_name_case_insensitively() { /* "spotify","Firefox","apple music" → Apple Music, Firefox, Spotify */ }
```
(`t(s)` = a fixed `Instant` + `s` seconds. "Recently seen" = for the rest of the session; no expiry.)

`pump_tests.rs`:
```rust
#[test] fn audio_passes_through() {           // push 256 stereo frames → callback got exactly those samples
}
#[test] fn silence_fills_a_gap_at_the_stream_rate() {
    // rate 48_000, channels 2; push nothing; tick(start + 100 ms) → callback got 4_800 frames of 0.0
}
#[test] fn no_silence_while_audio_keeps_coming() {
    // push 480 frames at t, tick(t + 5 ms) → no extra silence (gap threshold 20 ms)
}
#[test] fn a_gap_after_audio_fills_only_the_missing_time() {
    // push 4_800 frames at t0 (100 ms worth); tick(t0 + 300 ms) → 9_600 silent frames, not 14_400
}
```

`mixer_tests.rs`:
```rust
#[test] fn two_sources_are_summed() {   // src a [0.25;4], b [0.5;4], 2 ch → out [0.75;4]
}
#[test] fn a_source_that_stops_does_not_stall_the_others() {
    // a pushes 3 blocks, b pushes 1 then is removed → all 3 of a's blocks come out
}
#[test] fn output_waits_for_all_live_sources_up_to_the_latency_limit() {
    // a pushes 1 block, b nothing; flush(before 20 ms) → nothing; flush(after 20 ms) → a's block alone
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `mise exec -- cargo test -p deckard-app-capture`
Expected: FAIL to compile (types not defined).

- [ ] **Step 3: Implement**

- `AppBook::new(own_pid: u32)`, `saw(&mut self, live: &[(u32 /*pid*/, AppId, String /*name*/)], now: Instant)`, `list(&self, now: Instant) -> Vec<AppInfo>`, `is_live(&self, id: &AppId) -> bool`. Excludes `own_pid` and any id whose pid set contains `own_pid`.
- `Pump::new(format: Format, sink: Box<dyn FnMut(&[f32]) + Send>, start: Instant)`, `push(&mut self, data: &[f32], now: Instant)`, `tick(&mut self, now: Instant)`. Tracks frames delivered vs. frames due since `start`; `tick` emits silence for the shortfall only when no push for ≥ 20 ms. Preallocate a silence buffer (no allocation per tick).
- `Mixer::new(channels: usize)`, `add(&mut self, key: u32)`, `remove(&mut self, key: u32)`, `push(&mut self, key: u32, data: &[f32], now: Instant)`, `flush(&mut self, now: Instant, out: &mut dyn FnMut(&[f32]))`. Emits the frames every live source has; after 20 ms emits what's there with missing sources as silence.
- `lib.rs`: the public types; `#[cfg(target_os = "macos")] mod macos; …windows; …linux;` else `mod unsupported;` and `use backend::{apps_impl, open_impl}`. Until Tasks 4–6, all three OS modules re-export `unsupported`'s functions, which return `Err("App capture isn't available on this system".into())`.
- `Cargo.toml`: `name = "deckard-app-capture"`, edition 2024, no deps yet.

- [ ] **Step 4: Run the tests**

Run: `mise exec -- cargo test -p deckard-app-capture`
Expected: PASS (10 tests).

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/app-capture
git commit -m "app-capture: the crate's API, app book, silence pump and mixer"
```

---

### Task 2: The recorder's App source

**Files:**
- Create: `apps/viewer/src/recorder_app.rs`, `apps/viewer/src/recorder_app_tests.rs`
- Modify: `apps/viewer/Cargo.toml` (dep `deckard-app-capture = { path = "../../crates/app-capture" }`), `apps/viewer/src/main.rs` (only `mod recorder_app;` and `#[cfg(test)] mod recorder_app_tests;` beside `mod recorder;`), `apps/viewer/src/recorder.rs`, `apps/viewer/src/layout/sampling.rs:3096-3165` (`RecorderView` fields, `RecParam::App`, `set`)

**Interfaces:**
- Consumes: Task 1's `apps`, `open`, `Target`, `AppId`, `AppInfo`, `Format`, `CaptureStream`, `ALL_APPS`.
- Produces:
  - `recorder::SOURCES: [&str; 4] = ["Ext. Ster.", "Ext. Mono", "Internal", "App"]`; `pub const SOURCE_APP: usize = 3;`
  - `RecorderView.app: Option<deckard_app_capture::AppId>` (`None` = All apps), `RecorderView.apps: Vec<deckard_app_capture::AppInfo>`; `RecParam::App` with value `-1` = All apps, `k ≥ 0` = `apps[k]`. `RecParam::Source` clamps to `0..=3`.
  - In `recorder_app.rs` (`impl Recorder`):
    - `pub fn refresh_apps(&mut self)` — fills `view.apps` from `deckard_app_capture::apps()`, at most once a second (keep the `Instant` in a new `Recorder` field `apps_at: Option<Instant>`); on error leaves the list empty and sets `view.error`.
    - `pub fn app_choices(&self) -> (Vec<String>, usize, Vec<i64>)` — labels (`All apps` first, then `view.apps` names; plus the chosen app's id if it's not in the list), the selected index, and the `RecParam::App` values.
    - `pub(crate) fn open_app(&mut self, with: &StartWith) -> Result<u32, String>` — opens the stream via an opener (below), stores it, returns its rate.
    - `pub(crate) fn app_sink(&self, channels: usize) -> impl FnMut(&[f32]) + Send + 'static` — the callback: peaks; pushes `[l, r]` into `incoming` under `try_lock` while `recording`; mono → `[s, s]`; >2 channels → first two; never touches the monitor.
    - `pub(crate) fn waiting_for(&self) -> Option<String>` — `Some("Waiting for <name>...")` when Source is App, a specific app is chosen and it is not live (`AppInfo` not in the latest `apps()` result).
- In `recorder.rs`: the `stream` field becomes `stream: Option<Input>` with `pub(crate) enum Input { Device(deckard_engine::devices::InputStream), App(deckard_app_capture::CaptureStream) }`. `open_input` starts with `if self.view.source == SOURCE_APP { return self.open_app(with); }`. `MeterKey` gains the app choice (`Option<AppId>`) as its last element. `can_start` is false for mode 3 with Source App. `channels` in `Run` is 2 for App. `info()` returns `waiting_for()` while Waiting, if it is `Some`. `monitor` for App: `open_app` ignores `view.monitor`.
- Test seam: `#[cfg(test)] pub(crate) fn with_app_opener(&mut self, f: fn(&Target) -> Result<Format, String>)` — replaces the call to `deckard_app_capture::open` in tests (field `app_opener: Option<fn(...)>`, `#[cfg(test)]`-only); the fake returns a format and no stream is stored.

- [ ] **Step 1: Write the failing tests** (`recorder_app_tests.rs`)

```rust
#[test] fn source_cycles_through_app() { let mut r = Recorder::new(); r.view.set(RecParam::Source, 3); assert_eq!(r.view.source, 3); r.view.set(RecParam::Source, 9); assert_eq!(r.view.source, 3); assert_eq!(SOURCES[3], "App"); }
#[test] fn auto_cannot_start_with_app() { /* Mode 3, Source 3, midi_to Some("x") → !can_start() */ }
#[test] fn all_apps_is_first_and_minus_one() {
    // view.apps = [Spotify]; app_choices() == (["All apps","Spotify"], 0, [-1, 0])
    // set(RecParam::App, 0) → view.app == Some(AppId("spotify")); app_choices().1 == 1
}
#[test] fn a_chosen_app_that_left_the_list_stays_choosable() { /* app = Some("spotify"), apps = [] → labels contain "spotify" and it is selected */ }
#[test] fn mono_goes_to_both_sides_and_extra_channels_are_dropped() {
    // recording = true; sink(1)(&[0.5, -0.25]) → incoming == [[0.5,0.5],[-0.25,-0.25]]
    // sink(4)(&[0.1,0.2,0.3,0.4]) → [[0.1,0.2]]
}
#[test] fn app_audio_never_reaches_the_monitor() { /* view.monitor = true, Source App; feed sink; output monitor buffer untouched (open_app with with.output = None and assert no monitor captured — the sink has no monitor capture) */ }
#[test] fn a_failing_open_reports_once_and_the_meter_does_not_retry() {
    // opener returns Err("App capture needs macOS 14.2 or later"); meter(true, with) twice;
    // view.error == Some(that); opener called once (count in a static AtomicUsize)
}
#[test] fn turning_app_reopens_the_meter() { /* meter(true) with app None, then set App → meter(true) again → opener called twice with Target::All then Target::App(..) */ }
#[test] fn detect_off_records_silence_then_audio_into_a_take() {
    // Source App, mode Detect, threshold OFF; start (fake opener, rate 44_100);
    // feed sink 4_410 zero frames then 4_410 frames of 0.5; stop → Finished take of 8_820 frames at 44_100 Hz
}
#[test] fn waiting_text_names_the_app_until_it_is_live() { /* app = Some(spotify), apps without it, status Waiting → info == "Waiting for spotify..." */ }
```
Copy the `StartWith` construction from `recorder.rs`'s own tests (`output: None, device: None, routing: &[], inputs: Default::default(), …`).

- [ ] **Step 2: Run them to see them fail**

Run: `mise exec -- cargo test -p deckard recorder_app`
Expected: FAIL to compile.

- [ ] **Step 3: Implement** as the Interfaces block says. Keep `recorder.rs` changes to: `SOURCES`/`SOURCE_APP`, the `Input` enum and field type, the one-line `open_input` branch, `MeterKey`, `can_start`, `channels`, `info()`'s waiting text, and `close_with` (unchanged: `self.stream = None` drops either kind).

- [ ] **Step 4: Run the tests**

Run: `mise exec -- cargo test -p deckard recorder` then `mise run test`
Expected: PASS, including the existing recorder and `tests/controller_pages.rs` tests.

- [ ] **Step 5: Commit**

```bash
git add apps/viewer crates/app-capture Cargo.lock
git commit -m "Sampling: App as a RECORD source"
```

---

### Task 3: The APP field on screen and on the controller; MONITOR hidden

**Files:**
- Modify: `apps/viewer/src/layout/sampling.rs:2870-2900` (one new match arm) and `:2957` (`external` excludes App), `apps/viewer/src/record_knobs.rs:127-162`
- Test: `apps/viewer/src/recorder_app_tests.rs` (or `apps/viewer/src/tests/controller_pages.rs` beside the existing SOURCE test at line ~821)

**Interfaces:**
- Consumes: `Recorder::app_choices`, `Recorder::refresh_apps`, `RecParam::App`, `SOURCE_APP`.

- [ ] **Step 1: Write the failing tests** (controller pages, as the existing SOURCE test does)

```rust
#[test] fn app_source_shows_an_app_field_and_no_monitor() {
    // state.recorder.view.source = 3; view.apps = [Spotify]
    // the INPUT page's knobs: "SOURCE" = "App", next "APP" = "All apps"; no knob titled "MONITOR"
}
#[test] fn turning_app_picks_the_next_app() { /* turn APP one step → view.app == Some(AppId("spotify")) */ }
```

- [ ] **Step 2: Run to see them fail**

Run: `mise exec -- cargo test -p deckard app_source_shows`
Expected: FAIL.

- [ ] **Step 3: Implement**
- `record_knobs.rs`: arm `3 => { let (labels, at, values) = rec_app_choices; input.push(choice("App", "APP", &labels, at, Apply::Param(RecParam::App, Some(values)))); }` before `_ if auto`; the MONITOR toggle only when `rec.source < 2`. (Pass the choices in from the caller the way `io` is passed, since `record_knobs` gets the view, not the `Recorder`.)
- `layout/sampling.rs`: arm `3 => fields.push(crate::recorder_app::app_field(app, set))`, with `pub fn app_field(...) -> Field` in `recorder_app.rs`; `external` = `rec.source < 2`.
- Call `refresh_apps()` where the RECORD tab's meter is driven (`main.rs:9415` area is the existing `recorder.meter(` call — put the call inside `Recorder::meter` instead, when `on && source == SOURCE_APP`, so `main.rs` is untouched).

- [ ] **Step 4: Run tests**

Run: `mise run test`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git commit -am "Sampling: the APP field, and no MONITOR for App"
```

---

### Task 4: macOS backend (Core Audio process taps)

**Files:**
- Create: `crates/app-capture/src/macos.rs` (split into `macos/{tap,list}.rs` if it passes ~500 lines)
- Modify: `crates/app-capture/Cargo.toml` (`[target.'cfg(target_os = "macos")'.dependencies] objc2 = "0.6"`, `objc2-foundation = "0.3"`, `libc`), `scripts/build-macos.sh` (Info.plist key from Global Constraints, beside `NSMicrophoneUsageDescription`)

**Interfaces:**
- Produces: `apps_impl()` and `open_impl()` for macOS behind `lib.rs`'s `apps`/`open`.

- [ ] **Step 1: Write the failing test** (`#[cfg(target_os = "macos")]`, in `src/macos_tests.rs`)

```rust
#[test] fn the_running_os_version_decides_availability() {
    // is_supported(14, 2) && is_supported(15, 0) && !is_supported(14, 1) && !is_supported(13, 9)
}
#[test] fn listing_apps_does_not_fail() { assert!(apps().is_ok()); } // needs no permission
```

- [ ] **Step 2: Run to see it fail** — `mise exec -- cargo test -p deckard-app-capture` → FAIL.

- [ ] **Step 3: Implement**
- Availability: `NSProcessInfo.operatingSystemVersion` ≥ 14.2, and `dlsym(RTLD_DEFAULT, "AudioHardwareCreateProcessTap")`/`"AudioHardwareDestroyProcessTap"` non-null, and `NSClassFromString("CATapDescription")` non-nil; else `Err("App capture needs macOS 14.2 or later")`.
- Listing: `kAudioHardwarePropertyProcessObjectList`; per object `kAudioProcessPropertyPID`, `kAudioProcessPropertyBundleID`, `kAudioProcessPropertyIsRunningOutput`; name from `NSRunningApplication(processIdentifier:).localizedName`, falling back to the bundle ID. Helper processes (`com.google.Chrome.helper…`) map to their parent app's bundle ID by taking the `NSRunningApplication` of the responsible parent, or by trimming a `.helper` suffix — builder's pick, as long as Chrome shows once as "Google Chrome". Feed an `AppBook` held in a `static Mutex`.
- Tap: `CATapDescription` `initStereoMixdownOfProcesses:` (the app's process objects) or `initStereoGlobalTapButExcludeProcesses:` (DECKARD's process object, if it has one) for All apps; `muteBehavior = CATapUnmuted`; `privateTap = true`. Create the tap, then a private aggregate device (`kAudioAggregateDeviceIsPrivateKey`, `kAudioAggregateDeviceTapListKey` with the tap UUID, `kAudioAggregateDeviceTapAutoStartKey`), install an IO proc that pushes into a `Pump`; a 10 ms timer thread calls `Pump::tick`. Format from the tap's `kAudioTapPropertyFormat`.
- Live target: an `AudioObjectAddPropertyListenerBlock` on `kAudioHardwarePropertyProcessObjectList` signals a worker thread, which rebuilds the tap/aggregate when the target's set of process objects changes (also when DECKARD's own process object first appears, for All apps). The `Pump` survives rebuilds, so silence fills the gap. No rebuild work in the listener itself.
- Errors from `AudioHardwareCreateProcessTap` caused by denied permission come back as `Err("DECKARD isn't allowed to record other apps' audio (System Settings > Privacy & Security > Screen & System Audio Recording)")`.
- `CaptureStream` drop: stop the IO proc, destroy the aggregate and the tap, stop the worker and timer threads.

- [ ] **Step 4: Run tests and check by hand**

Run: `mise exec -- cargo test -p deckard-app-capture`, then `mise run build`.
By hand (the built app, not `cargo run`, so the Info.plist key applies — `scripts/build-macos.sh`): Source App ▸ Spotify, arm Detect, press play in Spotify → it records; pause and resume mid-take; All apps while DECKARD plays a pattern → DECKARD's pattern is not in the take; the permission prompt appears the first time.

- [ ] **Step 5: Commit**

```bash
git commit -am "app-capture: macOS process taps"
```

---

### Task 5: Windows backend (WASAPI process loopback)

**Files:**
- Create: `crates/app-capture/src/windows.rs`, `src/windows_tests.rs`
- Modify: `crates/app-capture/Cargo.toml` (`[target.'cfg(windows)'.dependencies]` — `wasapi` or `windows` with the needed `Win32_Media_Audio`, `Win32_System_Com`, `Win32_System_Threading`, `Win32_System_ProcessStatus` features)

**Interfaces:**
- Produces: `apps_impl()` and `open_impl()` for Windows.

- [ ] **Step 1: Write the failing tests** (`#[cfg(windows)]`)

```rust
#[test] fn exe_stems_name_apps() { assert_eq!(app_id_of(r"C:\Program Files\Spotify\Spotify.exe"), AppId("spotify".into())); }
#[test] fn build_19041_is_the_floor() { assert!(is_supported(19041) && !is_supported(19040)); }
```

- [ ] **Step 2: Run to see them fail** — `mise run check-platforms` (type-check) and, on a Windows machine, `mise exec -- cargo test -p deckard-app-capture`.

- [ ] **Step 3: Implement**
- Availability: `RtlGetVersion` build ≥ 19041, else the Global Constraints message.
- Listing: `IMMDeviceEnumerator` → default render endpoint → `IAudioSessionManager2::GetSessionEnumerator`; each session's `GetProcessId` (skip 0 = system sounds, skip DECKARD's PID); process image path via `QueryFullProcessImageNameW`; id = lowercase exe stem; name = the file description from version info if cheap, else the exe stem as on disk. Feed an `AppBook`.
- Capture: `ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, …)` with `AUDIOCLIENT_ACTIVATION_PARAMS { ActivationType: PROCESS_LOOPBACK, ProcessLoopbackParams { TargetProcessId, ProcessLoopbackMode } }`: one app → `INCLUDE_TARGET_PROCESS_TREE` for each live root PID of that exe (one client per PID, summed through `Mixer` when there are several); All apps → `EXCLUDE_TARGET_PROCESS_TREE` with DECKARD's own PID. Format: request 48 000 Hz, 2 ch, f32 (`AUDCLNT_STREAMFLAGS_LOOPBACK | AUTOCONVERTPCM`). A capture thread (MTA, `AvSetMmThreadCharacteristicsW("Pro Audio")`) waits on the event, drains packets into `Pump::push`, and calls `Pump::tick` every 10 ms (loopback sends no packets during silence).
- Live target: every 500 ms the capture thread re-lists processes for the target exe; new PIDs get a client, gone PIDs are dropped.

- [ ] **Step 4: Run tests and check by hand** on Windows 10 2004+/11: Spotify, Edge, a Store app; arm then play; All apps excludes DECKARD.

- [ ] **Step 5: Commit**

```bash
git commit -am "app-capture: Windows process loopback"
```

---

### Task 6: Linux backend (PipeWire, loaded at run time)

**Files:**
- Create: `crates/app-capture/src/linux/{mod.rs,ffi.rs,pod.rs}`, `src/linux/pod_tests.rs`, `src/linux/props_tests.rs`
- Modify: `crates/app-capture/Cargo.toml` (`[target.'cfg(target_os = "linux")'.dependencies] libloading = "0.8"`)

**Interfaces:**
- Produces: `apps_impl()` and `open_impl()` for Linux.
- Internal: `pod::audio_format_f32(rate: u32, channels: u32) -> Vec<u8>` (an `SPA_TYPE_OBJECT_Format` / `SPA_PARAM_EnumFormat` object: media type audio, subtype raw, format F32LE (`SPA_AUDIO_FORMAT_F32_LE` = 0x11B), rate, channels); `fn node_app(props: &[(String, String)], deckard_pid: u32) -> Option<(u32 /*node id*/, AppId, String)>` keeping `media.class == "Stream/Output/Audio"` and dropping nodes whose `application.process.id` is DECKARD's.

- [ ] **Step 1: Write the failing tests**

```rust
// pod_tests.rs
#[test] fn the_format_pod_matches_pipewire_s_layout() {
    // compare audio_format_f32(48_000, 2) to the bytes `spa_pod_builder` produces for the same
    // object (dump them once with a 10-line C program against libpipewire 0.3.48 headers and paste
    // the hex here as the expected value)
}
// props_tests.rs
#[test] fn output_streams_are_apps_and_deckard_is_not() {
    // ("media.class","Stream/Output/Audio"),("application.name","Firefox"),("application.process.id","77") → Some((id, AppId("Firefox"), "Firefox"))
    // same with process id == deckard_pid → None; ("media.class","Audio/Sink") → None
}
```

- [ ] **Step 2: Run to see them fail** — `mise run check-platforms`, and `mise exec -- cargo test -p deckard-app-capture` on Linux.

- [ ] **Step 3: Implement**
- `ffi.rs`: `libloading` of `libpipewire-0.3.so.0` (fail → `PipeWire isn't running`); symbols `pw_init`, `pw_thread_loop_{new,start,stop,lock,unlock,destroy,get_loop}`, `pw_context_{new,connect,destroy}`, `pw_core_disconnect`, `pw_properties_{new,set}`, `pw_stream_{new,connect,disconnect,destroy,add_listener,dequeue_buffer,queue_buffer}`. The registry (`pw_core_get_registry`, `pw_registry_add_listener`) is an inline interface call in the headers: call it through the `spa_interface` method table (`struct spa_interface { type, version, cb: { funcs, data } }`, `pw_core_methods.get_registry`, `pw_registry_methods.add_listener`) with the `PW_VERSION_*` values from 0.3.48.
- Listing: a short-lived thread loop with a registry listener collects `global` events for nodes, runs `node_app`, does a `pw_core_sync` round-trip, then returns; feeds an `AppBook`.
- Capture: one long-lived thread loop. A registry listener tracks nodes matching the target (`application.name` == id; All apps: every node `node_app` keeps). Each matching node gets a capture `pw_stream` with props `target.object` = node serial/id, `stream.capture.sink` not set, `node.passive`, `media.category = Capture`, connected with `audio_format_f32(48_000, 2)` and `PW_STREAM_FLAG_AUTOCONNECT | MAP_BUFFERS | RT_PROCESS`; `process` pushes into a `Mixer` keyed by node id. `global_remove` drops that node's stream and `Mixer::remove`s it. Mixer output goes to a `Pump`, ticked every 10 ms from a loop timer.
- DECKARD's own PID is `std::process::id()`.

- [ ] **Step 4: Run tests and check by hand** on a PipeWire distro (Ubuntu 22.04+, Fedora): Firefox and Chrome (pause long enough for the node to go, then play), Spotify; All apps excludes DECKARD; on a system without libpipewire, DECKARD starts and APP shows the error.

- [ ] **Step 5: Commit**

```bash
git commit -am "app-capture: PipeWire, loaded at run time"
```

---

### Task 7: Docs and the full check

**Files:**
- Modify: `DEVELOPMENT.md` (workspace table row: `crates/app-capture` | `deckard-app-capture` | Other applications' audio for Sampling ▸ RECORD's App source; a line that App on Linux needs PipeWire at run time), `docs/recording-software.md` (a short "DECKARD: Source App" section: what it captures, OS floors, MONITOR hidden, Auto not available, arm-then-play)

- [ ] **Step 1:** Write both docs changes.
- [ ] **Step 2:** Run `mise run lint`, `mise run test`, `mise run check-platforms`. Expected: all pass, no file over its size limit.
- [ ] **Step 3: Commit**

```bash
git commit -am "Docs: Sampling from another application"
```
