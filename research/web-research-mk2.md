# Maschine Mikro MK2 - Web research notes

Collected 2026-12-03 from public web/GitHub sources. **Community-reported; verify every detail on real hardware before implementing.** Do not copy proprietary NI code.

## Hardware-confirmed (2026-12-07, real MK2 `17cc:1200`)

See `research/captures/notes-2026-12-07.md` and raw captures in `research/captures/`.

- USB VID/PID/serial confirmed: `17cc:1200`, "Maschine Mikro MK2", serial `F7A928E0`.
- HID report descriptor confirmed: Input `0x01` (32 buttons + 1 byte encoder), Input `0x20` (32x16-bit pad values), Output `0x80` (78x8-bit LEDs), Output `0xe0` (4x16-bit + 256x8-bit display), Feature `0xF8/D0/D8/D9/DA/DB`.
- Button bit map confirmed by physical press/release capture (matches mikrobe/maschine-rs table). Bits 8-10 unused/unobserved.
- Encoder confirmed: 0-15 wrapping value in report `0x01` byte 5.
- Pads confirmed: report `0x20` two 16-value banks, `value=(pad_index<<12)|pressure12`, index layout top-left=row-by-row = 0-3,4-7,8-11,12-15; matches Maschine pad numbering.
- LED/screen writes accepted by device; visual confirmation pending.

## High-confidence community findings (multiple sources agree)

### USB identity

| Field | Value | Sources |
|---|---:|---|
| USB Vendor ID | `0x17CC` (Native Instruments) | mikrobe, rusty-maschine, cabl |
| USB Product ID | `0x1200` (Maschine Mikro MK2) | mikrobe, rusty-maschine, cabl |
| Linux udev | `SUBSYSTEM=="hidraw", ATTRS{idVendor}=="17cc", ATTRS{idProduct}=="1200", MODE="0666"` (also usb rule) | mikrobe |

### HID input reports

#### Report `0x01` - buttons + encoder (6 bytes reported)

| Byte | Content | Sources |
|---:|---|---|
| 0 | `0x01` report ID | mikrobe, rusty-maschine, cabl |
| 1-4 | 32-bit little-endian button bitfield (bit set = pressed) | mikrobe, cabl |
| 5 | Encoder position, 0-15, wraps around | mikrobe, rusty-maschine, cabl |

Button bit map (from mikrobe PROTOCOL.md; rusty-maschine/cabl use similar naming):

| Bit | Button | Bit | Button |
|---:|---|---:|---|
| 0 | SHIFT | 16 | MAIN |
| 1 | ERASE | 17 | ▶ (screen/right) |
| 2 | REC | 18 | ◀ (screen/left) |
| 3 | PLAY | 19 | NAV |
| 4 | GRID | 20 | CONTROL |
| 5 | transport ▶ | 21 | F3 |
| 6 | transport ◀ | 22 | F2 |
| 7 | RESTART | 23 | F1 |
| 11 | encoder push | 24 | MUTE |
| 12 | NOTE REPEAT | 25 | SOLO |
| 13 | SAMPLING | 26 | SELECT |
| 14 | BROWSE | 27 | DUPLICATE |
| 15 | GROUP | 28 | VIEW |
|  |  | 29 | PAD MODE |
|  |  | 30 | PATTERN |
|  |  | 31 | SCENE |

Notes:
- mikrobe notes Ardour's driver lists bits 8-15 and 16-23 in reverse order compared with maschine-rs; mikrobe follows maschine-rs. **Verify on hardware.**
- Bits 8-10 appear unused/unconfirmed in mikrobe table.

#### Report `0x20` - pads

- 16 two-byte pairs `(lo, hi)` after report ID.
- `pad = hi >> 4` (hardware pad index)
- `pressure = ((hi & 0x0F) << 8) | lo` (0-4095, 12-bit)
- Pad index 0 is top-left in mikrobe; indexes run row by row to bottom-right.
- rusty-maschine also parses report 0x20 and emits pad events when pressed/changed; uses threshold 512 in example code.

Pad index to "Maschine pad number" (bottom-left = 1) mapping needs careful verification; mikrobe converts hardware index to bottom-left-based pad number for NOTE mode.

### HID output reports

#### Report `0x80` - LEDs (79 bytes total reported)

- `0x80` followed by 78 brightness bytes (0-127).
- mikrobe layout:

| Offset | LED |
|---:|---|
| 0-7 | F1, F2, F3, CONTROL, NAV, ◀, ▶, MAIN |
| 8-10 | GROUP (R, G, B) |
| 11-29 | BROWSE, SAMPLING, NOTE REPEAT, RESTART, transport ◀, transport ▶, GRID, PLAY, REC, ERASE, SHIFT, SCENE, PATTERN, PAD MODE, VIEW, DUPLICATE, SELECT, SOLO, MUTE |
| 30-77 | 16 pads × RGB, top-left first, row by row |

- rusty-maschine/cabl use similar LED index constants; pads are RGB, many buttons mono, GROUP is RGB.
- cabl has `kMikroMK2_ledsDataSize = 78`.

#### Report `0xE0` - display

- 128×64, 1-bit per pixel, split into 8 pages of 8 rows.
- Each byte is one 8-pixel vertical strip within a page, LSB = top pixel.
- Each report sends two pages: header (9 bytes) + 256 bytes.
- mikrobe header: `E0 00 00 <page 0|2|4|6> 00 80 00 02 00` + 256 bytes (2 pages × 128 columns).
- cabl sends 4 chunks, 2 rows each, same header shape: `0xE0,0x00,0x00,yOffset,0x00,0x80,0x00,0x02,0x00` + 256 bytes.
- rusty-maschine uses same display write pattern.

## Relevant open-source projects

### 1. digitui/mikrobe (Python, MIT)
- URL: https://github.com/digitui/mikrobe
- Stars: 0 (as seen 2026-12-03), updated 2026-11-13. "Maschine Mikro MK2 for Ableton Live, no NI software required."
- Useful files: `bridge/mikrobe.py`, `docs/PROTOCOL.md`, `bridge/99-maschine-mikro-mk2.rules`, `bridge/config.json`.
- What it gives: clear protocol summary, working HID read/write logic, LED layout, display page format, pad pressure handling, velocity curve, boot animation/screen rendering.
- Caveats: user-space bridge for Ableton, not a Deckard integration; verify protocol against hardware.

### 2. timsavage/rusty-maschine (Rust, MIT license not explicitly shown in README snippet; check repo)
- URL: https://github.com/timsavage/rusty-maschine
- Stars: 3, updated 2026-11-25. "Usermode USB HID driver for a Native Instruments Maschine Mikro MK2".
- Useful files: `src/devices/maschine_mikro_mk2.rs`, `src/controller.rs`, `src/events.rs`, `src/gui/display/*`.
- What it gives: Rust HID handling, LED/button/pad constants, display frame send, button/pad report parsing, event abstraction.
- Caveats: early project, "no tests" per README; verify constants on hardware.

### 3. shaduzlabs/cabl (C++, MIT)
- URL: https://github.com/shaduzlabs/cabl
- Files: `src/devices/ni/MaschineMikroMK2.h`, `MaschineMikroMK2.cpp`.
- What it gives: device registration (VID 0x17CC PID 0x1200), LED/button enums, display write pattern, endpoint constants (`kMikroMK2_epDisplay=0x08, epOut=0x01, epInput=0x84`), pad threshold idea.
- Caveats: older framework; verify endpoint/report behavior against current hardware/OS.

### 4. SamL98/NIProtocol (C++)
- URL: https://github.com/SamL98/NIProtocol
- Description: "Applications for interacting with the Native Instruments Maschine 2 application (and Mikro MK2)". 
- Relevance: more about NI software protocol/app interaction than raw HID controller driver. Inspect before relying.

### 5. Ardour Maschine2 / maschine.rs (credited by mikrobe)
- mikrobe README credits "timsavage/maschine-rs (MIT) and Ardour's Maschine2 control surface by Robin Gareus".
- I did not fetch these sources in this pass; follow up for cross-check, especially on button bit ordering discrepancies.

## MIDI/Controller behavior notes (from mikrobe, not raw HID)

Mikrobe translates HID to virtual MIDI for Ableton:
- Pads NOTE mode: channel 1 note on/off, base note configurable (default C1=36).
- Pads CLIP mode: channel 2 notes 0-15.
- Buttons: CC 20+bit on channel 16, 127 pressed / 0 released.
- Encoder: CC 10 on channel 16, relative two's complement.
- Optional aftertouch: poly/channel off by default.
- SysEx feedback protocol is Mikrobe-specific, not NI MK2 native.

**Important:** Native Mikro MK2 in normal USB HID mode is not a class-compliant MIDI pad controller in the same way; it is HID. Any MIDI behavior is bridge/script-defined. Verify whether MK2 has MIDI mode via NI Controller Editor/firmware settings on hardware.

## Risks / verification gaps

- **Button bit ordering**: mikrobe warns Ardour differs from maschine-rs for bits 8-15/16-23. Verify every bit on hardware.
- **Pad index orientation**: hardware index 0 top-left row-by-row reported; confirm physical numbering and Deckard PadMap mapping.
- **Endpoints**: cabl lists display ep 0x08, out ep 0x01, in ep 0x84 - verify actual descriptors on Linux/macOS/Windows.
- **Display semantics**: 128x64 1-bit page format looks consistent across sources; verify init/backlight/contrast if any.
- **LED brightness range**: 0-127 reported. Verify behavior for RGB pads and mono buttons.
- **No touch strip on MK2?** Mikro MK3 has touch strip; MK2 sources show encoder/buttons/pads/display but no obvious strip. Verify physically.
- **License/clean-room**: use these projects as behavioral references only.

## Suggested next web/code follow-ups

- Inspect Ardour Maschine2 source for MK2 mapping/corrections.
- Inspect maschine.rs (timsavage) if public; mikrobe credits it.
- Check linuxmusicians/NI forums for MK2 HID quirks.
- Look up NI Controller Editor MIDI mode docs for MK2 (user manual) - may be useful but not HID protocol.
