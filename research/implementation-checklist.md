# Mikro MK2 implementation checklist

Ordered by dependency. Items marked **(HW verify)** require real MK2 hardware. Line numbers are snapshots from the initial scan.

## Phase 0 - Research / prep (now)

- [x] Create `research/` on `maschine-mikro-mk2` branch.
- [x] Map existing Mikro MK3/MK3/Jam integration points (`research/codebase-map.md`).
- [ ] Confirm MK2 USB VID/PID, descriptors, HID reports. **(HW verify)**
- [ ] Capture button/pad/encoder/screen/LED behavior. **(HW verify)**
- [ ] Identify NI MM2 controller script/device resources used by Maschine. **(HW verify / resources)**
- [ ] Decide naming: crate `deckard-mikro-mk2` vs extending `deckard-mikro`; device id `maschine_mikro_mk2`; settings key.
- [ ] Decide integration model: Deckard surface device script only, NI script host support, or both.

## Phase 1 - HID driver crate

Reference: `crates/mikro` (`deckard-mikro`, MK3 Mikro).

- [ ] Add `crates/mikro_mk2/` (or chosen name) with `Cargo.toml`, `src/lib.rs`, `src/leds.rs`, `src/screen.rs` as needed by verified protocol.
- [ ] Implement verified protocol: `open`, `Decoder`, `Event`, device handle, LED frame, screen frame.
- [ ] Add unit tests for report parsing/encoding with captured fixtures (no hardware needed).
- [ ] Add crate to workspace `Cargo.toml` and relevant crate dependencies.
- [ ] Document verified protocol in `docs/mikro-mk2-usb.md`.

## Phase 2 - Surface/device script

Reference: `crates/surface/lua/devices/maschine_mikro_mk3/`, `crates/surface/src/sources.rs`, `crates/surface/src/device.rs`.

- [ ] Add device Lua files under `crates/surface/lua/devices/maschine_mikro_mk2/` (start minimal: `device.lua`, `main.lua`, then feature files as needed).
- [ ] Register embedded sources in `crates/surface/src/sources.rs` `SHIPPED`.
- [ ] Add device detection/manifest handling in `crates/surface/src/device.rs` (currently special-cases Mikro MK3 by id/VID/PID at ~L395). Prefer clean device-kind dispatch keyed by manifest/hid/id.
- [ ] Ensure `pad_map_of` / output contracts match app expectations.
- [ ] Add hardware-free surface tests similar to `crates/surface/src/mikro_tests.rs`.

## Phase 3 - App IO integration

Reference: `apps/viewer/src/mikro_io.rs`, `apps/viewer/src/boot.rs`, `apps/viewer/src/main.rs`, `apps/viewer/src/settings.rs`.

- [ ] Add `apps/viewer/src/mikro_mk2_io.rs` (or generalize Mikro IO) with USB thread, Shared state, event queue, pending notes, LED/screen seq, close/shutdown.
- [ ] Wire into `App` struct, boot, event drain, settings enable/disable, output route, repaint/context (`main.rs`, `boot.rs`).
- [ ] Handle pad events, button/encoder events, and script-produced outputs.
- [ ] Add Preferences UI toggle and status/error reporting.

## Phase 4 - Settings / model / controller layer

Reference: `apps/viewer/src/menu.rs`, `apps/viewer/src/settings.rs`, `crates/lua-host/src/api/hw.rs`, `apps/viewer/src/controller.rs`.

- [ ] Confirm MM2 model entry is sufficient (`menu.rs` already has MM2). Add any missing model wiring.
- [ ] Decide setting key: `mikro_mk2_enabled` vs reuse/generalize `mikro_enabled`; keep backward compatibility.
- [ ] Verify lua-host MM2 feature flags against real behavior (RGB, color LUT, screen type, joycoder/encoder). `hw.rs` already marks MM2 as Mikro, RGB, `SCREEN_TYPE_MIKRO`, not color LUT.
- [ ] Ensure controller layer/script selection can target MM2 if needed. Avoid exposing broken selection.

## Phase 5 - Tests

- [ ] Unit tests for HID report parsing/encoding with captured fixtures.
- [ ] Surface script tests (device loads, button/pad events, lights/screen outputs).
- [ ] App-side hardware-free tests like `apps/viewer/src/mikro_tests.rs`.
- [ ] Settings round-trip tests.
- [ ] Boot/sync behavior tests with mocked device presence where practical.
- [ ] Manual hardware test checklist in `research/` once device arrives.

## Phase 6 - Docs / polish

- [ ] Add `docs/mikro-mk2-usb.md` with verified protocol/captures summary.
- [ ] Add Linux udev rule `scripts/linux/50-deckard-maschine-mikro-mk2.rules` if needed.
- [ ] Update user-facing docs/preferences/help if needed.
- [ ] Add changelog/PR summary with tested hardware.

## Key risks / watchouts

- **MK3 Mikro code reuse**: MK2 may differ significantly (protocol, screen, LEDs). Avoid over-sharing until protocol is known.
- **Naming collision**: `mikro_enabled` currently means Mikro MK3; naming must be unambiguous.
- **device.rs special casing**: currently special-cases Mikro MK3 by id/VID/PID; adding MK2 should be a clean dispatch, not more ad-hoc conditionals.
- **NI script model vs Deckard HID support**: MM2 already appears in model/menu/lua-host flags, but actual Deckard hardware IO/script support is absent.
- **Screen assumptions**: don't assume 128x32 1-bit MK3 Mikro screen layout/protocol.
- **Protocol constants**: all report constants and mappings must be capture-backed.
