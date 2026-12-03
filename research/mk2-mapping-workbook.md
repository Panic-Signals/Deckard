# Maschine Mikro MK2 - Mapping workbook

Working document for identifying controls, SHIFT labels, HID events, and screen feedback.  
**Status:** draft from photo OCR + community protocol sources. Verify everything on the real unit.

## Sources used

- User photo: `research/images/mikro-mk2.jpg` (OCR with Tesseract 5.3.4; photo is angled, OCR is imperfect).
- Community HID maps: mikrobe, rusty-maschine, cabl (see `research/web-research-mk2.md`).
- Known MK2 layout conventions (verify).

## Physical controls (expected)

### Top/display area
- 128x64 display (community-reported).
- Main encoder (turn + push) - right of display in most MK2 layouts.
- Display-adjacent buttons: F1, F2, F3, CONTROL, NAV, ◀ (browse left), ▶ (browse right), MAIN (encoder push/enter in some maps; verify).

### Middle/transport
- GROUP (RGB button in community maps), BROWSE, SAMPLING, NOTE REPEAT, RESTART, transport ◀, transport ▶, GRID, PLAY, REC, ERASE, SHIFT.

### Right/performance
- SCENE, PATTERN, PAD MODE, VIEW, DUPLICATE, SELECT, SOLO, MUTE.

### Bottom/main
- 16 velocity/pressure-sensitive pads, 4x4.

## SHIFT secondary labels (OCR-detected, needs visual confirmation)

These were detected by OCR near top/upper areas; positions are approximate. **Confirm against the photo before trusting.**

| OCR text (approx) | Likely meaning | Confidence |
|---|---|---|
| MIDI INSTANCE | SHIFT function / mode label | medium |
| 1 SEMITONE - | pad/note semitone down | medium |
| 12 SEMITONE+ / SEMITORE+ | semitone up | medium (OCR typo) |
| 13 OCTAVE - | octave down | high |
| 14 OCTAVE + | octave up | high |
| MASTER / GROUP | display/context labels | medium |
| KEYBOARD | pad mode | high |
| NOTE REPEAT | pad/button function | high |
| ARP | arpeggiator | medium |
| CHORDS | chords mode | medium |
| PAD LINK | pad link | medium |
| SOLO | solo | high |
| MUTE | mute | high |
| DUPLICATE | duplicate | high |
| SELECT | select | high |
| STEP MODE | step mode | high |
| MODULES | modules | high |
| SAVE | save | medium |
| TAP | tap tempo | medium |
| BROWSE | browse | high |
| SAMPLING | sampling | high |
| EVENTS | events | medium |
| STEP < / STEP > | step navigation | medium |
| 13 MASTER 14 GROUP 15 SOUND 16 VIEW | likely pad/F-key SHIFT targets | medium |
| COUNT IN | count-in | medium |
| CHOKE | choke groups / pad choke | medium |
| PLAY | play | high |

> OCR missed/mangled many labels. Use the photo as the authority.

## Community-reported HID button bits (verify on hardware)

From mikrobe PROTOCOL.md (report 0x01, 4-byte LE bitfield + encoder byte):

| Bit | Name | Bit | Name |
|---:|---|---:|---|
| 0 | SHIFT | 16 | MAIN |
| 1 | ERASE | 17 | arrow_right |
| 2 | REC | 18 | arrow_left |
| 3 | PLAY | 19 | NAV |
| 4 | GRID | 20 | CONTROL |
| 5 | transport_right | 21 | F3 |
| 6 | transport_left | 22 | F2 |
| 7 | RESTART | 23 | F1 |
| 11 | encoder_push | 24 | MUTE |
| 12 | NOTE_REPEAT | 25 | SOLO |
| 13 | SAMPLING | 26 | SELECT |
| 14 | BROWSE | 27 | DUPLICATE |
| 15 | GROUP | 28 | VIEW |
|  |  | 29 | PAD_MODE |
|  |  | 30 | PATTERN |
|  |  | 31 | SCENE |

**Caution:** mikrobe notes Ardour differs from maschine-rs for bits 8-15 and 16-23 ordering. Verify every bit.

## Capture sequence (when hardware arrives)

Do this with a raw HID logger (hid-recorder/usbhid-dump) and a notes file open.

### Pass A - Identity
1. Plug in controller. Record VID/PID, descriptors, interface/endpoint list.
2. Save `research/captures/01-descriptors.txt`.

### Pass B - Buttons (no SHIFT)
3. Press and release each physical button once, in a fixed order. Say/name the button out loud in notes.
4. Record report ID, byte, bit, pressed/released.
5. Save as `research/captures/02-buttons.tsv`.

Suggested order: SHIFT, ERASE, REC, PLAY, GRID, TRANSPORT_L, TRANSPORT_R, RESTART, ENCODER_PUSH, NOTE_REPEAT, SAMPLING, BROWSE, GROUP, MAIN, ARROW_L, ARROW_R, NAV, CONTROL, F3, F2, F1, MUTE, SOLO, SELECT, DUPLICATE, VIEW, PAD_MODE, PATTERN, SCENE.

### Pass C - SHIFT labels/functions
6. Hold SHIFT, press each button that has a SHIFT label, release, release SHIFT. Record both events.
7. Map SHIFT+button to the printed secondary label.
8. Save as `research/captures/03-shift-labels.tsv`.

### Pass D - Encoder and pads
9. Turn encoder slowly CW 10 detents, CCW 10 detents. Record value wrap (0-15 reported).
10. Press encoder push.
11. Hit each pad lightly, medium, hard; note physical pad number and position.
12. Record pad index, pressure range, on/off threshold behavior.
13. Save as `research/captures/04-encoder-pads.tsv`.

### Pass E - LEDs
14. Send minimal test reports to light one control at a time (after report format verified).
15. Record LED index, color/brightness behavior.
16. Save as `research/captures/05-leds.md`.

### Pass F - Screen
17. Send known display test pattern (all on, all off, border, text).
18. Confirm page order, byte orientation, pixel bit order.
19. Save as `research/captures/06-screen.md`.

## Workbook template

| Physical control | Printed label | SHIFT label | HID report/bit/index | LED index | Deckard action | Verified |
|---|---|---|---|---|---|---|
| top button row 1 | F1 | ? | ? | ? | ? | no |
| ... |  |  |  |  |  |  |

## Notes for Deckard integration

- Confirm whether MK2 has touch strip (MK3 Mikro does; MK2 community sources don't clearly show one).
- Confirm encoder press is separate from MAIN/enter in HID reports.
- Confirm GROUP is RGB LED; others appear mono except pads.
- Keep a "raw HID monitor" debug view in dev builds to speed up mapping.
