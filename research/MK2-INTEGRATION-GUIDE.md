# Maschine Mikro MK2 - Integration Guide

Single reference for preparing, capturing, and implementing Mikro MK2 support in Deckard. **Do not guess protocol details in code; verify on hardware and record evidence.**

## 1. Ground rules

- **Capture first, code second.** Every USB/HID constant, report layout, pad index, LED value, and screen protocol must be backed by a capture or verified hardware test.
- **Clean-room implementation.** Do not copy NI proprietary code or decompiled NI binaries. Community projects are useful as behavioral leads; record URLs and compare observed behavior on real hardware.
- **Keep changes isolated.** Use `maschine-mikro-mk2` branch. Put raw captures in `research/captures/` (gitignored by default).
- **Test without hardware where possible.** Report parsing/encoding, settings round-trips, and script/device behavior should have fixture-based tests.

## 2. What we already know (repo-confirmed)

- MM2 model exists in UI/model list: `apps/viewer/src/menu.rs` (`MM2`, `MASCHINE MIKRO MK2`).
- Lua host already has MM2 flags: `crates/lua-host/src/api/hw.rs` - `isMikro` (`MM*`), `hasRGBLEDs` includes MM2, `hasColorLUT` does not include MM2, `SCREEN_TYPE_MIKRO` includes `MM1,MM2`.
- No MK2 Deckard hardware support yet: no MK2 HID crate, no app IO module, no surface device script dir, no MK2 setting.
- Closest template: Mikro MK3 path (`crates/mikro`, `apps/viewer/src/mikro_io.rs`, `crates/surface/lua/devices/maschine_mikro_mk3`, `crates/surface/src/device.rs`, `crates/surface/src/sources.rs`).

## 3. First hardware session checklist

### 3.1 Identify the device safely

```bash
# Linux
lsusb
lsusb -vd <vid:pid>
dmesg -w   # while plugging in
# Record: VID, PID, interfaces, endpoints, HID report descriptors
```

Tools to consider:
- `hid-recorder` / `hid-decode` (hid-tools)
- `usbhid-dump`
- `wireshark` with usbmon (Linux) or USBPcap (Windows)
- macOS: `ioreg -p IOUSB -l -w 0`, PacketLogger if needed

Save outputs to `research/captures/` as text/markdown summaries.

### 3.2 Capture inputs

For every control, record raw HID reports and note:
- report ID, length, changed bytes
- physical control used
- expected value/range/direction

Controls to cover:
- all 16 pads: press, release, pressure/aftertouch, corners/velocity range
- every button
- encoder rotate left/right, press, touch (if present)
- touch strip/slider (if present)
- transport/nav/shift combos if relevant

### 3.3 Capture outputs

Start with harmless LEDs, then screen:
- identify LED/output report IDs and sizes
- test one LED/button/pad at a time
- record brightness/color encoding
- capture screen init/update packets and pixel format

**Caution:** send only small, understood reports. Avoid random writes.

### 3.4 Document findings

Create/update:
- `research/captures/<date>-capture-notes.md`
- `docs/mikro-mk2-usb.md` (once verified)
- fixture files for parser/encoder tests

For each report, document:
- direction (in/out/feature)
- report ID
- total length
- byte/bit map
- value ranges
- example raw hex

## 4. Expected code touchpoints

| Area | Likely files |
|---|---|
| HID driver crate | `crates/mikro_mk2/Cargo.toml`, `crates/mikro_mk2/src/{lib,leds,screen}.rs` (name TBD) |
| Workspace deps | `Cargo.toml`, `apps/viewer/Cargo.toml`, possibly `crates/surface/Cargo.toml` |
| Surface scripts | `crates/surface/lua/devices/maschine_mikro_mk2/{device.lua,main.lua,...}` |
| Surface wiring | `crates/surface/src/sources.rs`, `crates/surface/src/device.rs` |
| App IO | `apps/viewer/src/mikro_mk2_io.rs`, `apps/viewer/src/main.rs`, `apps/viewer/src/boot.rs` |
| Settings/UI | `apps/viewer/src/settings.rs`, `apps/viewer/src/main.rs` prefs |
| Model/controller flags | `apps/viewer/src/menu.rs` (MM2 already present), `crates/lua-host/src/api/hw.rs` (verify) |
| Tests | `crates/mikro_mk2` unit tests, `apps/viewer/src/mikro_mk2_tests.rs`, settings tests |
| Docs/rules | `docs/mikro-mk2-usb.md`, `scripts/linux/50-deckard-maschine-mikro-mk2.rules` |

## 5. Implementation order

1. Verify protocol on hardware.
2. Build driver crate with fixture-based decode/encode tests.
3. Add surface device script + sources/device wiring.
4. Add app IO thread and sync/event handling.
5. Add settings/UI/model wiring.
6. Add hardware-free tests, then manual hardware checklist.
7. Document verified protocol and user-facing behavior.

## 6. Validation checklist

- [ ] Device detected and opens without interfering badly with other apps.
- [ ] All buttons/encoder/pads emit correct events.
- [ ] Pad velocity/pressure mapping matches hardware.
- [ ] LEDs update correctly; no stuck LEDs on exit/disable.
- [ ] Screen renders correctly if present; refresh rate acceptable.
- [ ] No frame-blocking in GUI thread (IO on dedicated thread).
- [ ] `mise run lint` passes.
- [ ] `mise run test` passes.
- [ ] New lines have patch coverage >= 70%.
- [ ] Manual hardware checklist completed on Linux/macOS/Windows as available.

## 7. When you get stuck

- Compare observed reports to `crates/mikro` (MK3 Mikro) only as a structural reference, not as truth.
- Check community projects for behavioral hints, then confirm on hardware.
- If protocol differs significantly, prefer a separate MK2 crate/module over forcing MK3 compatibility.
- Keep a short "known good" capture log so regressions can be debugged.
