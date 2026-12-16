# DECKARD for Maschine+ — a bootable USB image

Date: 2026-12-16. Status: approved 2026-12-16.

## Intent

Maschine+ system update 2.4.0 opened the unit to developers ("Maschine Plus Lab"): once
Settings ▸ System ▸ Advanced is unlocked, a Maschine+ boots from a USB drive written
with NI's **developer image**, and without the drive it boots its stock system as before.

We want a DECKARD build that any Maschine+ owner can use: download one file from
DECKARD's GitHub release, write it to a USB stick with balenaEtcher, plug it in, switch
on, and the unit boots straight into DECKARD on its own pads, knobs, screens and audio,
with no computer. Unplugging the stick gives the stock Maschine back. DECKARD then
updates itself on the unit over Wi-Fi, so a new stick is needed only when the base
system changes.

On the unit you can both **open projects made in desktop DECKARD** (and Maschine
`.mxprj`s, which DECKARD already reads) and **build tracks from scratch**.

## Goals

1. CI builds `deckard-<version>-maschine-plus.wic.bz2` (+ `.wic.bmap`) and attaches it to
   every GitHub release; `mise run release:plus` builds the same thing locally.
2. The image boots into DECKARD, run entirely from the unit's controls.
3. Projects, samples and plug-ins come from the SD card; projects save back to it.
4. DECKARD updates itself on the unit over Wi-Fi, keeping the previous version to fall
   back to.
5. Files move both ways over Wi-Fi: projects, samples and plug-ins, from a computer to
   the unit and back, through a small file server on the unit.
6. A project survives a round trip: opened and saved on the unit, it goes back to the
   desktop with nothing lost, including plug-ins the unit can't load.
7. Safe by default on a network.

## Non-goals

- Writing the unit's internal storage. The stick is the only thing we change; the stock
  system stays untouched. (NI's Reflasher exists for repairing internal storage; we
  don't ship or invoke it.)
- Running Maschine 3 from the stick (the developer image doesn't contain it).
- Plug-in editor windows on the unit. Plug-ins are played and edited through their knob
  pages only.
- The multi-touch screen (see "Future: touchscreen"): only don't rule it out.
- The Raspberry Pi appliance. This work is specific to the Maschine+; nothing here has to
  be made generic for the Pi.
- Building the base Linux ourselves. NI's Yocto layers and the display driver aren't
  public.

## Anti-goals (failure even if it works)

- A unit that can't get back to stock by unplugging the stick.
- A stick that lets anyone on the network log in as root (the developer image's
  default).
- Audio that drops out because the Atom spends its time drawing a desktop UI no one
  sees.
- A desktop build made worse, or `main.rs` grown, to make the box work.

## Facts this rests on (NI's Maschine Plus Lab page and 2.4.0 FAQ)

- **Hardware:** Intel Atom E3940 (4 cores, 1.6 GHz, **no AVX**), 4 GB RAM, 32 GB eMMC,
  SD slot.
- **System:** Yocto kirkstone ("NativeOS"), **glibc 2.35**, systemd, PREEMPT_RT kernel.
  No apt sources. No firewall. No UHID or hidraw.
- **Developer image:** `ni-maschine-plus-developer-congatec-sda-MAS_STA_BOARD_v1-2.4.0
  .wic.bz2` + `.wic.bmap` from `maschine-plus-lab.native-instruments.com/downloads/2.4.0/`.
  Root writable (9 GB), `/data` takes the rest of the drive, 4 GB swap. Root logs in
  over SSH **without a password**. Runs `ni-maschine-plus-demo` and `ni-mh1071-console`
  as systemd services. NI says it has "no update path yet": a new version means
  rewriting the stick. Minimum stick: 16 GB.
- **Screens:** `/dev/fb0` and `/dev/fb1`, 480×272 each, XRGB8888 (or one 960×272
  `/dev/fb0` in "single" mode); driver `ni_mh1071_display`. The bottom two pixel rows are
  hidden by the case.
- **Panel** (pads, buttons, knobs, Smart Strip, pedal, LEDs): one HID interface on USB
  `17cc:1820`, reached through libusb / `/dev/bus/usb`, **not hidraw**. Report layouts
  are documented at the top of `/usr/bin/ni-maschine-plus-demo` (Python) on the image.
- **Audio:** ALSA `hw:Plus` (card 0), 4 out, 2 in, 32-bit, 44.1–96 kHz. No JACK,
  PulseAudio or PipeWire. MIDI: raw `midiC0D0` and the ALSA sequencer.
- **One program at a time** can use the panel and the audio interface.
- **SD card:** exFAT at `/run/media/mmcblk0p1`, group `disk`. NI's layout: `Native
  Instruments/VST/` (Linux x86-64 VST2/VST3, glibc ≤ 2.35), NI libraries, user content.
- **Groups:** `audio` for `/dev/snd`, `video` for the framebuffers and the panel's USB
  device, `disk` for the SD card.
- **Autostart:** disable NI's demo and console services and enable our own unit.
- **Build:** NI's SDK is a Yocto SDK; NI recommends Ubuntu 22.04 (glibc 2.35) as a
  matching build environment.

From the unit itself (its `/AGENTS.md` and `/usr/share/doc/ni-*`, read 2026-12-16 on
the user's Maschine+ running release 2.4.0):

- **Watchdog:** a hardware watchdog resets the board unless it's fed. On the developer
  image `ni-system-tools-watchdog` feeds it from boot: leave it running. The developer
  image doesn't count boots, so no boot-counter resets are needed.
- **Internal storage** (eMMC, `/dev/mmcblk1`), never mounted by the developer image:
  `p6` (label `ni`, ext4) holds NI's products. `/ni/content` has the factory libraries,
  `/ni/plugins/vst` has the Linux builds of Kontakt, Massive, FM8, Reaktor 6, Phasis and
  Raum (VST3 and VST2 `.so`), and `/ni/data` has their data. On the user's unit that's
  11.4 GB. `p5` (`home`) holds settings, including saved Wi-Fi networks. NI warns
  against `ni-factory-reset`, `ni-boot-selector` and `ni-barebox-editenv`.
- **SD card:** expansions also live here (`Native Instruments/<Expansion>/`, e.g. 24K
  Drums, Body Mechanik, Molten Veil), plus `Native Instruments/VST/` and `User Content`.
  It's mounted `sync` (about 1 MB/s for many small files) and has no symbolic links.
- **NI plug-ins and licensing:** on the release image NI's plug-ins run alongside the
  NTK daemon and `/ni/registry`. The developer image has neither, so whether Kontakt and
  the others authorize when loaded from a read-only `/ni` is unknown until tried.
- **Console:** `ni-mh1071-console` puts a root-logged-in console on the right display
  for any USB or Bluetooth keyboard.
- **Displays:** no backlight or contrast control.
- **Audio:** Maschine runs 44.1 kHz, 128-frame periods, a 256-frame buffer. NI says to
  give the audio thread `SCHED_FIFO` and lock its memory.
- **Services:** NI's pattern is a systemd service with `SupplementaryGroups=audio video`
  (and `disk` for the SD card).
- **USB OTG port:** `ni-system-tools-cli otg set` can make it a network link to a
  computer (192.168.99.1 for macOS/Linux) or export the SD card as a USB drive.
- **Power:** holding FILE asks to shut down; power-off goes through logind.

## What DECKARD has today (bears on the design)

- The controller screens are drawn on the CPU (`crates/surface/src/screen.rs`: Lua pages
  into 960×272 RGBA, fontdue). No GPU is needed for them.
- `crates/mk3` already knows the Maschine+ in controller mode (`Model` with PID
  `0x1820`). It reads the panel through **hidapi**, which on Linux uses hidraw
  (`linux-native-basic-udev`), and that's missing on the unit. It sends screens over
  USB bulk with nusb (`display.rs`), which the unit doesn't use (its screens are
  framebuffers).
- `apps/viewer/src/mk3_sink.rs` fans controller frames, lights and input out to
  "sinks" (hardware MK3, on-screen MK3, browser panel). A framebuffer output is
  another sink.
- The app runs inside eframe's window loop (`main.rs`, ~16,000 lines). Nothing runs
  without a window today.
- Audio goes through cpal/ALSA (`crates/engine`, feature `output`).
- Linux VST3 hosting exists (`crates/plugins`).
- `apps/viewer/src/github.rs` finds the latest release and its assets (the desktop
  updater).
- `jam_server` / `tablet_view.rs` pair a browser with a code shown in DECKARD.
- `scripts/build-linux.sh` and `release.yml` already build Linux packages.

## Approaches considered

**Distribution**

- **A. Our own full drive image** (chosen). CI takes NI's developer image, adds DECKARD
  and our settings, and publishes the result. One download, one write, one boot.
  Trade-off: it redistributes a modified copy of NI's image, which NI hasn't explicitly
  permitted. The user chose this knowingly, on the basis that NI publicly encourages
  experimenting and sharing.
- B. Users write NI's unmodified image, then run our installer over the network. No
  redistribution, but an extra step and a root-without-password window during install.
- C. Our own Linux from scratch. Ruled out: needs NI's display driver and board support.

**Repository**

- **One repo** (chosen). The box's behaviour lives in `apps/viewer`, not in libraries, so
  a separate repo would first need a large split-out and then two PRs per change.
- Separate repo with DECKARD as submodules. Rejected for the reasons above.

**How DECKARD runs without a window**

- 1\. Unchanged app under a headless display server. Little app change, but the Atom
  draws an invisible desktop UI (CPU taken from audio), and the image needs a compositor
  and its libraries.
- **2. Same program, windowless mode** (chosen). The app's update runs on an egui
  context that's never painted, the desktop panels are skipped, and everything the
  controller needs runs as on the desktop.
- 3\. Pull controller and engine logic out into a library for a small second program.
  Cleanest eventually, but rewrites most of `main.rs` and collides with all other work.

## Design

### 1. Windowless mode (the "appliance")

- The same `deckard` binary, started with `--appliance` (the systemd unit passes it).
  No winit window, no wgpu/glow.
- An appliance loop in its own file (e.g. `apps/viewer/src/appliance.rs`) owns an
  `egui::Context` and calls the app's per-frame logic on it at the controller's pace
  (the pace `surface_pace.rs` already sets), feeding it no pointer or keyboard input and
  discarding its output.
- Desktop panels are skipped in appliance mode, so their layout costs nothing. Only the
  per-frame work the controller needs runs: transport, engine, surface pages, sinks,
  saving.
- `main.rs` gets only the branch that chooses the loop; the rest goes in new files (per
  AGENTS.md).
- Anything that today needs the desktop window (file dialogs, typed names, Preferences,
  confirmations) needs a controller-page version on the unit (section 4).

### 2. Panel and screens

- **Panel input and lights:** a second transport for `crates/mk3` that opens the
  Maschine+ panel's HID interface over USB (nusb, already a dependency), used when no
  hidraw node exists. It feeds the existing `Decoder` and LED writes. The internal
  panel's report layouts are to be checked against `ni-maschine-plus-demo` and the unit:
  they may match controller mode, or differ.
- **Screens:** a framebuffer sink that converts the 960×272 RGBA frame to XRGB8888 and
  writes the halves to `/dev/fb0` and `/dev/fb1` (or the whole frame to a 960-wide
  `/dev/fb0`), ignoring the hidden bottom two rows. The displays have no brightness
  control, so the setting is hidden on the unit.

### 3. Audio and timing

- `hw:Plus` through the existing ALSA output: 4 outs (main + cue/extra pair), 2 ins for
  sampling. Default 44.1 kHz, 128-frame periods, a 256-frame buffer (what Maschine
  uses).
- **USB class-compliant audio and MIDI interfaces work out of the box** (e.g. the user's
  MOTU). The unit's kernel has `snd-usb-audio`, `snd-usbmidi-lib` and the ALSA sequencer.
  An external audio interface is used in place of the built-in card when connected at
  start; the device chosen in Settings ▸ Audio (step 2) wins, and switching while running
  comes with that page. USB MIDI devices and the unit's own MIDI ports appear as on the
  desktop. Bus-powered interfaces may need a powered hub.
- The service gets real-time priority for the audio thread (`LimitRTPRIO`, the `audio`
  group) to make use of the PREEMPT_RT kernel.
- The build targets plain x86-64 (no AVX); nothing may assume `target-cpu=native`.

### 4. Working from the unit alone

These need controller-page versions:

- **Text entry** (project, sound, group names; Wi-Fi password): an on-screen keyboard
  driven by the knobs and pads.
- **Open / Save / Save As / New**: a file page over the SD card's DECKARD folder.
- **Settings:** audio (rate, buffer), Wi-Fi, SSH, updates, storage, about and licences,
  shutdown and restart.
- **Confirmations** that are desktop dialogs today.
- **Shutdown:** holding FILE asks to shut down, as on NI's image, through logind.
- **A USB or Bluetooth keyboard**, if plugged in, also types into the text entry (read
  from evdev). It's optional: everything works from the panel alone.

### 5. Storage

- **SD card** (`/run/media/mmcblk0p1`): projects in `DECKARD/Projects/`. Expansions on
  the card (`Native Instruments/<Expansion>/`) are found by DECKARD's library scan.
  Plug-ins come from `Native Instruments/VST/`.
- **The unit's own NI content, read-only:** the image mounts the eMMC's `ni` partition
  (`/dev/mmcblk1p6`) read-only at `/ni`, with options that never write to it (`ro`,
  `noload` so no journal replay). DECKARD scans `/ni/content` for the factory
  libraries and `/ni/plugins/vst` for NI's Linux plug-ins. Nothing on the stick ever
  mounts the eMMC writable or touches its other partitions. If the partition is missing
  or won't mount, DECKARD runs without it.
- **Saving to the SD card is slow** (it's mounted `sync`). Saving a project with many
  samples should show progress and not block the audio or the controller.
- **Stick's `/data` partition:** DECKARD's settings and caches (`XDG_CONFIG_HOME` /
  `XDG_CACHE_HOME` pointed there), the installed DECKARD versions (section 7), logs.
- If the card is removed while running, saving is refused with a message on the screen,
  never a crash.
- **Round trip:** a sound whose plug-in can't load on the unit (a macOS AU, a desktop-only
  NI plug-in, a missing VST) stays in the project as it was, with its saved state, and is
  written back unchanged when the project is saved on the unit. It shows on the unit as
  unavailable and plays silent. Saving on the unit must never drop or rewrite it.

### 5a. Plug-ins

- **VST3 is required.** Linux x86-64 VST3s from `Native Instruments/VST/` on the card and
  from `/ni/plugins/vst`.
- **NI's own Linux plug-ins** (Kontakt, Massive, FM8, Reaktor 6, Phasis, Raum) are tried
  in delivery step 1 on the user's unit. If they won't authorize without NI's NTK
  daemon and registry, they show as unavailable (round-trip rules apply) and we look
  for a way later. We never copy or redistribute them.
- **VST2 if it comes cheaply.** VST2 hosting exists on the `vst2-host` branch (not yet on
  `main`). If it merges cleanly and works on the unit, include it as its own pull
  request; if it turns into real work, leave VST2 for later. It never blocks the rest.

### 6. The image (CI and local)

- `scripts/maschine-plus/` holds the image build, the systemd unit, the launcher, and
  the lockdown settings. `mise run release:plus` runs it (in Docker on macOS). A
  `release.yml` job runs it on a Linux runner.
- **Steps:** download NI's developer image (URL and SHA-256 pinned in the repo, bumped by
  hand when NI publishes a new one), decompress it, and change the root filesystem
  (loop-mount in a privileged container, or offline tools such as `debugfs`/`e2tools`;
  builder's choice). The changes:
  - Install DECKARD into the first update slot (section 7) and the launcher.
  - Enable `deckard.service` (Conflicts= the demo and console services) and disable
    those two. The console must go: it gives anyone with a keyboard a root shell.
  - Leave `ni-system-tools-watchdog` enabled.
  - Add the read-only fstab/mount unit for `/dev/mmcblk1p6` at `/ni`.
  - `deckard.service` runs as a `deckard` user in groups `audio`, `video` and `disk`,
    with `LimitRTPRIO` and `LimitMEMLOCK` for a `SCHED_FIFO`, memory-locked audio
    thread.
  - Lock down: lock root's password, disable SSH by default, set the hostname
    `deckard-plus`.
  - Add the licence notices (below).
- Recompress, regenerate the `.wic.bmap`, and publish both as release assets.
- **DECKARD's own build:** in an Ubuntu 22.04 container (glibc 2.35), x86-64 baseline,
  release profile. This is also published on its own as
  `deckard-<version>-maschine-plus-x86_64.tar.gz` for the on-unit updater.
- **Licences:** the image keeps NI's `/usr/share/common-licenses/` and
  `license.manifest`. The release notes and an on-unit About ▸ Licences page say the
  base system is NI's Maschine+ developer image and name its source. **Known gap:** we
  don't have the source of NI's GPL components (kernel etc.) to offer alongside our
  redistribution. Recorded here as an accepted risk; NI would need to supply it.

### 7. Updating on the unit

- DECKARD lives on `/data/deckard/` in two slots, `a/` and `b/`, with a `current` link.
  The systemd unit starts a small launcher (shell script in the image) that runs
  `current`.
- **Settings ▸ Update** (and a notice when one exists) uses `github.rs` to find the
  latest release's `…-maschine-plus-x86_64.tar.gz`. It downloads it to the other slot,
  verifies its signature, switches `current`, and restarts DECKARD.
- **Signature:** release tarballs are signed in CI with a key held in GitHub secrets
  (e.g. minisign/ed25519). The public key is in the image and in the binary. An
  unsigned or badly signed download is refused.
- **Fallback:** if the new version doesn't report "started" within a set time, or exits
  repeatedly, the launcher switches `current` back and the unit says the update was
  rolled back.
- **Base changes:** each release states the base image it needs. If a release needs a
  newer base than the stick has, the unit says a new stick is needed instead of
  updating.

### 8. Network

- **Wi-Fi:** set up from Settings ▸ Wi-Fi on the unit (scan, pick, type a password,
  through NetworkManager / `nmcli`, which the image has).
- **SSH:** off by default. Settings ▸ SSH turns it on and shows a freshly generated root
  password on the screen once (NI's own pattern), with a new-password action.
- **File server (both directions):** the unit serves a small web page over Wi-Fi at
  `http://deckard-plus.local`, usable from any computer's browser with nothing installed.
  It browses the SD card's DECKARD and plug-in folders and lets you download and upload
  files: projects (a project downloads as one archive with the samples it uses),
  samples, and plug-ins (into `Native Instruments/VST/`, then a rescan).
- **Pairing:** the first time a browser connects, the unit shows a code on its screen
  to type in (reusing `jam_server`'s pairing). Unpaired clients get nothing. The server
  runs only while Settings ▸ File transfer is on, which is off by default.
- **Desktop shortcuts:** desktop DECKARD gets **Send to Maschine+** and **Open from
  Maschine+**, using the same server, so a project moves in one step.
- **Over a USB cable too:** the same server is reachable over the USB OTG network link
  (Settings ▸ File transfer ▸ USB), for people without Wi-Fi.
- **Overwrites:** uploading a project that already exists on the card asks on the unit
  (or in the page) whether to replace it or keep both.
- Nothing else listens on the network.

### 9. Future: touchscreen (not built now)

The user wants a USB multi-touch screen later (XY pads and the like). The design must
not rule it out:

- Screen output is a set of sinks, so a third display is one more sink. In appliance
  mode the egui context exists and could be painted to it.
- Touch would come from Linux input devices (evdev).
- Open hardware question for that release: the Maschine+ has no video out, so the
  screen must be a true USB display. DisplayLink needs a kernel module NI's kernel likely
  lacks. A tablet using the existing browser panel over Wi-Fi is the fallback.

## Delivery order

1. **Boots and plays:** the image with DECKARD started at boot. Screens, panel, audio.
   Opens and plays projects from the SD card. CI builds the image.
2. **Works alone:** text entry, file pages, settings and saving, so a track can be built
   from scratch on the unit.
3. **Updates on the unit:** slots, signing, fallback.
4. **File server** (both directions) and the desktop's Send to / Open from Maschine+.
5. **VST2**, if `vst2-host` comes in cheaply (can go at any point).

Each step is its own pull request (or several), and each is usable on the user's unit.

## Testing

- Unit tests (in their own files) for the framebuffer conversion, the panel transport's
  report handling (from captured reports), the launcher's slot and rollback logic, and
  signature checks.
- The image build is checked in CI: the image exists, the root partition holds the
  binary and the unit, SSH and the demo are disabled, root's password is locked.
- On hardware: the user's Maschine+ (on the LAN) for each delivery step. Nothing can be
  booted in CI.

## Left to the builder

- How to modify the image's root filesystem (loop-mount vs offline tools).
- The appliance loop's exact pace and which per-frame work is skipped.
- Whether the internal panel needs its own decoder or reuses the MK3 one.
- The layout of the on-unit keyboard and file pages, following the existing controller
  pages' style.
- The update signing tool.
