# Maschine Mikro MK3 over USB

Reverse-engineered from the hardware and clean-room community implementations (`maschine-mikro-mk3-driver`, `cabl`). Driver: `crates/mikro` (`deckard-mikro`), surface scripts: `crates/surface/lua/devices/maschine_mikro_mk3/`, app integration: `apps/viewer/src/mikro_io.rs`.

No proprietary Native Instruments code or binaries are used.

## Device

VID 0x17CC, PID 0x1700. Unlike the full Maschine MK3, the Mikro MK3 does not feature built-in audio interfaces or secondary bulk display endpoints; all control and display I/O is handled strictly over USB HID.

Under Linux, access to the raw HID device (`/dev/hidraw*`) requires udev permissions (`scripts/linux/50-deckard-maschine-mikro-mk3.rules`).

## Input Report 0x01: Controls (Buttons, Encoder, Touch Strip)

Input report `0x01` delivers control changes across buttons, the rotary push-encoder, and the single touchstrip.

### Button Bitmask (Bytes 1–6)

Bits are mapped as `byte = 1 + n / 8`, `mask = 1 << (n % 8)`.

| Bit | Identifier | Hardware Label |
|---|---|---|
| 0 | `BUTTON_ENCODER_PRESS` | Encoder push |
| 1 | `BUTTON_RESTART` | RESTART |
| 2 | `BUTTON_ERASE` | ERASE |
| 3 | `BUTTON_TAP` | TAP |
| 4 | `BUTTON_FOLLOW` | FOLLOW |
| 5 | `BUTTON_PLAY` | PLAY |
| 6 | `BUTTON_RECORD` | REC |
| 7 | `BUTTON_STOP` | STOP |
| 8 | `BUTTON_SHIFT` | SHIFT |
| 9 | `BUTTON_FIXED_VEL` | FIXED VEL |
| 10 | `BUTTON_PAD_MODE` | PAD MODE |
| 11 | `BUTTON_KEYBOARD` | KEYBOARD |
| 12 | `BUTTON_CHORDS` | CHORDS |
| 13 | `BUTTON_STEP` | STEP |
| 14 | `BUTTON_SCENE` | SCENE |
| 15 | `BUTTON_PATTERN` | PATTERN |
| 16 | `BUTTON_EVENTS` | EVENTS |
| 17 | `BUTTON_VARIATION` | VARIATION |
| 18 | `BUTTON_DUPLICATE` | DUPLICATE |
| 19 | `BUTTON_SELECT` | SELECT |
| 20 | `BUTTON_SOLO` | SOLO |
| 21 | `BUTTON_MUTE` | MUTE |
| 22 | `BUTTON_PITCH` | PITCH |
| 23 | `BUTTON_MOD` | MOD |
| 24 | `BUTTON_PERFORM` | PERFORM |
| 25 | `BUTTON_NOTES` | NOTES |
| 26 | `BUTTON_GROUP` | GROUP |
| 27 | `BUTTON_AUTO` | AUTO |
| 28 | `BUTTON_LOCK` | LOCK |
| 29 | `BUTTON_NOTE_REPEAT` | NOTE REPEAT |
| 30 | `BUTTON_MASCHINE` | MASCHINE logo |
| 31 | `BUTTON_STAR` | FAVORITES / STAR |
| 32 | `BUTTON_PROJECT` | PROJECT |
| 33 | `BUTTON_LEFT` | Page Left (◀) |
| 34 | `BUTTON_RIGHT` | Page Right (▶) |
| 35 | `BUTTON_VOLUME` | VOLUME |
| 36 | `BUTTON_SWING` | SWING |
| 37 | `BUTTON_TEMPO` | TEMPO |
| 38 | `BUTTON_SAMPLING` | SAMPLING |
| 39 | `BUTTON_ENTER` | ENTER / CHECK |
| 40 | `BUTTON_ENCODER_TOUCH`| Encoder cap touch |

### Push Encoder (Byte 7)

Byte 7 holds the relative rotary step count as a signed 4-bit/8-bit delta (`+1` clockwise, `-1` counter-clockwise).

### Touch Strip (Bytes 10–11)

- Byte 10: Touch state (`0x00` = released, `0x01` = touched).
- Byte 11: Position index (`0` to `200`, mapped to `0.0..1.0` in surface scripts).

---

## Input Report 0x02: Pads

Report `0x02` conveys pad hits, releases, and pressure changes.
- Contains 16-pad chunks. Each chunk is 3 bytes encoding pad number (bits) and a 12-bit linear pressure value (`0` to `4095`).
- Hardware pad numbers count 0 to 15 in row-by-row top-to-bottom layout (`0` top-left, `15` bottom-right), converted by `pad_number()` to Deckard's bottom-left-to-top-right indexing (Pad 1 bottom-left, Pad 16 top-right).
- Pressure is passed through the velocity curve math in `apps/viewer/src/mk3_io.rs` (`pad_velocity`), sharing the identical velocity response as the flagship Maschine MK3.

---

## Output Report 0x80: LEDs (81 Bytes)

A single 81-byte HID report updates all LEDs simultaneously (`0x80` prefix followed by 80 data bytes):

| Byte Offset | Hardware Target | Values / Encoding |
|---|---|---|
| Byte 0 | Report ID | `0x80` |
| Bytes 1–39 | Button LEDs (single-color white) | `0x00` (off), `0x09` (backlight), `0x22` (dim), `0x7f` (bright) |
| Bytes 40–55 | Pad LEDs (16 RGB pads) | 7-bit palette index (same palette table as MK3) |
| Bytes 56–80 | Smart Strip LEDs (25 white segments) | `0x00` (off) or `0x7f` (bright) |

---

## Output Report 0xe0: OLED Screen (128×32 Monochrome)

The Mikro MK3 features a 128×32 1-bit monochrome display. The raw framebuffer is 512 bytes:
- 4 vertical chunks (chunk 0 = rows 0–7, chunk 1 = rows 8–15, chunk 2 = rows 16–23, chunk 3 = rows 24–31).
- 128 bytes per chunk. Bit `y % 8` of byte `(y / 8) * 128 + x` corresponds to pixel `(x, y)`.

Framebuffer data is written using two 264-byte HID packets over report `0xe0`:

1. **Upper Half (Rows 0–15, Chunks 0–1, 256 bytes data)**:
   - Header: `[0xe0, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00, 0x02]`
   - Followed by 256 framebuffer bytes for rows 0–15.
2. **Lower Half (Rows 16–31, Chunks 2–3, 256 bytes data)**:
   - Header: `[0xe0, 0x00, 0x00, 0x02, 0x00, 0x80, 0x00, 0x02]`
   - Followed by 256 framebuffer bytes for rows 16–31.
