# Maschine Mikro MK2 - hardware/protocol unknowns

This file lists what must be verified on the real device. **Do not guess protocol details in code.**

## Confirmed from codebase (not hardware-verified for MK2)

- Menu/settings model list includes `MM2` / `MASCHINE MIKRO MK2` (`apps/viewer/src/menu.rs`).
- Lua host feature flags treat MM2 as Mikro with a Mikro screen: `isMikro` is `model.starts_with("MM")`, `SCREEN_TYPE_MIKRO` includes `MM1, MM2`, `hasRGBLEDs` includes MM2, `hasColorLUT` does not include MM2 (`crates/lua-host/src/api/hw.rs`).
- There is no MK2 USB/HID crate, no `apps/viewer/src/mikro_mk2_io.rs` (or equivalent), and no device script directory for MM2 under `crates/surface/lua/devices/`.

## Must verify on hardware

### Identity / USB
- [ ] USB VID/PID for Mikro MK2 (and any variants/revisions).
- [ ] USB interfaces/endpoints used (HID only? separate bulk display like MK3?).
- [ ] Product/serial strings, bInterfaceNumber, report descriptor.
- [ ] Behavior on macOS shared HID, Linux hidraw/libusb, Windows.

### Input
- [ ] HID input report IDs, sizes, and layout.
- [ ] Pad matrix: physical layout, HID index -> pad number mapping, pressure range/resolution, NoteOn/Off/aftertouch encoding.
- [ ] Button bit map and names (compare to MK3 Mikro button names in `crates/mikro/src/lib.rs`).
- [ ] Encoder: relative/absolute, detents, press/touch.
- [ ] Any touch strip/slider? (Mikro MK3 has touch strip; MK2 may differ).

### Output
- [ ] LED output report format, brightness/color model. MK3 Mikro uses report 0x80 with button LEDs, pad palette bytes, touch-strip LEDs; MK2 likely differs.
- [ ] Pad/button LED addressing and color palette/RGB encoding.
- [ ] Screen: size, pixel format, report protocol, refresh. Lua host says `SCREEN_TYPE_MIKRO`; MK3 Mikro is 128x64 1-bit OLED over HID reports 0xe0. Confirm MK2 screen type/resolution/protocol.

### NI script/controller behavior
- [ ] Which NI controller script/device folder corresponds to MM2 in Maschine resources (`Scripts/.../MaschineMikroMK2` or similar)? Capture from installed resources when available.
- [ ] Page/LED/button semantics expected by NI scripts for MM2.
- [ ] Whether Deckard should reuse/adapt MK3 Mikro script or need MK2-specific device script.

### Integration behavior
- [ ] Should MM2 be driven through Deckard's own layer, NI script layer, or both like other controllers?
- [ ] Settings: separate `mikro_mk2_enabled` or generalize mikro handling? Current settings have `mikro_enabled` for Mikro MK3.
- [ ] Controller model selection (`MM2`) already exists in menu; verify boot/controller selection path.

## Suggested first hardware session

1. Record USB descriptors (`lsusb -v`, `hid-recorder`/`usbhid-dump`, macOS/ioreg as needed).
2. Capture raw HID reports for every control (pads, buttons, encoder, any strip/touch).
3. Probe output reports cautiously (LEDs first, then screen) with small test scripts.
4. Compare observed behavior to MK3 Mikro assumptions before writing driver code.
5. Save captures under `research/captures/` (gitignored if large/binary, or summarize in text).
