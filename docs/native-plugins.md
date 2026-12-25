# DECKARD's own instruments and effects

DECKARD can run synth engines (and effects) of its own. Each one is saved in the
project as a plug-in, so projects stay valid Maschine projects.

## How they are stored

A native plug-in is a `PluginHost` module, exactly as for a VST3:

- `plugin_id` = `DECKARD:VST3:INSTR:<class id, 32 hex digits>` (`:FX:` for an effect)
- `plugin_name` = the engine's name
- `chunk` = `[u32 1][u32 1][u32 n]` + a `.vstpreset` whose component state is the
  engine's state (`crates/plugins/src/native.rs` gives the format: magic `DKRD`, a
  version, then (parameter id, value) pairs, then the engine's own bytes).

**Checked against Maschine 3:** `maschine-ref plant` writes a project with an unknown
DECKARD plug-in, and `maschine-ref roundtrip` loads it into Maschine's own engine and
saves it again. Maschine reports the plug-in as missing, but it keeps the id, the name
and the state chunk byte for byte. A Replicant project made in DECKARD
(`native_synth_from_the_add_menu`) passes the same round trip. A plug-in Maschine never
ran comes back with an empty 12-byte chunk, which DECKARD loads as the defaults.

The class id is a VST3 class id. The same engine could later be built as a real VST3
with that id, and Maschine would then load it too.

## Writing an engine

1. Make a file next to `crates/plugins/src/replicant.rs` (the worked example).
2. Implement `native::Engine`. It handles sound only: `set_param`, `note_on`/`note_off`,
   `process` (in place: input in the buffers for an effect, silence for an
   instrument), `reset`, and optionally `text` (how a value reads), `control_change`,
   `pitch_bend` (−1..1), and `save`/`load` for data that isn't a parameter.
   The framework keeps parameter values, saves and loads them, does undo through the
   project, and holds notes for the sustain pedal (CC 64).
3. Describe its `Param`s and `Page`s. Values are normalized 0..1. `steps > 0` makes a
   choice, shown as a selector with arrows. A page has up to eight knobs, and a knob can
   start a section heading.
4. Add a `static CLASS: Class` with a new 16-byte `cid` and list it in
   `native::CLASSES`. It then shows up under "+" › Internal (instruments after Audio,
   effects after Maschine's effects).

**Rules for compatibility:** never change a class id. Never reuse a parameter id for
another meaning. New parameters load at their default in old projects, and parameters
you remove are ignored. Bump the state version only when the engine's own bytes
change format.

## Replicant

Replicant is a subtractive synth: two PolyBLEP oscillators (saw, pulse, triangle,
sine), a sub oscillator, noise, and a resonant state-variable filter (LP, BP or HP)
with its own envelope. It also has an amp envelope, an LFO (to pitch and cutoff), and
the mod wheel for vibrato. It plays 16 voices, or Mono (legato with glide), with
stereo spread and analog drift. Oscillator 1 can be a supersaw (after Roland's
JP-8000): Super Voices (Off, 3, 5, 7) stacks detuned copies of its wave, starting at
random phases on each note; Super Detune spreads them (the JP-8000's curve, as measured
by Adam Szabo: gentle for most of the knob, about ±1.8 semitones at full) and Super Mix
sets the side copies against the centre one. Off by default, so older sounds are
unchanged. Its pages are Oscillators, Filter, Amp, Modulation and Super.

## Looper

The Looper is an instrument that records what its Sound hears (the Sound's audio input)
into a loop and plays it back in time with the song, as a tape would. The design is in
`docs/superpowers/specs/2026-12-01-looper-design.md`.

**Start and Stop are for recording only.** The loop sounds while the song plays, at the
song's place (counted from where the loop was made), and is silent while it is stopped.
Start, Stop and Clear are triggers: they act on a press, are never stored, and can be
MIDI-learned like any knob (a foot switch); the notes C3, D3 and E3 press them too.

- With the song stopped, Start records and Stop closes the loop. With **Set Tempo** on
  the loop is taken for 1, 2, 4, 8 or 16 bars, whichever puts the tempo nearest 120, and
  that tempo becomes the project's; the song then starts with the loop. **Bars ÷2** and
  **×2** correct the guess.
- With the song playing, Start and Stop wait for the next bar line.
- Start on a loop dubs onto it: **Overdub** adds, **Replace** overwrites, **Tape** adds
  while what was there fades by **Fade** each time round. **Length** fixes the first
  pass at a number of bars.
- **Speed** (0.5× to 2×) pulls the tape with **Inertia**, **Warble** adds wow and
  flutter, **Monitor** passes the input through, and **Offset** (±50 ms) shifts what is
  recorded against what was heard.

This is phase 1: the Sound's input must be an external input. A Group, another Sound or
the Master as the source is to come.

**For the engine:** the framework gained what the Looper needs and nothing else uses
yet: `Engine::momentary` (a parameter that is a trigger), `Engine::take_request` (the
engine asks the app for a tempo or for the song to start; `apps/viewer/src/looper.rs`
carries them out), and `Engine::looper` with the `loop_*` calls (what its screens show,
and its audio in and out).

**Where the loop is kept:** not in the project. At a save, a loop that is new or has
changed is written as a 32-bit float WAV to `Recordings` beside the project, and the
plug-in's state names the file. A loop's file is never removed by DECKARD: a changed
loop goes to a new file, so a backup of the project still finds the one it names. A
loop in memory is never replaced by a state applied over it (an undo): only Clear
empties it.

## Tribe

Tribe is a drum-synth voice, designed from Korg's owner's manuals for the ER-1 and
ER-1mkII (parts, accent, delay), the ES-1, EMX-1 and ESX-1 (Decimator) and the EMX-1 and ESX-1 (Grain Shifter). It ships
no Korg samples or artwork and shows only the name Tribe. One voice per sound, and
it is monophonic: a new note restarts it, cutting off the hit before it. A sine or
triangle starts at the top of its wave, so the level steps straight to full and each hit opens with a small pop, as measured
on the hardware. Decay runs from 10 ms to 8.6 s (time to fall 60 dB); the top is the
hardware's, measured at 7 dB a second. Note-off is ignored.
It has no scope picture yet.

The voice is one oscillator (sine, triangle, square or saw) at the Pitch knob's frequency for the
pad's base note (C3; other notes transpose it), a pitch modulator, and a decay.
Mod Speed sets the modulator's rate, from 0.03 Hz to 5 kHz (fitted to recordings up to
560 Hz at 74% of the knob; above that it is not measured and holds at 5 kHz from
91%), and Mod Depth its amount and direction (at 0 the type and speed do nothing).

Pitch and depth are fitted to recordings of the hardware, which works on the square
root of the frequency. The Pitch knob at `v` (0 to 1) gives `(5.59 + 88.05 v^2)^2` Hz,
31 Hz to 8.77 kHz, within 0.2% of seven recorded settings. Depth adds to that square
root, by 94.3 times the knob squared: the same depth lifts a 76 Hz drum to 244 Hz and
a 1945 Hz one to 2598 Hz, and full depth takes a 76 Hz drum to about 10.6 kHz. A
negative depth subtracts, and where it would pass below 17.6 Hz the oscillator idles
there until the swing lets go, so a negative envelope on a low drum is a thump, a
gap, then a quick rise to the pitch. The six mod types:

- **Saw:** the pitch jumps to the top of the swing, then falls through the pitch to
  the bottom, in repeating ramps.
- **Square:** the pitch alternates between the top and the bottom.
- **Triangle:** the pitch falls from the top to the bottom and climbs back. These three
  swing both ways about the pitch and start at the top. The triangle is as recorded on
  the hardware; the saw and square are assumed to match it.
- **S&H:** a new random pitch at each cycle of Mod Speed. As recorded, the sign of the
  depth makes no difference: steps fall anywhere from the 17.6 Hz idle (a third or more
  of them) up to the top of the swing, where about a fifth are held.
- **Noise:** hiss laid over the tone (the snare type). The pitch stays where it is:
  the oscillator is read a random distance off its phase at every sample, so the tone
  keeps its pitch and gains a layer of white hiss. Mod Depth sets how much, in either
  direction: at 27% the hiss is well under the tone, at 55% level with it, and near
  full it replaces the tone. The hiss swells and fades as a triangle twice in each
  cycle of Mod Speed, full at the hit and gone a quarter of a cycle later, which is
  heard as a pulsing at slow speeds. All of this is fitted to recordings of the hardware.
- **Envelope:** one falling sweep from the depth to the base pitch (the kick and tom
  type): a straight ramp of the square root of the frequency, so it falls fast at
  first, then eases, and lands on the pitch. Mod Speed sets how long that takes on the
  envelope's own scale, and the knob reads that time when the type is Envelope: 6.35 s
  at the bottom, 2 s at 29% of the knob, 0.35 s at half, 55 ms at 74% and 7 ms at the
  top.

The modulator restarts on each note.

**Level.** Every hit plays at the same level, whatever its velocity. To make some
steps louder than others, move the Level knob per step.

**Partner.** Tribe takes a side-chain. Ring Mod crossfades the voice toward the voice
multiplied by the partner (at 100, nothing sounds unless both do). Cross Mod makes
the partner's audio modulate the oscillator's frequency. Both sum the partner to
mono, both are 0 by default, and with no source chosen both do nothing. Any sound can
be the partner: a second Tribe or anything else. Pick it on the **Side-Chain Input**
page (Source, with gain and filter), the last of Tribe's pages. A partner whose fader
is pulled down still feeds Tribe, which is how to have one that modulates but is not
heard. A muted partner plays no notes, so it feeds nothing, and Ring Mod at 100 then
silences Tribe.

A partner that itself listens to a side-chain (another Tribe with a partner of its
own, or a sound with a side-chained compressor) reaches Tribe only from an earlier pad.
Sounds that listen are played in pad order, so from a later pad such a partner gives
Tribe silence, and Ring Mod at 100 then silences Tribe too. Two Tribes can't be each
other's partner. A partner that listens to nothing works from any pad.

**Effects,** in this order after the voice: Low Boost, Decimator, Grain, Level and Pan, Delay.

- **Low Boost** emphasises the lows and distorts near maximum.
- **Decimator** has Freq (lowers the sample rate, no smoothing) and Bits (lowers the
  bit depth, from 16 bits just above 0 down to 2 at full). Both off at 0.
- **Grain** records a slice of the voice and repeats it, which
  turns a drum into a stutter, a buzz or a held tone, stepping down the drum's tail as
  it decays. It is fitted to a recording of Korg's iElectribe. Speed reads 0 to 127, as
  it does there, and picks one of 15 settings, each a slice length and an interval in
  16th-note steps that follow the project tempo (a slice is at most 4 s):

  | Speed | Slice | Interval |
  |---|---|---|
  | 0-9 | 4 | 16 |
  | 10-17 | 4 | 6 |
  | 18-29 | 2 | 8 |
  | 30-39 | 1 1/2 | 8 |
  | 40-49 | 1 | 4 |
  | 50-59 | 3/4 | 4 |
  | 60-69 | 1/2 | 2 |
  | 70-79 | 3/8 | 2 |
  | 80-89 | 5/16 | 3 |
  | 90-99 | 1/4 | 2 |
  | 100-103 | 1/4 | 1 |
  | 104-107 | 1/6 | 1 |
  | 108-119 | 1/8 | 1 |
  | 120-123 | 1/16 | 1 |
  | 124-127 | 1/32 | 1 |

  The lengths are measured; where one setting gives way to the next is known to about 3
  positions. A cycle lasts two intervals and records twice: at its start, and one slice
  after its middle. A recording is heard as it goes by, then loops until the next. Slices
  are cut on time, not at zero crossings, and each join glides over 5 ms (half the
  slice if that is shorter) from the level the last pass ended on, so it doesn't click. A hit
  starts the cycle again, so the first slice is the start of the drum. Balance
  crossfades from the plain voice (0, off) to slices only (100). Once the drum has
  decayed, a new recording catches silence.
- **Delay** is a stereo delay whose sides feed each other, so a panned voice bounces
  across. Depth sets level and feedback together (0 is off; the feedback is
  soft-limited, so it stays stable at 100). Time runs 5 ms to 2 s, and changing it
  while the tail sounds shifts the tail's pitch. With Sync on, Time picks a multiple of
  a 16th-note step at the project tempo: 1/4, 1/3, 1/2, 2/3, 3/4, 1, 1.33, 1.5, 2,
  2.5, 3, 4, 5, 6, 7 or 8, halved until it fits in 2 s. The tail rings on after the
  voice has decayed.

Its pages are Voice, Tone (Low Boost and the Decimator), Delay (the delay and Grain),
Side-Chain Effects (Ring Mod and Cross Mod), and Side-Chain Input, where their partner
is chosen.

## A plug-in instrument can hear a side-chain

A sound's instrument slot takes a side-chain source when its plug-in reports one
(`Engine::has_sidechain`), as an effect does. The plug-in gets a **Side-Chain Input**
page after its own pages, with Source, Gain and Filter, and the source is rendered
before the sound in the same block. Where the signal is tapped is as for effects: a
sound before its fader, a group after its sounds' faders. So a source with its fader
down still feeds, and a muted source plays no notes, so it feeds nothing. A source
that hears itself, or two that hear each other, behave as they do for effects.

Sounds that listen to a side-chain are played one after another in pad order. A
source that listens to a side-chain itself (a Tribe with a partner, a sound with a
side-chained compressor) is heard only by a sound on a later pad: a sound on an
earlier pad hears silence from it. A source that listens to nothing can be on any pad.

This is not only for DECKARD's own plug-ins. A hosted VST3 or AU instrument with a
side-chain input is fed the same way when a source is routed to its slot, and then
plays live rather than being rendered ahead. That has not been tried with hosted
plug-ins yet. Tribe is the first instrument made to use it.
