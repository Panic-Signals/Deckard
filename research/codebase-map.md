# Deckard codebase map for Maschine Mikro MK2 integration

Synthesized from a read-only codebase scan on branch `maschine-mikro-mk2` (Dec 2026). Line numbers are snapshots; re-check after code changes.

## 1. Existing controller implementations

### A. Maschine Mikro MK3 (closest HID+script device template)

| Layer | File | Key items |
|---|---|---|
| USB/HID driver crate | `crates/mikro/src/lib.rs` | `VENDOR=0x17cc`, `PRODUCT=0x1700` (L52-56). `BUTTONS` 41 entries + encoder press/touch (L61-110), `has_led` (L107-110), `pad_number` HID->printed 1..16 (L112-120). `Event::{Button,EncoderTurn,Strip,PadOn,PadPressure,PadOff}` (L127-141). Stateful `Decoder` for report `0x01` controls/strip/encoder and `0x02` pad triplets (L147-241). `Mikro` handle `open/poll/show/dark/write_screen` (L248-317). `open()` checks device list, macOS non-exclusive, opens VID/PID (L327-342). |
| LED report | `crates/mikro/src/leds.rs` | 81-byte report `0x80`: 39 button LEDs + 16 pad palette bytes + 25 strip LEDs (L1-11). Brightness constants (L35-46), palette helpers (L57-130). Named arrays `BUTTON_LEDS/PAD_LEDS/STRIP_LEDS`, `Leds` setters/getters/scaled/flash_pad (L132-426). |
| Screen | `crates/mikro/src/screen.rs` | 128x32 1-bit OLED, 512-byte framebuffer, two 265-byte HID `0xe0` packets (`HEADER_HI/LO`) (L1-34,461-469). `Screen` drawing primitives/text/progress/status/bar/scroll (L136-470). |
| App IO thread | `apps/viewer/src/mikro_io.rs` | `DEVICE="maschine_mikro_mk3"` (L17). `Shared` state (L23-47). `MikroIo::start()` spawns `"DECKARD MIKRO"` thread (L55-60). Setters/getters/take/shutdown (L62-178). `pad_map_index` 1..16->PadMap 0..63 (L180-190). `hit()` and `repeat_pressure_velocity()` (L192-225). `PadFlash` immediate LED feedback (L227-276). `run()` loop: poll HID (1ms), dispatch pad audio immediately or pending, flush LEDs on seq/flash change, flush screen on seq+pixel change, release on disconnect/disable/close (L278-453). `coalesced()` collapses strip moves (L455-469). |
| App integration | `apps/viewer/src/mikro_io.rs` impl `App` | `mikro_sync(ctx, covered)` sets context/enabled/scaling, takes events/pending, handles disconnect, lazily creates `Device::new(DEVICE, settings_dir/controller)`, opens, runs events, pushes LEDs scaled by `led_brightness`, pushes screen/route, plays pending, `input_sync`, repaint (L501-544). `mikro_events()` builds view, `d.poll`, feeds coalesced events to `button/encoder/strip/pad`, tick, `surface_act` outputs, refreshes view if stale, returns `(mikro_leds, mikro_screen, pad_map)` (L547-606). `mikro_asked()` maps `Out::{App,Print,Message}`; ignores MIDI (L609-618). |
| App fields/wiring | `apps/viewer/src/main.rs` | Fields: `mikro: Option<mikro_io::MikroIo>`, `mikro_device: Option<deckard_surface::device::Device>`, `mikro_error` (L1344-1348). Boot creates `MikroIo::start()` during Launchpad step (`apps/viewer/src/boot.rs` L294-295). Frame/update calls `mikro_sync` in covered/uncovered paths (L14985,15338). `surface_view` includes `v.browser` when mikro device open (L6935) and modules when mikro plugin mode can open loader (L6885). |
| Settings/UI | `apps/viewer/src/settings.rs`, `apps/viewer/src/main.rs` | `mikro_enabled: bool`, default true (settings.rs L150,451). Loaded/saved as `mikro_enabled` (settings.rs L743,946). MIDI prefs checkbox "Maschine Mikro MK3" (main.rs L3378-3380). |
| Device Lua scripts | `crates/surface/lua/devices/maschine_mikro_mk3/*` | Files: `device.lua, main.lua, browse.lua, lock_overlay.lua, note_repeat.lua, notes_strip.lua, overlays.lua, plugin.lua, sampling.lua, screen.lua`. Registered in `crates/surface/src/sources.rs` shipped list (L63-72). |
| Docs/rules | `docs/mikro-usb.md`, `docs/maschine-mikro-mk3.md`, `scripts/linux/50-deckard-maschine-mikro-mk3.rules` | USB/protocol doc exists; udev rule referenced by crate error message. |

**Mikro MK3 event flow:** HID report -> `Mikro::poll` -> `Decoder` -> `Event` queue. IO thread immediately plays pad audio from `PadMap` route (no frame wait) and records pending if no engine. GUI frame calls `App::mikro_sync` -> `mikro_events` -> `deckard_surface::device::Device` handlers (`button/encoder/strip/pad/tick/poll`) -> `Out` actions applied to app; script `leds()`/`screen()`/`pads()` queried for output. LEDs/screen sent by IO thread on seq/pixel changes; `PadFlash` gives instant local pad feedback.

### B. Maschine MK3 (NI scripts controller + Deckard surface, HID+display)

- Driver crate: `crates/mk3/src/lib.rs` - `VENDOR=0x17cc, PRODUCT=0x1600`; `MODELS` includes MK3 and Maschine+ (L17-40). `BUTTONS` 80-bit map (L43-116). `Event` includes Button/Knob/Wheel/PadOn/PadPressure/PadOff/Touch (L119-135). Decoder for report `0x01` and pad report `0x02` (L143+). Separate `display` and `leds` modules.
- App IO: `apps/viewer/src/mk3_io.rs` - rich `PadRoute` (L15-41), measured velocity curve (L43-56), `Touching` Pad Touch modes (L83-219), `ScreenFrame` (L222-258), `Shared` includes screens/display/LED brightness/pad sensitivity stamps, agent holding, display threads (L260-304). `Mk3Io::start()` spawns controller and display threads (L333-342).
- App integration: `apps/viewer/src/main.rs` has `mk3`, `controller` (NI scripts host), `surface` (Deckard layer) (L1325,1363,1457). `mk3_events()` routes to NI scripts controller or Deckard surface depending on `self.controller` (L6565-6732). `mk3_sync` applies outputs/pending (L6515-6539). `set_controller_choice()` toggles Deckard vs scripts (L2773-2788).
- NI scripts host: `apps/viewer/src/controller.rs` wraps `deckard_lua_host::Host` running user NI controller scripts.
- Key distinction: MK3 has two control layers (NI scripts via lua-host, or Deckard surface) plus USB HID+display IO. Mikro MK3/Jam currently use `deckard_surface::device::Device` scripts, not NI script host.

### C. Maschine JAM (HID, script device, strips/touch strips, no screen)

- Driver crate: `crates/jam/src/lib.rs` - `VENDOR=0x17cc, PRODUCT=0x1500` (L83-85). Input reports 0x01/0x02/0x40, LED reports 0x80/0x81/0x82. `Jam::open/poll/show/show_polling/dark` (L13-80). `show_polling` drains input between LED writes to avoid input latency (L47-73).
- App IO: `apps/viewer/src/jam_io.rs` - `DEVICE="maschine_jam"` (L19). Shared state (L24-43). `JamIo::start()` spawns `"DECKARD JAM"` (L50-56). `run()` polls, dispatches pad audio immediately, sends LEDs via `show_polling` (L133-244). `coalesced()` keeps last strip move per finger (L246-263).
- App integration: `jam_sync`/`jam_events` in jam_io.rs impl App (L279+). App fields in `main.rs` (L1328-1343). Boot creates JamIo in Launchpad step (boot.rs L294).
- Scripts: `crates/surface/lua/devices/maschine_jam/{device.lua,main.lua}`.

### D. Generic MIDI / script device pattern

- `apps/viewer/src/midi_devices.rs`: discovers device manifests from `deckard_surface::device::devices(user)`, opens when all named MIDI ports present, connects input callbacks, routes `Out::Midi` to output ports, forwards incoming bytes to `Device::midi`, polls/ticks devices.
- `crates/surface/src/device.rs`: generic script device runtime. Manifest from `device.lua` (`name, ports, exclusive, drums, hid`) (L21-133). `Device::start()` installs shared deckard API + device API; HID light/screen hooks for Jam-like HID and special-case Mikro MK3 (`id == "maschine_mikro_mk3" || hid == (0x17cc,0x1700)`) (L369-404). Handlers: `open/close/midi/tick/button/pad/strip/encoder/leds/screen/pads/poll` (L207-367). `PadMap` from Lua `pads()` (L40-53,297-319,406-430). `Out::{App,Midi,Print,Message}` (L75-88).

## 2. App integration points

### Settings

`apps/viewer/src/settings.rs`:
- `mikro_enabled: bool` (L150), default true (L451), parse `mikro_enabled` (L743), save (L946).
- `ControllerChoice::{Automatic,Deckard,Scripts}` (L240-247), default Deckard (L474). Parse/save `controller` (L647-653,985-989).
- `controller_theme`, `desktop_theme`, `lcd_mode`, display/led/pad sensitivity also relevant for controller UX.

### App state

`apps/viewer/src/main.rs`:
- `mk3: Option<mk3_io::Mk3Io>` (L1325), `jam: Option<jam_io::JamIo>` (L1328), `mikro: Option<mikro_io::MikroIo>` (L1345), corresponding `*_device`, errors.
- `surface: deckard_surface::Surface` (L1363), `controller: Option<Result<controller::Controller, String>>` (L1457), `model: String` (L1456).

### Boot

`apps/viewer/src/boot.rs`:
- `Step::Mk3` starts Mk3Io and waits for first look (L285-292).
- `Step::Launchpad` starts JamIo and MikroIo, MIDI port watch (L294-302).
- `Step::Surface` creates surface/recorder/plugin search paths (L303-308).
- Boot drains events for mk3/jam/mikro while loading (L194-208).

### Controller choice / scripts

`apps/viewer/src/main.rs`:
- `set_controller_choice()` toggles Deckard vs scripts (L2773-2782).
- `controller_scripts()` only when not Deckard (L2786-2788).
- Hardware prefs include controller layer combo, desktop/hardware theme, LCD, screen driver (L3810-4025).

### Preferences UI

`apps/viewer/src/main.rs` MIDI prefs: `Maschine JAM` and `Maschine Mikro MK3` checkboxes (L3375-3380).

### Frame sync

- MK3: `mk3_sync` (L6515-6539) and `mk3_events` (L6565+).
- Mikro: `self.mikro_sync(ctx, covered)` (L14985,15338); implementation in `mikro_io.rs` (L501).

## 3. Surface/Lua device scripts

### Selection/loading

- `crates/surface/src/sources.rs`: `SHIPPED` embeds Lua files including device manifests/mains/libs (L15-86). `Sources::for_device(user, id)` prefers `devices/<device>/<path>` then `lib/<path>`; user dir overrides shipped (L110-135). Hot-reload by mtime/size stamps (L159-222). `install_require` wires Lua `require` (L230-246).
- `crates/surface/src/device.rs`: `devices(user)` enumerates shipped/user `devices/*/device.lua`, excludes `sources::DEVICE` (MK3 page device) (L90-106). `manifest()` loads `device.lua` table: `name, ports, exclusive, drums, hid` (L108-133). `Device::start()` installs shared deckard API, device API, HID lights/screen for Jam-like HID or Mikro MK3 specifically (L369-404). `poll()` reloads changed user scripts and re-opens if open (L321-338).

### Per-device script files

- `devices/maschine_mikro_mk3`: `device.lua, main.lua, browse.lua, lock_overlay.lua, note_repeat.lua, notes_strip.lua, overlays.lua, plugin.lua, sampling.lua, screen.lua`.
- `devices/maschine_jam`: `device.lua, main.lua`.
- `devices/launchpad_pro_mk3`: `device.lua, main.lua, lib/print.lua`.

### What scripts define

- `device.lua`: manifest metadata (name/ports/exclusive/drums/hid).
- `main.lua`: handler table/functions consumed by `Device::call/get`: `open, close, midi, tick, button, pad, strip, encoder, leds, screen, pads` as applicable.
- `pads()` returns PadMap shape `{velocity,fixed_velocity,[col+(row-1)*8]={group,sound,pitch..., velocity=v}}`.

### Adding a new device script

- Add `crates/surface/lua/devices/<id>/device.lua` and `main.lua` (+ libs).
- Register files in `crates/surface/src/sources.rs` `SHIPPED`.
- If HID special API needed, extend `device.rs::start()` detection. Currently special-cases Mikro MK3 VID/PID or id, else generic HID uses Jam-like lights.
- App side needs IO crate/thread and `App` integration unless purely MIDI and handled by `midi_devices`.

## 4. Crate structure / responsibilities

| Crate | Responsibility | Key public API |
|---|---|---|
| `crates/mikro` (`deckard-mikro`) | Mikro MK3 USB HID protocol: decode inputs, encode LED/screen reports, open device. | `VENDOR, PRODUCT, BUTTONS, has_led, pad_number, Event, Decoder, Mikro::{open,poll,show,dark,write_screen,write,device_strings}, open()`, `leds::{Leds,palette,colour,...}`, `screen::{Screen,WIDTH,HEIGHT,BUFFER_SIZE,packets,...}`. |
| `crates/mk3` (`deckard-mk3`) | Maschine MK3/+ HID+display protocol. | `VENDOR, PRODUCT, MODELS, BUTTONS, Event, Decoder, pad_number`, `leds`, `display`. |
| `crates/jam` (`deckard-jam`) | Maschine JAM HID protocol, LEDs, mapping. | `VENDOR, PRODUCT, Jam::{open,poll,show,show_polling,dark}`, `Decoder, Event, Touch, Leds`, `map`. |
| `crates/surface` (`deckard-surface`) | Deckard controller layer: Lua page/device runtime, view/action model, screen/led rendering, theme/mappings/widgets. | `Surface`, `device::{Device,DeviceManifest,devices,manifest,PadMap,PadNotes,Out,Print,PrintedNote}`, `View/Action`, `sources::SHIPPED/Sources`. |
| `crates/lua-host` (`deckard-lua-host`) | Runs NI Maschine controller scripts with Rust-implemented NI/App/NHLController API; used by `controller.rs` for script-mode MK3/Maschine controllers. | `Host::{new,boot,event,...}`, `Scripts`, `State`, API modules; `api/hw.rs` exposes hardware feature flags by model string. |

Dependency note: `crates/surface/Cargo.toml` depends on `deckard-jam`, `deckard-mk3`, `deckard-mikro`, `deckard-model`.

## 5. Tests / hardware-free patterns

### Existing controller tests

- `apps/viewer/src/mikro_tests.rs`: hardware-free Mikro script/app integration. Creates `App`, sets `mikro_device = Some(Device::new(DEVICE,None))`; drives `app.mikro_events(...)` with synthetic `deckard_mikro::Event`s. Uses `MikroIo::detached()` for route/last_used/keyboard tests.
- `apps/viewer/src/mk3_io.rs` has `#[cfg(test)]` tests (velocity, touch, pending notes, route update).
- `apps/viewer/src/controller_quality_tests.rs`: MK3 group LED same-pass regression via `app.mk3_events`; ignored real-hardware profile test.
- `apps/viewer/src/parity_tests.rs`: compares Deckard surface/controller behavior against NI scripts harness for parity.
- `apps/viewer/src/tests/controller_pages.rs`: large scripted harness tests for controller pages/NI script behavior.
- `crates/mikro/src/lib.rs`, `leds.rs`, `screen.rs`: unit tests for pad numbering, decoder, LED mapping/scaling/flash, screen buffer/primitives/packets/scroll.

### Hardware-free harness patterns

- **Mikro/Jam device-script path**: construct app, install `app.mikro_device/jam_device = Some(deckard_surface::device::Device::new(DEVICE, None))`, call `app.mikro_events/jam_events(...)`. No real IO needed.
- **MK3 script/surface path**: `app.mk3_events(vec![deckard_mk3::Event...], &mut Vec::new())`.
- **IO-thread logic**: pure helpers tested directly (`pad_velocity`, `hit`, `repeat_pressure_velocity`, `coalesced`, `PadFlash`, decoder/LED/screen unit tests).
- **Detached IO handle**: `MikroIo::detached()` for state-only tests.
- **Script/device unit tests**: `deckard_surface::device::Device` can load shipped scripts with `user=None`.

### Not hardware-free / caution

Real HID open timing, USB quirks, macOS shared-open behavior, actual LED brightness/color appearance, screen refresh artifacts, NI agent contention.

## 6. Mikro MK2 knowns / unknowns

### Confirmed from repo

- Branch is `maschine-mikro-mk2`; research/bootstrap only, no MK2 implementation code.
- Menu model list includes MM2: `apps/viewer/src/menu.rs` has `("MM2", "MASCHINE MIKRO MK2")`.
- Lua-host hardware flags already know MM2: `crates/lua-host/src/api/hw.rs` L12-14 sets `rgb` for MM2 (not `color_lut`); `isMikro()` is `model.starts_with("MM")` (L30); `SCREEN_TYPE_MIKRO` includes `MM1, MM2` (L202).
- No MK2 driver crate, no `mikro_mk2_io.rs`, no `crates/mikro_mk2`, no `devices/maschine_mikro_mk2` script dir, no `mikro_mk2_enabled` setting.

### Unknown / must verify on hardware

- USB VID/PID, interfaces/endpoints, descriptors, OS behavior.
- HID report IDs/sizes/layouts for buttons/encoder/pads/strip/touch.
- Pad matrix mapping, pressure range/resolution, event encoding.
- Button bit map/names vs MK3 Mikro.
- Encoder semantics; whether touch strip exists.
- LED report format, addressing, brightness/color model/palette.
- Screen size, pixel format, protocol, refresh; whether it matches MK3 Mikro assumptions.
- NI script/device folder for MM2 and expected semantics.
- Whether Deckard should drive via Deckard surface device script, NI scripts host, or both.
- Settings shape: separate enable flag or generalized Mikro handling; interaction with existing `mikro_enabled` (currently MK3 only).

**Repo observations to treat carefully:** menu/model flags suggest MM2 identity exists in NI-script/controller model world, but actual Deckard hardware IO/script support is absent. Do not assume MK3 Mikro protocol compatibility.
