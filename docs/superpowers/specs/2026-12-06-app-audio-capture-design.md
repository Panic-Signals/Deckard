# Sampling from another application's audio

## Intent

Sample whatever another desktop application is playing (a browser tab, Spotify, Apple
Music, …) straight into Sampling ▸ RECORD, on macOS, Windows and Linux, with no virtual
loopback driver to install or route.

## Goals

- A 4th RECORD **SOURCE**, **App**, beside Ext. Ster., Ext. Mono and Internal.
- An **APP** field choosing what to capture: **All apps** (everything the computer plays
  except DECKARD itself), then each running application that has audio, by name.
- Every RECORD mode that works for Ext. Ster. works for App: Detect (threshold, pre-roll),
  Sync, Loop, the idle input meter, the take list. Not Monitor: you already hear the
  app through the speakers, so MONITOR is hidden with Source App (decided by the user). Auto (which plays notes into
  an instrument) does not apply: with Source App, Auto can't start (as Auto + Ext.
  without a MIDI port can't).
- **Arm, then press play** (decided by the user): App capture can be armed before the
  chosen app makes any sound, and keeps capturing across pauses, track changes and the
  app's audio streams coming and going. The target is live, not resolved once at open.
- Available from the software (`layout/sampling.rs`) and the controller
  (`record_knobs.rs`), as SOURCE is today.

## Non-goals

- Capturing one browser tab rather than the browser; capturing several chosen apps at
  once (All apps covers "more than one").
- Older OS versions than those below; PulseAudio-only or JACK-only Linux.
- Saving the chosen app in the project (Maschine's Recorder has no such field). The
  choice lives for the session, as the other RECORD fields do.

## Anti-goals

- A Screen Recording permission prompt on macOS for audio.
- Anything that needs a driver, an extension or a helper process installed.
- DECKARD's own output feeding back into "All apps".
- Allocation or locks that can block in the capture callback beyond what the
  Ext. path already does (`try_lock` on `incoming`, the monitor buffer).

## Constraints

- **macOS 14.2+**: Core Audio process taps (`AudioHardwareCreateProcessTap` with a
  `CATapDescription` (mute behaviour: unmuted), wrapped in a private aggregate device whose IO proc delivers the
  tapped audio). The app bundle needs `NSAudioCaptureUsageDescription` in Info.plist
  (`scripts/build-macos.sh`); macOS asks the first time. On older macOS, App is listed
  but choosing it reports "App capture needs macOS 14.2 or later".
- **Windows 10 2004+ (build 19041)**: WASAPI process loopback
  (`ActivateAudioInterfaceAsync` with `AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`,
  include-process-tree for one app; for All apps, exclude DECKARD's own process tree).
  Apps are found through the audio session enumerator (sessions on the default render
  endpoint) and their process names.
- **Linux: PipeWire** (the `pipewire` crate): list output stream nodes
  (`media.class = Stream/Output/Audio`) grouped by `application.name`; capture one by
  connecting an input stream with `target.object` = the node and
  `stream.capture.sink = true`, or All apps from the default sink's monitor. An app with
  several streams (browsers) gets one capture stream per node, mixed. **All apps** is
  every `Stream/Output/Audio` node except DECKARD's own (not the sink monitor, which
  carries DECKARD's output too), mixed. **libpipewire is loaded at run time** (`dlopen`
  of `libpipewire-0.3.so.0`, hand-written FFI for the few calls needed, not the
  `pipewire` crate): DECKARD still starts without it, and no bindgen/libclang or new
  apt/package dependency is needed (my call, to keep "PipeWire isn't running" a message
  rather than a launch failure). Must work with PipeWire 0.3.48 (ubuntu-22.04, the
  release build host).
- AGENTS.md: no new fields on `App`/`Engine`; no inline tests in `main.rs`/`lib.rs`;
  `layout/sampling.rs` is near its cap (3342 / 3750), so new UI code goes in a new file
  where it is more than a few lines.
- macOS deployment target stays where it is: tap symbols are weak-linked or looked up at
  run time, so DECKARD still runs on older macOS.

## Approaches considered

1. **Native per-OS backends in a new crate, `crates/app-capture`** (chosen). Core Audio
   taps, WASAPI process loopback, PipeWire. No extra software; the recorder sees one more
   stream like `devices::InputStream`. Costs: macOS 14.2 floor, PipeWire dev headers on
   Linux builds.
2. Same, with ScreenCaptureKit on macOS: reaches macOS 13, but demands Screen Recording
   permission and drags in video capture. Rejected (anti-goal).
3. Virtual loopback drivers (BlackHole, VB-Cable, a PipeWire loopback) through the
   existing Ext. inputs: no code, but per-app routing setup — the friction this removes.
   Rejected.

Chosen by the user: 1.

## Design

### `crates/app-capture` (`deckard-app-capture`)

```rust
pub enum Target { All, App(AppId) }            // AppId: OS-specific, opaque, Clone + Eq
pub struct AppInfo { pub id: AppId, pub name: String }
pub fn apps() -> Result<Vec<AppInfo>, String>; // running apps with audio, not DECKARD
pub struct CaptureStream { /* drop = stop */ }
pub struct Format { pub rate: u32, pub channels: usize }
pub fn open(target: &Target,
            data: impl FnMut(&[f32]) + Send + 'static,   // interleaved, `channels`
            error: impl FnMut(String) + Send + 'static)
    -> Result<(CaptureStream, Format), String>;
```

- **Live target.** `open` succeeds for an app that isn't sounding yet (or has paused):
  the stream delivers silence until the app's audio appears, then its audio, and follows
  it as it comes and goes. Per backend: Linux listens to the PipeWire registry and
  attaches/detaches nodes of that `application.name` mid-capture (and, for All apps,
  every non-DECKARD node); macOS watches the process-object list
  (`kAudioHardwarePropertyProcessObjectList`) and rebuilds the tap when the app's audio
  process appears or changes; Windows process loopback by PID already works before the
  first sound, and the backend re-resolves the PID if the app restarts. Silence is
  emitted at a steady rate while nothing arrives (WASAPI loopback sends no packets in
  silence), so Detect's pre-roll and Sync's timing keep counting.
- An `AppId` can name an app that is not running: the target is matched by name (bundle
  ID / exe stem / `application.name`), so a quit-and-relaunch still captures.
- `apps()` returns running apps with audio plus apps seen with audio earlier this
  session (recently seen, so an app paused long enough to drop its stream stays
  choosable).

- `AppId`: macOS the bundle ID; Windows the exe stem; Linux the `application.name`
  (each may match several processes or nodes, captured together). Names: bundle display name / exe file stem /
  `application.name`, de-duplicated by name (several Chrome helper PIDs are one entry,
  captured together).
- Output is f32 interleaved at the capture's own rate; stereo when the OS gives it
  (mono duplicated to both sides by the recorder, as Ext. does).
- Each backend lives in its own module (`macos.rs`, `windows.rs`, `linux.rs`), plus
  `unsupported.rs` returning an error elsewhere. Platform deps are target-gated in
  Cargo.toml (`objc2`/`objc2-core-audio`/`core-foundation` or raw FFI on macOS;
  `windows` crate features on Windows; `pipewire` on Linux).
- Pure, testable logic (de-duplicating names, excluding DECKARD's PID, mixing several
  PipeWire nodes, channel layout) is separated from the FFI and unit-tested in
  `src/<topic>_tests.rs` files.

### The recorder

- `recorder::SOURCES` gains `"App"` (index 3). `RecorderView` gains `app: Option<String>`
  (the chosen app's name; `None` = All apps) and `apps: Vec<String>` (the list to show,
  refreshed by the recorder when the RECORD tab opens and when the APP field is turned,
  at most once a second — listing is cheap but not free). `RecParam::App` sets it.
- `Recorder::open_input` becomes a match on source: Ext. (as today) or App, which goes to
  a new `fn open_app(&mut self, with) -> Result<u32, String>` in a new file
  `apps/viewer/src/recorder_app.rs` (`impl Recorder`). Its callback does what the Ext.
  callback does — peaks, push into `incoming` under `try_lock` while recording (no
  Monitor) —
  with the gain of 1 (no Maschine input channel, so no input-level fader). The stream is
  kept in `Recorder` as a new enum `InputStream { Device(..), App(..) }` field type
  replacing `stream: Option<devices::InputStream>` (a field of `Recorder`, not of `App`).
- The meter key (`MeterKey`) includes the app choice so the idle meter reopens on change.
- `can_start`: false for mode Auto with Source App.
- Start never fails because the app is silent or paused (live target); RECORD's info
  bar shows "Waiting for <name>…" while the app has no audio stream, as Detect waits.

### UI

- MONITOR is hidden (software and controller) and treated as off with Source App.
- Software (`layout/sampling.rs`) and controller (`record_knobs.rs`): with Source App,
  the field after SOURCE is **APP** (All apps, then names), where Ext. shows INPUT and
  Internal shows its master/group choice. Building the field goes in a small helper in
  `recorder_app.rs` (or `record_knobs.rs`) so `sampling.rs` gets only a call.
- Errors show in RECORD's existing error line (`view.error`).

### Docs and packaging

- `scripts/build-macos.sh`: add `NSAudioCaptureUsageDescription` ("DECKARD records
  audio other applications play when you sample from an app.").
- No new CI/package dependencies (libpipewire is loaded at run time).
- DEVELOPMENT.md: the crate in the workspace table; PipeWire needed at run time for App
  on Linux.
- `docs/recording-software.md`: a short DECKARD-only section on Source App.

## Testing

- Unit tests in the crate for the pure logic above.
- Recorder tests (`apps/viewer/src/tests/` or a `recorder_app_tests.rs`): Source App
  cycles through SOURCE; Auto can't start with App; the APP field lists "All apps" first;
  MONITOR hidden with App; a fed stream (as `fake_tap` does for Internal) runs
  Detect/Sync through to a take, including a gap of silence before the app's audio.
- Crate tests for the live-target bookkeeping (nodes appearing/disappearing for a name,
  silence fill while nothing arrives) against a fake backend.
- Manual, per OS: sample Spotify / a browser / (macOS) Apple Music in Detect and Sync;
  arm first, then press play; pause and resume mid-take; All apps doesn't include
  DECKARD's own output; permission prompt on first macOS use.

## Left to the builder

- Exact Rust crates/bindings per backend (objc2 bindings vs. hand FFI for Core Audio
  taps; `windows` vs. `wasapi` crate) — pick what keeps the dependency tree small.
- Whether an app's list entry comes from audio sessions or process names on Windows,
  as long as Spotify, Chrome/Edge/Firefox and the Store's apps appear by their names.
- The order of names after All apps (alphabetical is fine).
