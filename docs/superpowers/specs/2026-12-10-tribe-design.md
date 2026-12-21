# Tribe: a drum synth voice with a side-chain partner

2026-12-10

## Intent

Add a new built-in DECKARD instrument, **Tribe**: an analog-modelling drum synth voice
in the manner of Korg's Electribe·R (ER-1 and ER-1mkII). The appeal is how much comes
out of very little: one sine, triangle, square or saw oscillator, one pitch modulator that runs from
slow sweeps up to audio rate, and a decay. Kicks, toms, snares, zaps, bells and noise
all come from the same nine knobs.

On the hardware, two parts can be combined: ring modulation (ER-1) or cross modulation
(ER-1mkII). Tribe gets both from DECKARD's side-chain: any other sound, a second Tribe
or anything else, can be routed in as the partner. The user chose this over a hidden
second oscillator because it opens more than the hardware does: the partner need not
be an oscillator at all.

Tribe also carries three effects from the Electribe family per voice: Low Boost and
the cross-feedback delay (ER-1), and the Decimator (ES-1, EMX-1, ESX-1; the R series
has none, but the user asked for it by name). Added after the first build, at the
user's request: the Grain Shifter (EMX-1, ESX-1).

## Sources

Korg's owner's manuals, read for behaviour (page numbers are the manuals' own):

- ER-1 and ER-1mkII: parts and parameters p.8, p.24-25; delay p.25, p.28; accent p.27.
- ES-1 p.37, EMX-1 p.45, ESX-1 p.55: Decimator.
- EMX-1 p.43, ESX-1 p.53: Grain Shifter.

The manuals give names, ranges and one sentence of behaviour per control. They give no
curves, tapers or block diagram. Everything below that level is the builder's to voice
by ear and is marked so.

Tribe is DECKARD's own instrument with its own name, code and look. It ships no Korg
samples, names no Korg product in the app, and does not copy the panel artwork.

## Goals

- A Tribe voice on a pad makes the range of sounds the ER-1's synth part does, with the
  same controls and ranges.
- Ring Mod and Cross Mod work against a side-chain partner chosen in the app.
- Decimator, Low Boost and Delay are part of the voice.
- Everything a native plug-in gets for free works: knob pages in the app and on the
  MK3, save and load, undo, modulation routes, LFOs, pattern automation, step mod, the
  scope preview.
- A project with Tribe in it stays a valid Maschine project (Maschine shows the
  plug-in as missing and keeps its state), as for Replicant.

## Non-goals

- The ER-1's sampled parts (hi-hats, crash, handclap). DECKARD has hi-hat and cymbal
  synths, and Korg's samples can't be shipped.
- The audio-in parts. (A partner routed to the side-chain and ring-modulated covers
  most of what gating an input did.)
- Motion sequence. Step mod and pattern automation already do this for every knob, and
  for more than one knob per sound.
- The ER-1's sequencer, pattern and song modes, and a kit-wide accent lane (Tribe's
  accent is a knob in the voice, below).
- A custom panel. Tribe uses the generic knob pages.
- The other Electribe effects (reverb, phaser, isolator and so on). DECKARD has its own.

## Anti-goals

- A clone: Korg's name, samples or panel in the app.
- A change that alters how existing projects sound. Side-chains into effect slots must
  behave exactly as they do today.
- Raising a limit in `scripts/file-size-limits.txt`, or adding more than a call or two
  to `crates/engine/src/lib.rs`, `apps/viewer/src/main.rs` or `apps/viewer/src/layout.rs`.

## Approaches

**Where the instrument lives.** Decided by the codebase, not offered as a choice:

- *Native plug-in* (`crates/plugins`, beside Replicant and Plaits). Chosen. One
  registration gives pages, MK3 pages, save/load, modulation and automation, and the
  project stays a Maschine project. Described in `docs/native-plugins.md`.
- *Maschine internal module* (beside Kick, Snare…). Rejected: those are ports of
  Maschine's own classes; a class Maschine doesn't have would break its projects.

**Voice or kit.** The ER-1 is a kit of parts; DECKARD has a Sound per pad.

- *One voice per pad.* Chosen by the user. Each pad has its own mixer strip, effects
  and step mod, as DECKARD's other drum synths do.
- *A kit in one instrument* (four parts on four notes, part-to-part modulation inside).
  Rejected: all parts would share one Sound and one strip.

**Where the ring/cross partner comes from.**

- *Side-chain into the instrument.* Chosen by the user. The engine learns to deliver
  side-chain audio to an instrument slot. Both ring and cross mod work, with any sound
  as the partner. Costs an engine change.
- *A second oscillator hidden in the voice.* Rejected in favour of the side-chain: it
  is self-contained but only ever an oscillator.
- *Ring mod as a separate effect* after Tribe, taking the side-chain in an effect slot.
  Rejected: needs no engine change, but cross mod has to happen inside the oscillator,
  so it would be impossible.

## Design

### Part 1: side-chain into an instrument slot (engine)

Today a side-chain is `(slot, source)` in a Sound's or Group's channel, and the engine
only honours it when the slot is not the instrument (`sidechain_listeners`,
`sound_feeds_sidechain`, `sidechain_index` and the `hears` closure, all in
`crates/engine/src/lib.rs`, each filter on `!x.is_instrument()`). The instrument
plug-in is rendered with `p.process(n, &t)`, with no side-chain.

Change:

- A side-chain entry on a Sound's instrument slot counts when that slot holds a
  plug-in whose `has_sidechain()` is true. It then joins the same source index,
  listener links and render ordering that effect slots use, so the partner sound is
  rendered before the listener in the same block, as for effects.
- The instrument render calls `process_input_sc` with the routed side-chain buffers
  (no audio input, as now), through the slot's `SidechainFilter` (the Side-Chain Input
  page's gain and filter), exactly as an effect's are.
- The tap point and mute rules are unchanged: a sound is tapped before its fader, a
  group after its sounds' faders. So a partner whose fader is pulled down still drives
  Tribe; that is the way to have a partner that modulates but isn't heard. A muted
  partner plays no notes, so it is silent at the tap too (Ring Mod at 100 then
  silences Tribe). No new mute rule for side-chain sources. Say this in the docs.
- Loops (A hears B, B hears A) and a sound hearing itself behave as they do for effects
  today.
- Where it goes: the side-chain helpers this changes (`sidechain_sources`,
  `sidechain_listeners`, `sound_feeds_sidechain`, `sidechain_index`, `effect_slots`
  where it is involved) move out of `lib.rs` into a file of their own under
  `crates/engine/src/` and are changed there; they are being changed, so the move is
  within the rules. `lib.rs` should end no longer than it started. The instrument
  render (`render_sound`) and the pass assignment (`render_pass`, which keys on the
  effect chain listening; a Tribe with no effects has no chain) get the smallest edits
  that call into the new file. Tests go in `crates/engine/src/tests/`.

App: the plug-in view already adds a "Side-Chain Input" page with a Source picker for
any plug-in that reports a side-chain (`apps/viewer/src/layout.rs`, `v.sidechain`), on
the app and the MK3. The builder checks it appears for an instrument slot and fixes
whatever stops it; no new UI is designed. `layout.rs` is 4 lines under its size limit,
so any fix lives in another file.

This is general: any native instrument can now take a side-chain. Hosted VST3/AU/CLAP
instruments with a side-chain bus get it too if that falls out of the same path; if it
needs separate work, leave them as they are and say so.

### Part 2: the voice

One voice, monophonic: a new note restarts it (short declick, builder's call). Stereo
out.

| Knob | Range | Behaviour |
|---|---|---|
| Wave | Sine, Triangle, Square, Saw | The oscillator. Square and Saw are DECKARD's additions: the ER-1 has only the first two. |
| Pitch | 31 Hz – 8.77 kHz (as recorded; the manual says 20 Hz – 12 kHz) | Frequency at the pad's base note (C3). Other notes transpose it by semitones, so Tribe plays chromatically in keyboard mode. Text in Hz. |
| Mod Type | Saw, Square, Triangle, S&H, Noise, Envelope | The pitch modulator's shape, below. |
| Mod Speed | 0.1 Hz – 5 kHz | The modulator's rate; reaches audio rate (FM). Text in Hz. |
| Mod Depth | −100 … 0 … +100 | Amount and direction. At 0, type and speed do nothing. |
| Decay | 0 – 100 | The amp's decay; there is no attack, sustain or release. Note-off is ignored. |
| Level | 0 – 100 | Output level. |
| Pan | L – R | |

Mod types, from the manual's sentences and its one figure (the saw: pitch jumps up by
the depth at the trigger, then falls in repeating ramps):

- **Saw**: the pitch falls cyclically. **Square**: two pitches alternate.
  **Triangle**: rises and falls. **S&H**: a new random pitch each cycle.
- **Noise**: hiss laid over the tone (the snare type). As measured on the hardware, it jitters the oscillator's phase and leaves the pitch alone, and the amount swells and fades as a triangle at Mod Speed.
- Retuned against the user's ER-1 after the first build: depth adds Hz (full depth
  12 kHz) where the first build multiplied (±5 octaves), and Noise is hiss at any speed,
  its amount falling through each cycle of Mod Speed (the manual's "cyclically"),
  where the first build glided between random pitches at 16 times Mod Speed. Both
  are fitted to the user's description of the hardware, not to measurements.
- **Envelope**: one falling sweep from the depth to the base pitch, at a rate set by
  Mod Speed (the kick and tom type).
- The modulator restarts on each note. Negative depth subtracts, and the oscillator idles at 17.6 Hz where the swing is larger than the pitch (measured); Noise and S&H swing both ways whatever the sign (not measured). Pitch and depth work on the square root of the frequency (pitch `(5.59 + 88.05 v^2)^2` Hz, depth adding 94.3 times the knob squared), and the envelope is a straight ramp of that root lasting 6.35 s to 7 ms on its own scale; all fitted to recordings.

Builder's to voice: the knob tapers (pitch and speed are wide exponential ranges), how
far full depth reaches, the decay's time range and curve, the envelope's curve, how
Noise is band-limited, and anti-aliasing at audio-rate modulation. Aim for the ER-1's
character: it should make a convincing kick, tom, snare-ish noise burst and FM bell
from defaults plus a few knobs.

### Accent

The ER-1 has one accent pattern for the kit and an Accent Level knob that widens the
gap between accented and unaccented steps (p.27): at zero both play at the same level;
as it rises, accented steps rise to full and unaccented ones fall to about a quarter
(velocity 30 of 127). It changes level only.

Tribe has an **Accent** knob (0–100) with that curve, chosen by the user over a
kit-wide accent lane in the sequencer (a separate, larger feature). A hit is accented
or not, two levels as on the hardware, by its velocity: a high-velocity hit is
accented. At 0 every hit plays at the same level whatever its velocity.

- Accents are programmed per pad, by the velocity of the steps.
- The knob is an ordinary parameter, so auto-write, pattern automation and step mod
  move it per step like any other: the accent amount can itself be sequenced.
- Default: a moderate amount, so accents are heard on a fresh Tribe.

Builder's call: the velocity at which a hit counts as accented, chosen so a step
entered at DECKARD's default velocity is unaccented and a full-velocity one is
accented; and the exact curve between the manual's end points.

### Part 3: the partner (side-chain)

Tribe reports a side-chain. Two knobs, both 0–100, default 0:

- **Ring Mod**: crossfades the voice toward voice × partner. At 100, as on the ER-1,
  nothing sounds unless both are sounding.
- **Cross Mod**: the partner's audio modulates the oscillator's frequency (the mkII's
  cross modulation), at any depth. The hardware has switches only; knobs are our
  extension so both can be modulated and step-sequenced.

With no side-chain routed both knobs do nothing (Ring Mod must not silence the voice).
The partner is summed to mono for both. Both happen before the effects below.
On the hardware the partner goes silent on its own when cross mod is on; in DECKARD
the partner is a separate Sound and the user mutes or lowers it as they wish.

### Part 4: the effects in the voice

In this order, after the amp: Low Boost → Decimator → Grain → Level and Pan → Delay.
(The manual gives no order; this one keeps the delay tails clean of the decimator.
Builder may argue for another if it sounds better, and must say so.)

- **Low Boost** (0–100): emphasises the low range; near maximum it distorts, as the
  manual says. A low shelf into a soft clipper is the expected shape; builder's to voice.
- **Decimator**, two knobs as on the ES-1/ESX-1, both off at 0:
  - **Decim Freq**: lowers the sampling frequency (sample and hold, no smoothing);
    right is more lo-fi.
  - **Decim Bits**: lowers the bit depth; right is fewer bits.
- **Grain**, two knobs as on the EMX-1/ESX-1's Grain Shifter: it records a very short
  piece of the sound at an interval and repeats it until the next recording.
  - **Grain Speed**: the interval, from the manual's table in 16th-note steps (128
    down to 1/10), following the tempo; raising it also shortens the grain.
  - **Grain Balance** (0–100): plain voice to grains only; off at 0.
  - Not from the manual, which gives no figures or describes a kit-wide effect: the
    grain runs from 100 ms down to 2 ms, a hit restarts the recording so the grain is
    the drum's attack, and each grain's ends are faded so the loop doesn't click.
- **Delay**: a stereo cross-feedback delay (each side feeds back into the other), so a
  panned voice bounces across.
  - **Delay Depth** (0–100): one knob for both delay level and feedback, as on the
    ER-1. 0 is off. Must stay stable at 100.
  - **Delay Time**: 5 ms – 2 s, text in ms.
  - **Delay Sync** (Off/On): with it on, Time picks from the ER-1's sixteen multiples
    of a 16th-note step (1/4, 1/3, 1/2, 2/3, 3/4, 1, 1.33, 1.5, 2, 2.5, 3, 4, 5, 6, 7,
    8), following the project tempo from `Transport`. A time longer than the delay
    line is halved until it fits.
  - Changing the time while it sounds shifts the pitch of the tail, as the manual
    notes of the hardware (no crossfade-jump).
  - The tail keeps ringing after the voice has decayed, and `reset` clears it.

Each Tribe has its own delay (the ER-1 has one for the kit). A shared one is already
there for anyone who wants it: DECKARD's Beat Delay on the group.

### Pages

Three pages of the generic knob layout (sections in brackets):

1. **Voice**: [Oscillator] Wave, Pitch · [Modulation] Mod Type, Mod Speed, Mod Depth ·
   [Amp] Decay, Level, Pan
2. **Partner / Tone**: [Partner] Ring Mod, Cross Mod · [Tone] Low Boost, Decim Freq,
   Decim Bits · [Amp] Accent
3. **Delay**: [Delay] Depth, Time, Sync · [Grain] Speed, Balance

The plug-in view adds the fourth, Side-Chain Input, itself.

Defaults: a plain decaying sine at a tom-like pitch with Mod Type on Envelope and a
moderate positive depth, so a fresh Tribe is a usable drum at once; all effects and
both partner knobs at 0.

`scope: false` for now. The shared preview plays A4 for a second and draws the wave
from 0.3 s in, where a drum has already decayed: Tribe would show a flat line at the
wrong pitch. A per-class preview note and position is a framework change for a later
pull request.

### Where the code goes

- `crates/plugins/src/tribe/`: `mod.rs` (class, parameter ids, pages, the `Engine`
  impl), with the DSP in files of its own (voice and modulator, decimator, delay, low
  boost) and tests in `tests.rs` or per-topic test files. A new 16-byte class id,
  never to change; parameter ids never renumbered.
- `crates/plugins/src/lib.rs`: the `mod` line. `native.rs`: append to `CLASSES`
  (append only; tests rely on `CLASSES[0]`).
- `deckard-plugins` cannot depend on `deckard-engine`, so the decimator and delay are
  written here, not borrowed from `fx/lofi.rs` or `fx/beat_delay.rs`.
- Pictures (`apps/viewer/src/plugin_pictures.rs` and the two PNGs under
  `apps/viewer/assets/plugins/`), made the way the others are.
- Docs: a Tribe section in `docs/native-plugins.md`, the instrument lists in
  `README.md`, and the side-chain change wherever side-chains are documented.

### Testing

- Voice: sounds and decays to silence; in tune at the base note and an octave up; each
  mod type changes the pitch as described (and depth 0 leaves it alone); every knob at
  both extremes is finite and bounded; state round-trips.
- Accent: at 0 a soft and a hard hit are equally loud; raised, the hard hit is louder
  and the soft one quieter than at 0, reaching the manual's end points at 100.
- Partner: with no side-chain, Ring and Cross at 100 leave the output as it was; with
  a partner, Ring at 100 is silent while the partner is silent and Cross changes the
  spectrum.
- Effects: decimator at 0/0 is transparent and reduces distinct levels / holds samples
  when turned; delay repeats at the set time, crosses sides, follows tempo when synced
  and is stable at full depth.
- Engine: a native instrument with a side-chain receives the routed sound's audio in
  the same block; effect-slot side-chains are unchanged (existing tests pass untouched).
- App: Tribe can be added from the "+" menu, and its Side-Chain Input page offers a
  source.
- `mise run lint` and `mise run test` pass.

## Left to the builder

All voicing marked above; the file split inside `tribe/`; the declick; parameter id
numbers; whether hosted plug-in instruments get the side-chain in this change.
