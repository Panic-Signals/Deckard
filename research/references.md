# References

## Codebase references (confirmed)

### Existing Mikro MK3 implementation
- `apps/viewer/src/mikro_io.rs` - USB/HID IO thread, shared state, event/pending/route/LED/screen plumbing.
- `apps/viewer/src/boot.rs` - startup drains/ticks mikro.
- `apps/viewer/src/main.rs` - app fields and mikro event handling (search `mikro`).
- `apps/viewer/src/settings.rs` - `mikro_enabled` setting.
- `crates/mikro/` - `deckard-mikro` HID driver crate (VID 0x17cc, PID 0x1700, report 0x01 input, 0x02 pads, 0x80 LEDs, 0xe0 screen).
- `crates/surface/lua/devices/maschine_mikro_mk3/` - device Lua script/resources.
- `apps/viewer/src/mikro_tests.rs` - hardware-free app-side tests.

### Other controller references
- MK3: `apps/viewer/src/mk3_io.rs`, `crates/mk3/`, `crates/surface/lua/devices/...` (check device dirs).
- Jam: `apps/viewer/src/jam_io.rs`, `crates/jam/`, `crates/surface/lua/devices/maschine_jam/`.
- MIDI/generic: `apps/viewer/src/midi_ports.rs`, `apps/viewer/src/remote/`.

### Model/controller selection
- `apps/viewer/src/menu.rs` - `MODELS` includes `MM2` / `MASCHINE MIKRO MK2`.
- `apps/viewer/src/settings.rs` - controller choice, `mikro_enabled`, brightness/model handling.
- `crates/lua-host/src/api/hw.rs` - MM2 flags: `SCREEN_TYPE_MIKRO`, `hasRGBLEDs` includes MM2, `isMikro` by `MM*`.

## External leads (to verify)

> These are starting points, not authoritative specs. Verify everything on hardware.

- NI Maschine Mikro MK2 is an older Mikro generation (pre-MK3). Expect different USB PID/protocol than MK3 Mikro.
- Community HID reverse-engineering projects for NI controllers may exist; confirm license/clean-room constraints before using. Deckard's MK3 Mikro driver header says "No Native Instruments code."
- Linux tools for capture: `lsusb -v`, `usbhid-dump`, `hid-recorder` (hid-tools), `evtest` (if exposed), Wireshark USBPcap/usbmon.

## Docs to create after hardware arrives

- `docs/mikro-mk2-usb.md` (or equivalent) with verified descriptors, report maps, and test captures.
- Capture summaries in `research/captures/`.
