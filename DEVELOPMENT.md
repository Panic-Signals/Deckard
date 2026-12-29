# Developing DECKARD

The technical side of DECKARD: building it, how the workspace is laid out, the
command-line tools, and how the main parts work. For what DECKARD is and how to use it,
see [README.md](README.md).

## Building and running

The workspace targets the latest stable Rust (pinned in `mise.toml`: 1.99.1, edition
2024) and current crate versions (egui/eframe 0.36, mlua 0.12, cpal 0.18). With
[mise](https://mise.jdx.dev), `mise install` sets up the pinned Rust and tools, and then
the stem separation model.

```sh
mise run build
./target/debug/deckard ["path/to/project.mxprj"]   # or drop a file on the window
```

A debug build is slow at audio work. To build with optimizations and run the result in
one step, on any system:

```sh
mise run release:run
```

The build and the other tasks (tests, releases, lint) are defined in `mise.toml`, with
usage at its top. Use `mise run` rather than calling `cargo` directly: `cargo` comes from
mise's pinned Rust, so it isn't on `PATH` in a plain shell.

- **Linux:** needs `pkg-config` and the ALSA headers (`libasound2-dev`).
- **Windows:** needs the Visual Studio Build Tools (C++). `mise install` installs them
  with winget if they're missing (several GB, with an administrator prompt) and then
  does a debug build (`scripts/setup-windows.ps1`).
- **MK3:** with one connected, DECKARD drives it directly. Quit Maschine and NI's
  hardware agents (NIHardwareAgent, NIHostIntegrationAgent) first.


### ASIO (Windows)

WASAPI's shared mode can't go below the system's audio period, so low latency on Windows
takes ASIO. There are two ways to have it, and a build uses one:

- **Native (no SDK, the default).** The `asio-native` feature of `deckard` (and
  `deckard-engine`) is on by default, so a plain `cargo build -p deckard` on x86_64 Windows
  plays through ASIO using [transit's](https://github.com/transit-audio/transit) backend,
  vendored in `crates/transit-audio-asio`. It needs nothing besides the Visual Studio Build
  Tools: no SDK, no libclang. `--no-default-features` leaves ASIO out. How it's kept up to
  date is in `crates/transit-audio-asio/NOTICE.md`.
- **The real SDK.** The `asio` feature goes through `cpal` and Steinberg's SDK. When it's on,
  it is used and the native backend isn't. The rest of this section is about that one.

```powershell
$env:CPAL_ASIO_DIR = "C:\path\to\ASIOSDK"            # Steinberg's ASIO SDK, unpacked
$env:LIBCLANG_PATH = "C:\path\to\llvm\bin"           # the folder with libclang.dll
cargo build --release -p deckard --features asio
```

`cargo run --release -p deckard-engine --example asio-probe --features asio-native -- "<driver>" 256 10`
(or `--features asio`) opens a driver as the app does and prints its block cadence, latency
and faults over 10 seconds, to compare the two.

- **What it needs:** [Steinberg's ASIO SDK](https://www.steinberg.net/asiosdk) and
  libclang (LLVM's `clang+llvm-*-x86_64-pc-windows-msvc` release; only `bin\libclang.dll`
  and `lib\clang\*\include` are used), besides the Visual Studio Build Tools. Without
  `CPAL_ASIO_DIR`, `asio-sys`'s build script downloads the SDK into the temp folder by
  itself, so set it.
- **Don't commit or package the SDK.** It may be distributed only under Steinberg's
  licence agreement, or under the GPL v3; see its `LICENSE.txt`. DECKARD's packages leave
  the feature off until that's settled.
- **Using it:** Preferences ▸ Audio ▸ Driver, then ASIO driver. The buffer size and rate
  are the driver's: DECKARD asks for its buffer size and takes what it's given.
  `cargo run -p deckard-engine --features asio --example audio-info -- --asio` prints what
  each driver reports.
- **Falling back:** if ASIO can't be opened, WASAPI plays and the status line and
  Preferences say why. A driver that crashes the process can't be caught: remove the
  `audio_driver = asio` line from `settings.txt` to start without it.
- **How it works:** `crates/engine/src/devices.rs`.
  - cpal lists ASIO drivers by loading each in turn, including ones that aren't the one
    wanted, so the list is kept and read again only when asked (Rescan, or the driver
    asking to be reopened).
  - Output and input streams share the loaded driver. The output holds the inputs open
    from the start, as adding them later stops the driver for a moment.
  - Drivers' I32, I24 and I16 are converted to and from the engine's f32 around the
    callbacks, with buffers made up front.
  - Native: `crates/engine/src/native_asio.rs` adapts transit's backend. The driver's input
    opens with its output (a driver makes both sets of buffers together) and feeds a tap
    that the recorder and live input attach to, rather than opening the driver again. A
    driver reset or stall asks the app to reopen it, as the SDK path does.

## Testing

The full `cargo test --workspace` takes about 45 minutes, mostly the `deckard-stems`
doctests. Don't run it for every change. Test the crates you touch:

```sh
cargo test --offline -p <crate> [filter]      # e.g. -p deckard-doc, -p deckard lfo
```

Run the full suite once, at the end of a branch. CI runs it on all three systems.

- **Formatting:** `cargo fmt` uses `rustfmt.toml` (140 columns). CI's lint step runs
  `cargo fmt --all --check`, together with actionlint on the workflows, shellcheck
  on the scripts and the file size check (`mise run lint`; [Where code goes](#where-code-goes)).
- **Tests that need local data:** tests that need a Maschine install or projects skip
  themselves when it isn't there.
- **Settings:** tests use a settings folder of their own, never the user's.

## The workspace

| Path | Crate | What it is |
|---|---|---|
| `apps/viewer` | `deckard` | The app: the egui UI, audio and MIDI I/O, recording, the MK3 and Launchpad wiring |
| `apps/player` | `deckard-player` | Command-line player and renderer |
| `crates/mxprj` | `mxprj` | Reader and writer for `.mxprj`, `.mxgrp`, `.mxsnd`, `.mxinst`, `.mxfx` |
| `crates/model` | `deckard-model` | Typed project model (songs, groups, sounds, patterns, scenes, sections, LFOs, routes) |
| `crates/doc` | `deckard-doc` | The open project: one shared, editable copy with undo; the DECKARD block |
| `crates/mcp` | `deckard-mcp` | The MCP server's protocol and local HTTP listener; the app supplies the tools |
| `crates/engine` | `deckard-engine` | Audio engine: Sampler, drum synths, effects, LFOs, modulation, export |
| `crates/plugins` | `deckard-plugins` | VST3 hosting, and DECKARD's own plug-ins (Replicant, Plaits, Zhora) |
| `crates/mi` | `deckard-mi` | Mutable Instruments' Plaits, vendored C++ with a small bridge |
| `crates/link` | `deckard-link` | Ableton Link, vendored C++ |
| `crates/surface` | `deckard-surface` | DECKARD's own controller layer: Lua pages for the MK3, the Launchpad script |
| `crates/lua-host` | `deckard-lua-host` | Runs Maschine's own controller scripts, when the user supplies them |
| `crates/mk3` | `deckard-mk3` | USB driver for the MK3: pads, buttons, encoders, LEDs, displays |
| `crates/nwl` | `deckard-nwl` | Draws Maschine's display widget trees, for the Maschine-scripts mode |
| `crates/library` | `deckard-library` | The browser's library: NI's index (read-only) and DECKARD's own |
| `crates/stems` | `deckard-stems` | Stem separation (Demucs v4 through demucs-rs) |
| `crates/stretch` | `deckard-stretch` | Time-stretching and pitch-shifting (Signalsmith Stretch, vendored) |
| `crates/app-capture` | `deckard-app-capture` | Other applications' audio for Sampling ▸ RECORD's App source: Core Audio process taps (macOS 14.2+), WASAPI process loopback (Windows 10 2004+), PipeWire (Linux) |

App capture on Linux needs PipeWire as the sound server. DECKARD loads its library at
run time, so it starts without it. To check a platform's capture by hand, run
`mise exec -- cargo run -p deckard-app-capture --example capture -- list` (the apps with
audio), `-- all 3` (everything but DECKARD, 3 seconds) or `-- <app id> 3`.

## Where code goes

`apps/viewer/src/main.rs` and `crates/engine/src/lib.rs` take most of the project's
edits, and two pull requests that edit the same lines conflict. So new code goes into a
file for its topic, not into those two:

- **Tests go in their own file:** `src/<topic>_tests.rs` beside the code (as
  `apps/viewer/src/chop_tests.rs` is), declared with `#[cfg(test)] mod <topic>_tests;`.
  The tests that used to be inline in the engine's `lib.rs` and the app's `main.rs` are in
  `crates/engine/src/tests/` and `apps/viewer/src/tests/`, one file per topic, with the
  fixtures they share in the folder's `mod.rs`. A new test goes in one of those topic
  files if it fits there, otherwise in a `<topic>_tests.rs` of its own.
  Never inline in `main.rs` or a crate's `lib.rs`. A crate's top-level `tests/` folder
  is for Cargo's integration tests, which can't see private items; unit tests don't go
  there.
- **A feature's code goes in that feature's file**, as its own `impl App` or
  `impl Engine` block or its own type. Add a file when none fits.
- **A feature's state goes in the feature's own struct** where it has one, not in a new
  field on `App` or `Engine`.
- **A dispatcher arm is one call** into the feature's file (`surface_act`,
  `sampling_act`, `arrange` and the like).
- **Don't move or reformat code you aren't changing.** Code is moved out of the large
  files one topic at a time, in pull requests that do nothing else.

`scripts/check-file-sizes.sh` (part of `mise run lint`, so CI runs it) enforces two
things. A `.rs` file may have at most 3,000 lines; the files that are over that today are
listed in `scripts/file-size-limits.txt` with the most lines each may have, a little over
its present length, and a pull request that moves code out of one lowers its limit. And
a file listed in `scripts/no-inline-tests.txt` must not have a line that starts with
`#[test]`; a file joins that list when its tests have been moved out. The other rules
are for whoever writes and reviews the code.

Commits that only move code are listed in `.git-blame-ignore-revs`. Run
`git config blame.ignoreRevsFile .git-blame-ignore-revs` once, and `git blame` looks
past them.

## Documentation map

- **Project format:**
  - [docs/mxprj-format.md](docs/mxprj-format.md): the file format.
  - [docs/deckard-block.md](docs/deckard-block.md): DECKARD's own data in a project
    (expression, routes, LFOs, CC routes, Pad Touch, …).
- **Engine and sound:**
  - [docs/engine-design.md](docs/engine-design.md): how the engine works.
  - [docs/sampler-dsp.md](docs/sampler-dsp.md) and
    [docs/sampler-pages.md](docs/sampler-pages.md): the Sampler.
  - `docs/synth-*.md`, `docs/fx-*.md` and
    [docs/drum-engines-own.md](docs/drum-engines-own.md): one file per drum synth and
    effect.
  - [docs/native-plugins.md](docs/native-plugins.md): DECKARD's own plug-ins and how to
    write one (Replicant is the worked example).
  - [docs/mutable-instruments.md](docs/mutable-instruments.md): Plaits.
- **Modulation and expression:**
  - [docs/modulation.md](docs/modulation.md): automation, LFOs, envelopes, the mod
    matrix, MIDI CC routes.
  - The specs in `docs/superpowers/specs/` (MPE capture, Pad Touch, expression out, the
    expression editor, LFOs, LFO envelopes).
- **Controllers:**
  - [docs/controller-api.md](docs/controller-api.md): the Lua API for DECKARD's
    controller scripts (MK3 pages, themes, MIDI devices), and its "Plug-in mappings"
    chapter: pictures on the MK3 from a plug-in's parameters.
  - `docs/superpowers/specs/2026-11-15-plugin-mappings-design.md`: the plug-in mappings
    and MK3 widgets design, with the display measurements.
  - [docs/launchpad-pro-mk3.md](docs/launchpad-pro-mk3.md): the Launchpad Pro MK3 script
    and its hardware checklist.
  - [docs/mk3-usb.md](docs/mk3-usb.md): the MK3's USB protocol.
  - [docs/virtual-mk3.md](docs/virtual-mk3.md): the on-screen panel and the browser client, and the protocol a page speaks to the app.
  - [docs/lua-mods.md](docs/lua-mods.md): mods.
- **The app:**
  - [docs/ui-layout.md](docs/ui-layout.md), [docs/mixer-layout.md](docs/mixer-layout.md)
    and [docs/sampling-layout.md](docs/sampling-layout.md): the software's layout.
  - [docs/context-menus.md](docs/context-menus.md), [docs/browser.md](docs/browser.md),
    [docs/note-repeat-arp.md](docs/note-repeat-arp.md), [docs/scales.md](docs/scales.md)
    and [docs/stems.md](docs/stems.md).
- **Recording and channels:**
  [docs/recording-software.md](docs/recording-software.md),
  [docs/recording-manual.md](docs/recording-manual.md),
  [docs/recording-notes.md](docs/recording-notes.md),
  [docs/channel-software.md](docs/channel-software.md) and
  [docs/channel-manual.md](docs/channel-manual.md).
- **Status:**
  - [docs/PARITY.md](docs/PARITY.md): what Maschine has that DECKARD lacks.
  - [docs/FEATURES.md](docs/FEATURES.md): enhancements beyond Maschine.
  - `docs/BUGS.md` and `docs/CONTROLLER-BUGS.md`: known bugs.
- **Plans:** `docs/superpowers/plans/` holds the implementation plans.

## Releases and CI

Each script builds a release version and packages it in `dist/`. The version defaults
to the crate's and is shown in About DECKARD.

| System | Command | Output |
|---|---|---|
| macOS | `scripts/build-macos.sh [version]` (`mise run release:macos`) | `DECKARD-<version>-macos-universal.zip`: a universal DECKARD.app, signed ad hoc or with `MACOS_SIGN_IDENTITY`, and notarized with `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD` |
| Linux | `scripts/build-linux.sh [version]` (`mise run release:linux`) | `deckard-<version>-linux-<arch>.tar.gz`: the binary, a .desktop entry and the MK3 udev rule (`scripts/linux/`); and a `.deb` and an `.rpm` that install them, with the icon and the `.mxprj` file type (`scripts/linux/nfpm.yaml`, built with [nfpm](https://nfpm.goreleaser.com), which mise fetches) |
| Windows | `scripts\build-windows.ps1 [-Version <version>]` (`mise run release:windows`) | `DECKARD-<version>-windows-x64.zip` and `DECKARD-<version>-windows-x64-setup.exe`, the installer (`scripts/windows/deckard.iss`, built with [Inno Setup 6](https://jrsoftware.org/isinfo.php)), signed with `WINDOWS_SIGN_CERT` / `WINDOWS_SIGN_PASSWORD` if set |

- **Stem model:** the packages carry the Demucs installer (`scripts/install-demucs.sh`
  / `.ps1`), not the model. DECKARD runs the installer the first time STEMS is used.
- **Cross-platform check:** `scripts/check-platforms.sh` (`mise run check-platforms`)
  type-checks Linux and Windows from a Mac (rustup and `brew install zig`), to catch
  breakage before CI.
- **CI:** `.github/workflows/ci.yml` builds and tests all three systems on every push
  to main and every pull request. Lint runs on Linux.
- **Patch coverage:** on pull requests, CI's Patch coverage check fails unless the tests
  run at least 70% of the lines the pull request adds or changes
  ([cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) and
  [diff-cover](https://github.com/Bachmann1234/diff_cover), on Linux). To check
  before pushing: `rustup component add llvm-tools-preview`, install both, then
  `cargo llvm-cov --workspace --cobertura --output-path coverage.xml` and
  `diff-cover coverage.xml --compare-branch=main --fail-under=70`. Tests that skip
  themselves without a Maschine install still count against you on CI.
  A pull request that only moves code between files is labelled `move-only` and isn't
  held to the 70%, since a moved line counts as a new one; a maintainer adds the label
  after checking that nothing but the code's place changed, then re-runs the Patch
  coverage job if it had already failed.
- **Release builds:** `release.yml` builds all three, and the Maschine+ drive image
  ([Maschine+ image](#maschine-image)), when a release is published,
  versioned from the release's name (else its tag; a leading `v` is dropped), and
  attaches them to the release. It can also be run by hand with a version, which keeps
  the builds as workflow artifacts.
- **Signing the macOS release:** `release.yml` signs and notarizes the app with these
  repository secrets: `MACOS_CERT_P12` (a Developer ID Application certificate and its
  key, exported as a `.p12`, as base64), `MACOS_CERT_PASSWORD` (that file's password),
  `APPLE_ID`, `APPLE_TEAM_ID` and `APPLE_APP_PASSWORD` (an app-specific password).
  Without the certificate, as in a fork, the app is signed ad hoc.
- **Pull requests:** fill in `.github/pull_request_template.md`: the type, a one-to-two
  sentence summary, how a reviewer can check it works, and the platforms it's for. In
  Claude Code, the `pull-request` skill (`.claude/skills/pull-request/`) writes it. A
  triager adds the label that sorts it into the release notes.
- **Release notes:** start from [docs/release-notes-template.md](docs/release-notes-template.md):
  New and Enhanced Features, Bug Fixes, thanks to everyone who contributed, then
  first-time contributors.

### Maschine+ image

A Maschine+ with firmware 2.4.0, unlocked (Settings ▸ System ▸ Advanced), boots from a
USB drive. `scripts/maschine-plus/` builds a drive image that starts DECKARD on the
unit's pads, screens and audio, on top of NI's Maschine+ developer image (Maschine Plus
Lab). Without the drive, the unit boots its own system as before.

1. **DECKARD for the unit:** `scripts/maschine-plus/build-deckard.sh` builds it on Linux
   x86-64 with glibc 2.35 or older (Ubuntu 22.04, as NativeOS has) into
   `dist/maschine-plus/deckard`, linking libstdc++ in and setting the loader to `/lib`, as
   NativeOS needs. Elsewhere, `build-linux-docker.sh` runs it in Docker (`… test <cargo
   test args>` runs tests there).
2. **The image:** `scripts/maschine-plus/build-image.sh dist/maschine-plus/deckard
   [version]` (`mise run release:plus …`) downloads NI's image once
   (`base-image.env` pins its address and SHA-256), adds DECKARD and `rootfs/`, and writes
   `dist/deckard-<version>-maschine-plus.wic` with its `.wic.bmap` and `.wic.bz2`.
   `check-image.sh` checks the result (it runs at the end of every build):
   - DECKARD starts at boot as user `deckard` (`deckard.service`), with real-time
     priority allowed; NI's demo and text console are masked.
   - The unit's own NI content and plug-ins come from its internal storage, read-only, at
     `/ni` (`ni.mount`). The rest of the internal storage is kept from DECKARD and from
     NI's automount (`deckard-emmc.rules`).
   - root is locked, and SSH, rpcbind and NI's MCP proxy are off. SSH comes on
     in Settings ▸ WI-FI, with a password.
   - Wi-Fi comes from `DECKARD/wifi.txt` on the SD card (`deckard-wifi.service`,
     `rootfs/usr/lib/deckard/wifi.sh`, tested by `wifi.test.sh` in `mise run lint`).
     It starts when NI's automount mounts the card.
   Both need Linux and root (loop devices); on a Mac they run themselves in Docker
   (`in-docker.sh`).
3. **Writing a drive:** `sudo bmaptool copy <image>.wic.bz2 /dev/sdX` on Linux. On macOS,
   `sudo scripts/maschine-plus/write-stick-macos.sh <image>.wic.bz2 diskN` (external
   physical disks only; it asks first). With the `.wic.bmap` beside the image it writes
   only the image's data, about 2.6 GB of 14.5, each part checked against the bmap
   (`bmap-write.py`, tested by `bmap-write.test.sh`); `brew install lbzip2` unpacks on
   every core. On a Mac, `build-image.sh` works in the Docker volume `deckard-plus-work`,
   since a folder shared into Docker loses the image's empty space and its bmap would map
   all of it.
4. **Trying a build without a drive:** `scripts/maschine-plus/try-on-unit.sh
   dist/maschine-plus/deckard [host]` runs it on the unit's stock system over SSH (Maschine Plus
   Lab's SSH Access), with Maschine stopped, and gives the unit back on exit.

Plug-ins are hosted on all three systems; see [Plug-ins](#plug-ins-cratesplugins) for
what each one needs. Windows hosting is type-checked by CI but hasn't been tried with a
plug-in yet.

## The app (`apps/viewer`)

An egui app laid out like Maschine's main window, after the sizes and colours in
[docs/ui-layout.md](docs/ui-layout.md). The drawing is DECKARD's own, with no NI
bitmaps or fonts.

### Command line

```
deckard [file.mxprj] [--screenshot out.png] [--view ideas|song|mix|lfos]
        [--group N] [--sound N] [--pattern N] [--scene N]
        [--play song|scene|pattern] [--launch N] [--tempo BPM] [--wait SECS]
        [--draw] [--piano] [--select-all] [--lane velocity|probability|bend|<CC>]
        [--lanes-dialog] [--plugin-window] [--input FILE]
        [--scripts DIR] [--controller M3] [--press BUTTON_X]... [--hold BUTTON_X]... [--pad N]...
deckard --write-icon OUT.png [SIZE] [--icon-style television|letter]  # draw the app icon and exit
deckard --goodbye OUT.png               # draw the standby picture (closing leaves the screens black)
```

- **`--screenshot`** renders, saves a PNG and exits: after 2 s when playing, or after
  `--wait SECS`. The window is 1500 points wide (wider with the controller panel).
- **`--input FILE`** feeds scripted pointer input, lines of
  `<seconds> <move|down|up> <x> <y>` in window points. It's the way to reach UI state
  that has no flag, and to check the app with plug-ins loaded (they're only created on
  the main thread, so the UI tests run without them).
  - Example: `deckard file.mxprj --group 7 --draw --input clicks.txt --wait 8 --screenshot out.png`.
- **`--launch N` and `--tempo BPM`** act one second after start-up:
  - `--launch N` queues scene N;
  - `--tempo BPM` changes the tempo as an undoable edit.
- **The controller panel:**
  - `--scripts DIR` (or `$DECKARD_SCRIPTS`) points at a folder of Maschine's own
    controller scripts from your install, and adds an on-screen MK3 panel run by them.
    Without them, DECKARD's own controller layer runs the MK3.
  - `--press`, `--hold` (latch) and `--pad` operate that panel at start-up, in order.
- **The settings folder:** `$DECKARD_SETTINGS`, else `~/Library/Application
  Support/deckard` (macOS), `%APPDATA%\deckard` (Windows) or `$XDG_CONFIG_HOME/deckard`
  / `~/.config/deckard` (Linux). It holds settings, the plug-in list, recent projects,
  the session backup, the controller scripts folder and the stem model.
  - Point `$DECKARD_SETTINGS` at a scratch folder for screenshots and experiments, so
    the real recent list and session aren't touched.
- **The log:** what the app, its crates and hosted plug-ins write to stderr is also kept
  in `deckard.log` in the settings folder (2 MB, the run before in `deckard.log.1`), with
  the window's status line and errors. Debug mode (Preferences ▸ General) shows it in a
  console along the bottom of the window. `DECKARD_NO_LOG_CAPTURE=1` leaves stderr alone.
- **Feature flags:** declared in `apps/viewer/src/debug_flags.rs` (`FLAGS`), asked for
  with `debug_flags::on("name")`, switched in Preferences ▸ Debug (debug mode), and kept
  in `settings.txt` as `flag.<name> = true`.
- **`DECKARD_MENU_DUMP=1`** prints the macOS menu bar as installed.

The screenshots in `docs/screenshots/` were made this way: with `--view`, `--group`,
`--sound` and `--piano`, and with `--input` clicks for the MOD tab, the route editor
and adding Plaits.

### Plug-in scanning

Preferences ▸ Plug-ins:

- **Manager:** choose whether to use VST3, VST2 and Audio Units, rescan at start-up,
  switch individual plug-ins on and off, and Rescan.
- **Location:** the folders searched for VST plug-ins.

Scanning runs in the background. VST3 bundles without a `moduleinfo.json` are loaded
in a helper process (`deckard --scan-vst3 <bundle>`), so a crashing plug-in can't take
the app down.

## Project files (`crates/mxprj`)

Reader and writer for `.mxprj`, `.mxgrp`, `.mxsnd`, `.mxinst` and `.mxfx`; see
[docs/mxprj-format.md](docs/mxprj-format.md).

```sh
./target/release/mxprj-dump "path/to/project.mxprj" [--decode] [--notes] [--hex 64]
./target/release/mxprj-coverage [--ext mxgrp] [--show-file]   # decode all local documents, rank stopping points
./target/release/mxprj-roundtrip [--ext mxprj] [dir ...]      # decode + re-encode all local documents, compare bytes
./target/release/mxprj-set in.mxprj out.mxprj [--tempo 97.5] [--name NAME]   # write an edited copy
./target/release/mxprj-diff before.mxprj after.mxprj            # what changed, as tree paths
./target/release/mxprj-chunks file.mxprj [--out DIR]            # list hosted plug-ins, dump their state
cargo test --offline -p mxprj --release   # parses and round-trips every document under $MXPRJ_CORPUS (default /Users/Shared)
```

Writing:

- **How it works:** the type loaders run in reverse (`Project::encode`,
  `decode::encode`). Each field is taken from the tree in order and written, and boost's
  class ids, preambles and object ids are re-created as it goes.
- **Round trip:** every local document comes back byte for byte. At last count that was
  119 projects, 1,406 groups, 1,872 sounds and 286 instrument/effect presets.
- **Edits:** an edited tree gets fresh, consistent object ids. Maschine 3 opens a
  project edited this way and loads all of its plug-ins.
- **The DECKARD block:** DECKARD's own data (per-note expression, channel pressure
  lanes, Pad Touch, mod routes, LFOs, CC routes, PROB LOCK, screen state) goes in an
  extra root item, domain `DKRD`, id `EXPR`. Maschine 3 opens such a project and
  ignores the block, and drops it if it re-saves. The block is only written when there's
  something in it, so other projects save byte for byte as before. See
  [docs/deckard-block.md](docs/deckard-block.md); `crates/doc/examples/expression-test-file.rs`
  writes a test file.

## Project model (`crates/model`)

```sh
./target/release/project-summary "path/to/project.mxprj"      # groups, patterns, scenes, arrangement
```

`crates/model` turns a decoded project into typed songs, groups, sounds, patterns
(notes in ticks, 960 per quarter note), scenes and sections. It also models DECKARD's
own parts: `mod_matrix` (routes: source, Depth around the knob, curve, target), `lfo` (16 LFO and
envelope slots) and `pad_touch`.

## The open project (`crates/doc`)

`deckard-doc`'s `Document` is the one editable copy of the project. The app, the
playback engine and the controller layers all share it (`Rc<RefCell<Document>>`).

- **Source of truth:** the decoded `mxprj` tree. Saving writes it back with the encoder,
  so parts of the file DECKARD doesn't understand survive edits.
- **Edits:** a change is a list of `Op::Set { path, value }` on the tree, recorded with
  its inverse for undo.
- **Merging:** repeated changes to the same parameter within 1.5 s merge into one undo
  step, so a knob turn is one step. Recording and modulation takes are one step each.
- **Keeping the model current:** `Project::read` reports where each part lives in the
  tree (`Addresses`).
  - Simple parameter edits patch the typed model in place (about 6 µs).
  - Anything else rebuilds it (about 55 ms for a 250k-object project).
  - Tests check that the patched model always equals a rebuild.
- **Revision:** `revision()` goes up with every change, undo and redo. The app then has
  the engine take up the new project mid-playback with `Engine::adopt`.
  - The play position is kept.
  - Sounding notes follow level and pan changes.
  - Muted sounds fade out.
- **Controllers:** parameter writes from the controller layers are document edits too.
  A tempo change made on the MK3 reaches the app and the engine, and can be undone.

## MCP server (`crates/mcp`, `apps/viewer/src/mcp*.rs`)

An AI assistant that speaks the [Model Context Protocol](https://modelcontextprotocol.io)
can read and change the open project while DECKARD runs: Preferences ▸ General ▸ AI
control (MCP). It is off by default and listens on this machine only (127.0.0.1, port
7391 unless changed). The design is in
[docs/superpowers/specs/2026-12-01-mcp-server-design.md](docs/superpowers/specs/2026-12-01-mcp-server-design.md).

```
MCP client ──HTTP POST /mcp──▶ listener threads ──channel──▶ UI thread (App::mcp_poll)
            ◀──JSON answer──── (wait for the reply) ◀─reply──  runs the tool on the project
```

- **`crates/mcp`** knows the protocol and nothing of projects.
  - `protocol.rs`: the messages, as pure functions. Both eras of the specification are
    served from the one endpoint: the handshake one (`initialize`, 2025-11-25 and
    before) and the stateless one (2026-07-28: the version in each request's `_meta`,
    `server/discover`).
  - `http.rs`: the listener. A request with an `Origin` that isn't this machine's is
    refused (so no web page can reach it), a body over 4 MB too. Each request has its
    own thread, which queues a tool call for the app and waits for its reply.
- **`apps/viewer/src/mcp.rs`**: `App::mcp_poll` runs once a frame (from `App::logic`,
  so with the window hidden too). It starts and stops the listener with the setting and
  runs the queued calls on the UI thread, where the project and the plug-ins live.
- **`mcp_tools.rs`** (the table and the tools that read), **`mcp_edit.rs`** (edits) and
  **`mcp_export.rs`** (transport, undo, export).
  - A tool has no way of its own to change the project: it makes the `Document` or
    `App` calls the UI makes for the same action, inside `Document::transaction`. So
    each call is one undo step, the engine takes the change up as it does a click's,
    and a call that fails has changed nothing.
  - An audio export renders in the background; `mcp_poll` answers it when it ends.

**Adding a tool:** an entry in `TOOLS` (name, description, argument schema, function,
status-line label), the function, and tests in `mcp_tests.rs`: that it changes the
project, that one Undo takes it back, and that bad arguments are errors that change
nothing (`one_step` and `refused` there do most of it). Write the description and the
errors for a model to read: an error should say what to correct.

**Trying it:** switch it on in Preferences, then

```sh
curl -s -X POST http://127.0.0.1:7391/mcp -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_project","arguments":{}}}'

claude mcp add --transport http deckard http://127.0.0.1:7391/mcp   # then ask Claude Code
```

Not covered yet: recorded audio (slicing, samples, the Sampler's settings), the knobs
of plug-ins (DECKARD's own and hosted ones), modulation, clips and sections.

## Playback (`crates/engine`, `apps/player`)

```sh
./target/release/deckard-player file.mxprj                    # play the arrangement
./target/release/deckard-player file.mxprj --pattern 0 1 --loop
./target/release/deckard-player file.mxprj --render out.wav [--scene N] [--solo G[:S]]
./target/release/deckard-player file.mxprj --events           # note events in seconds
./target/release/sample-survey [/Users/Shared]                 # do the samples resolve locally?
./target/release/deckard file.mxprj --play song|scene|pattern [--scene N] [--launch N]
```

- **The Sampler** follows the spec in [docs/sampler-dsp.md](docs/sampler-dsp.md):
  - zones by key and velocity (overlapping zones layer), the 8-point resampler, sample
    start, reverse, play range, loops with crossfade and zone fades;
  - the amp envelope (one-shot / AHD / ADSR), the modulation envelope and the LFO;
  - Comp, Drive, Lo-fi, the LP2/BP2/HP2 filters and the EQ band;
  - velocity, mod wheel, pitch bend and sustain pedal;
  - polyphony with voice stealing, legato and glide.
- **Drum synths, Bass/Poly Synth and effects** are DECKARD's own DSP, in
  `crates/engine/src/synth` and `crates/engine/src/fx`, one doc each in `docs/`.
- **Group and master chains:** group buses and the master chain play.
- **Modulation:**
  - Pattern modulation (automation) is mapped through each knob's scale (`modscale.rs`).
  - Routes and LFOs run on the audio thread (`mod_rt.rs`, `lfo_rt.rs`).
  - Each route's travel is published lock-free (`meters::RouteTravels`) so knobs can
    show where a route has them.
- **CV out:** CV routes (`lfo_rt.rs`) and Zhora's signals (`zhora_rt.rs`) are written
  straight onto the output channels marked CV only, past the master, faders, effects
  and limiters, and never into exports or stems. One owner per channel: routes first,
  then Zhoras in project order (`zhora_outs`, which the screens use too).
- **Zhora** (`zhora_rt.rs`): a sound played by Zhora is never rendered ahead, so its CV
  leaves with the rest of the outputs, one block per span. Its input pair goes to its
  tuner before mute, and to its sound as the return when not muted.
- **Expression out:** recorded and live per-note expression goes out to MIDI ports, as
  poly aftertouch on normal ports or per-note channels on MPE ports.
- **Library samples** are found through the `ContentDir` NI installers write to
  `/Library/Preferences/com.native-instruments.<library>.plist` (macOS).
- **Exit:** the app and player end with `deckard_plugins::exit`, which skips plug-ins'
  exit-time destructors (Massive's and Reaktor's crash in them).

## Ableton Link and MIDI clock (`crates/link`)

The header's LINK joins an Ableton Link session. That shares tempo and beat phase with
other apps on the network, and the transport too with Start Stop Sync. Preferences ▸
MIDI ▸ Sync sends MIDI clock to the outputs switched on, or follows the clock of the
inputs switched on. `crates/engine/src/sync.rs` is the engine's side (following a clock
each audio block, sending clock) and `apps/viewer/src/transport_sync.rs` is the app's.

- **Licence:** Link is Ableton's own code (3.1.5, with its C wrapper `abl_link` and
  asio's headers), vendored in `crates/link/vendor` and built with the `cc` crate.
  - Link is GPL-2.0-or-later (`crates/link/vendor/link/LICENSE.md`); asio is under the
    Boost Software License.
  - A DECKARD built with Link is distributed under the GPL, and the About box says so.
- **Build flags:** `crates/link/build.rs` skips the C++ when the target's OS isn't the
  host's (`mise run check-platforms`), or with `DECKARD_LINK=off`. The crate then runs
  a session of one that never goes on the network.
- **Tests** never join a real session (`Link::local`). `crates/link/tests/link.rs`'s
  `two_meet` does, but only with `DECKARD_LINK_NETWORK_TESTS=1`, because it would change
  the tempo of any session on the network.

## Plug-ins (`crates/plugins`)

### Hosting

Sounds whose instrument or effect is a VST or VST3 plug-in (Maschine's `PluginHost`
module) play through the installed VST3, restored to the state Maschine saved.

- **Per system** (`module.rs` loads the bundle, `editor.rs` makes the window):
  - **macOS:** the bundle is loaded with `CFBundle`; the editor gets an `NSWindow`.
  - **Linux:** the bundle's `Contents/<uname -m>-linux/<name>.so` is `dlopen`ed
    (`RTLD_LAZY`, as Steinberg's loader) and its `ModuleEntry` run. The editor gets an
    X11 window of its own (`x11rb`, on its own connection, so XWayland serves it on a
    Wayland desktop), and the host's `IPlugFrame` is also the plug-in's
    `Linux::IRunLoop` (`runloop.rs`): the plug-in registers its X connection and its
    timers there, and `Editor::tick` serves them every frame. Plug-ins can't draw
    without it (VSTGUI, JUCE, nih-plug and yabridge all use it), which is why the app
    repaints every 16 ms while a window is open. Folders: `~/.vst3`, `/usr/lib64/vst3`,
    `/usr/lib/vst3`, `/usr/local/lib64/vst3`, `/usr/local/lib/vst3`.
  - **Windows:** the bundle's `Contents/x86_64-win/<name>.vst3` DLL (or an old
    single-file `.vst3`) is loaded and its `InitDll` run. The editor gets a window of
    the `DeckardPlugin` class; the app's winit loop dispatches its messages, and
    `WM_DPICHANGED` is passed on through `IPlugViewContentScaleSupport`. Folders:
    `%LOCALAPPDATA%\Programs\Common\VST3` and `Common Files\VST3`.
  - `cargo run --release -p deckard-plugins --example plugin-window <bundle.vst3>`
    opens a plug-in's window on its own, to try a system without a project.
- **Windows plug-ins on Linux** (`apps/viewer/src/wine.rs`): Preferences ▸ Plug-ins
  shows Wine, yabridge, the plug-ins in the Wine prefix (`$WINEPREFIX`, else
  `~/.wine`) and the bridged bundles in `~/.vst3/yabridge`. Install Wine runs the
  distribution's package manager through `pkexec` (polkit asks for the password;
  Debian/Ubuntu, Fedora and Arch families from `/etc/os-release`). Install yabridge
  runs `scripts/install-yabridge.sh`, which fetches yabridge's release archive (SHA-256
  checked) into `~/.local/share/yabridge`, as its README says. Sync runs
  `yabridgectl add` on the prefix's `Common Files/VST3` and `yabridgectl sync`; the
  catalogue does the same before each rescan when `bridge_windows` is on. Bridged
  bundles get 90 s in the scan helper instead of 20, as the first one starts Wine.
  yabridge 5.1.1 (November 2024) is documented not to work with Wine 9.22 and later;
  the panel says so when it sees such a Wine.

- **Battery factory kits on Linux x86-64:** the Browser loads `.nbkt` files
  into empty Sounds using the registered Battery 4 VST3's Wine prefix. Deckard
  embeds a small Windows executable built offline with the pinned Rust target
  `x86_64-pc-windows-msvc` and rustc's linker. It loads the kit on its own main
  thread and returns ordinary VST3 state for yabridge to recall. Run `mise
  install` if a development build lacks the target. Linux x86-64 packaging
  requires it. Playback of an existing project uses the regular plug-in host.

- **Formats:**
  - VST3 is hosted directly.
  - VST2 plug-ins are hosted through their VST3 versions. By Steinberg's convention the
    VST3 class id is `"VST" + <VST2 id> + <name>`, and NI's VST2 and VST3 states are
    the same format.
  - Audio Units are hosted on macOS (`crates/plugins/src/au.rs`). An `aumf` runs as an effect
    but gets no notes yet.
- **Where the state is:** a `PluginHost` stores `plugin_id`, `plugin_name` and `chunk`
  (`[u32 1][u32 1][u32 n][n bytes]`: a `.vstpreset` for VST3, the plug-in's own state
  for VST2). See `crates/plugins/src/state.rs`.
- **MIDI controllers:** recorded sustain pedal, pitch bend and other controller events
  play back with the notes.
  - VST3 has no MIDI controller messages, so they go to the parameter the plug-in maps
    each controller to (`IMidiMapping`).
  - Stopping lets go of the pedal and centres the bend.
- **Playback:** notes go to the plug-in with their sample position. Its output gets the
  channel's level, pan and mute, and feeds the meters. Instances are kept across edits.
- **Plug-in window:** opening it is macOS only (`editor.rs`). Changes made there are
  stored in the project when the window closes or the project is saved, as one undoable
  "Plug-in Edit". Plug-ins you didn't touch are saved byte for byte as they were.
- **Main thread only:** plug-ins are only created on the main thread (NI's abort
  otherwise).
- **Who holds an instance** (`shared.rs`, `held.rs`): the audio thread owns each
  instance while it renders it and never waits for one (`try_audio`). Nothing else can
  lock it: other threads read a hosted plug-in through its controller (`params()`),
  and reach the instance only in one of two named ways, both timed:
  - `peek()` / `peek_wait()`: a moment, to read or set a knob of one of DECKARD's own.
    The audio thread waits up to 200 µs for it, then skips its block.
  - `park(why)`: exclusive, for what can't run while it processes (loading a state,
    Kontakt's and NKS libraries). The audio thread stands aside at once and skips it
    by design.

  While an instance is busy its notes, releases, controls and DECKARD's own knob
  changes queue (`audio_note_on`, `set_param_soon`) and reach it, in order, before its
  next block; a note-on that waited more than 20 ms is dropped instead (it would sound
  out of time). Dropped and late note-ons are counted (`note_counts`), and every hold
  over 1 ms is kept with where it was taken (`take_long_holds`); the `audio-stress`
  example prints both for each of its phases.

```sh
cargo run --release --offline -p deckard-plugins --example plugin-state file.mxprj   # load each one
./target/release/deckard file.mxprj --group 7 --sound 0 --plugin-window
```

### plugin-probe

`plugin-probe` (`crates/plugins/src/bin/plugin-probe.rs`) hosts one plug-in in its own
process, with a time limit (`--timeout`, 60 s by default), and prints JSON, so a plug-in
that crashes or hangs takes only the probe with it. It never opens a project or touches
DECKARD's settings. It's for writing plug-in mappings
([docs/controller-api.md](docs/controller-api.md#plug-in-mappings)).

```sh
cargo run --release -p deckard-plugins --bin plugin-probe -- list
cargo run --release -p deckard-plugins --bin plugin-probe -- dump "Acme Ladder" --out ladder.json
cargo run --release -p deckard-plugins --bin plugin-probe -- measure "Acme Ladder" --recipe recipe.json
```

- **`list`:** the installed plug-ins DECKARD can host.
- **`dump <name or plugin_id>`:** each parameter's id, title, units, steps and default, and its
  text at 64 evenly spaced values, so a mapping can check what a knob says in real units.
  `--state <file>` loads an NKS preset or ensemble first.
- **`measure <plugin> --recipe <file>`:** plays an instrument and measures what its knobs do,
  for a plug-in whose text gives no units (a knob reading "0-10"). A recipe is JSON:
  `note`, a `setup` of parameter ids to normalised values, and `steps`, each with a `name`,
  a `kind`, a `param` and the `points` to sweep it over, and a `setup` of its own. The
  output lists each point and a `{ "table", ... }` taper for a mapping. The kinds:
  - `cutoff`: the frequency where the output's spectrum peaks (set noise through the filter
    with high resonance);
  - `attack`: the time to reach 90% of the level the note holds with the parameter at 0;
  - `decay`: the time from the peak to 10% of it, up to 40 s;
  - `bright_attack`, `bright_decay`: the same measured on the output above about 2 kHz, for a
    filter envelope's times. A ballpark.

**The black-box rule.** Everything about a plug-in is learned only by hosting it: its
parameter list, the text it gives for each value, and what its audio does. Never from its
files, from the private data inside presets, or from its artwork, and never by taking the
plug-in apart. That holds for every plug-in, Native Instruments' included. Shipped mappings
use only parameter ids, names and units.

The `plugin-mapping` Claude Code skill (`.claude/skills/plugin-mapping/`) drafts a mapping from
a dump, and `scripts/mapping-check.sh` renders a mapping's pages against a saved dump and
checks its names.

### DECKARD's own plug-ins

Replicant (`replicant.rs`), Plaits (`plaits.rs`, around `crates/mi`) and Zhora
(`zhora/`) are native plug-ins.

- **Zhora's threads:** `process` only fills the CV blocks and hands the input on, in
  1024-frame hops, over a bounded channel. A "zhora tuner" thread detects the pitch
  (`pitch.rs`) and runs Tune and Check (`tune.rs`), which allocate. A finished table
  comes back the same way, and the one it replaces goes back to that thread to be
  freed, so `process` never allocates or blocks. Its screens read `Readout`
  (`zhora_ui.rs` in the app, `lib/zhora.lua` on the MK3).

- **Storage:** they're stored as `PluginHost` modules with a `DECKARD:VST3:INSTR:<cid>`
  id. Their state is a `.vstpreset` whose component state is DECKARD's (`native.rs`).
- **Platforms:** they work on every platform.
- **Maschine:** keeps them when it re-saves a project.

[docs/native-plugins.md](docs/native-plugins.md) explains how to write another one.
Plaits' vendored code is MIT (`crates/mi/vendor/LICENSE`, with the upstream commits).

## Controllers

### DECKARD's own layer (`crates/surface`)

The default. DECKARD's own Lua scripts (Lua 5.4) run the MK3. There is one file per
page in `crates/surface/lua/pages/`:

- control, browse, mixer, step, keyboard, lfo, mod_matrix, sampling, …

Alongside them are themes (`themes/`) and devices (`devices/`, such as the Launchpad
Pro MK3).

- **Overriding:** a user's controller folder (Controller ▸ Open Controller Scripts
  Folder) overrides any file by path, and DECKARD reloads a script when it's saved.
- **API:** see [docs/controller-api.md](docs/controller-api.md).
- **Tests:** Rust tests drive the shipped scripts with made-up MK3 events.

#### Widgets and mappings

The MK3's pictures (a filter's response, an envelope, an EQ) are drawn in Rust, in
`crates/surface/src/widget/`: one file per widget, `layout.rs` (the generic patterns that
put pictures over any page's knobs) and `mapping.rs` (the plug-in mapping format). Scripts
reach them through `screen:widget` and `screen:pictures`. The user-facing format is in
[docs/controller-api.md](docs/controller-api.md#plug-in-mappings); the design, and the
measurements of the MK3's display link behind the rectangles `crates/mk3` sends, are in
`docs/superpowers/specs/2026-11-15-plugin-mappings-design.md`.

- **Golden images:** each widget is drawn on the `maschine` and `lcd` themes at every width it
  can span, and compared with the PNGs in `crates/surface/tests/golden/`. After changing a
  widget, refresh them with `DECKARD_GOLDEN=update cargo test -p deckard-surface widget::`,
  look at the changed images, and commit them with the change.
- **Adding a widget:** a Rust file in `widget/` (a doc comment table of its inputs, `from_lua`
  and `draw`, flat look first, `focus` and `<input>_mod` handled), a line in `draw_lua`,
  and golden cases for each width and for each focus name.
- **Writing a mapping:** the `plugin-mapping` Claude Code skill
  (`.claude/skills/plugin-mapping/`) and `scripts/mapping-check.sh` (renders a mapping's
  pages against a saved parameter dump and checks its names) help; see "plugin-probe" below.

### Maschine's own scripts (`crates/lua-host`)

Maschine's hardware behaviour is about 102k lines of Lua calling about 1,640 `NI.*`
engine functions. `deckard-lua-host` runs those scripts unmodified, against a Rust
implementation of that API.

- **Loading:** the scripts (and a `constants.tsv` of their constants) must come from the
  user's own Maschine install, through `--scripts DIR` or `$DECKARD_SCRIPTS`.
  - Preferences ▸ Hardware ▸ Controller chooses DECKARD, Maschine scripts or Automatic.
  - NI's scripts are never committed or bundled.
- **Coverage:** every controller script boots and ticks without errors: MM1, M2, M3,
  MH1071, MS1, MJ1, KKS2_*, KKA and MM3.
- **Implemented in Rust (`src/api`):**
  - project focus and lists;
  - parameters backed by the model or the transport;
  - the transport;
  - the page stack, LEDs, pad/jog/encoder modes;
  - the `NI.GUI` widget tree, drawn by `crates/nwl` from the install's style sheets.
- **Not implemented:** recorded stubs (see `prelude.lua`) keep the scripts running, and
  `lua-host-run` lists the most-used ones.
- **Sandbox:** scripts get no `io` or `os`, and no C modules.

```sh
./target/release/lua-host-run <scripts dir> --controller M3 --project file.mxprj \
    --press BUTTON_TRANSPORT_PLAY --pad 3 --screen PageStack --eval 'return NI.HW.PAGE_CONTROL'
./target/release/deckard file.mxprj --scripts <scripts dir> [--controller M3] [--press BUTTON_GROUP_B]...
```

### The MK3 driver (`crates/mk3`)

The pads, buttons and encoders come over HID; on macOS the device is opened shared with
NI's agent. The two 480×272 displays are driven over the bulk interface, which NI's
NIHostIntegrationAgent claims while it runs. See [docs/mk3-usb.md](docs/mk3-usb.md).

The same surface can be shown without the hardware: an on-screen panel in its own window, and
a page served over the local network for a tablet. Both are sinks in the same seam the device
is, so they see the frames the device sees and their input merges with it. See
[docs/virtual-mk3.md](docs/virtual-mk3.md).

## Roadmap

What's still open lives in two lists:

- **[docs/PARITY.md](docs/PARITY.md)**, what Maschine has that DECKARD lacks:
  - audio recording onto tracks;
  - Replace-mode recording;
  - assigning mod routes from the MK3;
  - group and master modulation targets;
  - per-note expression to MPE plug-ins;
  - per-voice response in DECKARD's own sounds.
- **[docs/FEATURES.md](docs/FEATURES.md)**, enhancements beyond Maschine:
  - themable controller screens and software;
  - a Raspberry Pi appliance;
  - a browser-based controller;
  - an on-screen MK3;
  - Lua MIDI plug-ins;
  - per-note ratchets and parameter locks;
  - multitrack export.
- **Also missing:** plug-in hosting on Linux and Windows.

## `out/`

`out/` is git-ignored scratch space. Don't commit or redistribute anything in it.

See [Native Access library discovery and indexing](docs/native-access-libraries.md) for installation sources, supported metadata, refresh behavior and verification.
