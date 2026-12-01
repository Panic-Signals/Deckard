# Looper: design

A new DECKARD instrument that records what its Sound hears into a loop, played back
like a tape. Not in Maschine.

## Why

To loop live playing hands-free, with a foot controller: mostly guitar and bass through
an interface input, and also DECKARD's own sound (a Group being jammed on the pads, or
the whole mix) so a beat performed live can be looped and overdubbed. The loop should be
playable as an instrument in itself: slowed, sped up, warbled, left to decay.

## Goals

- Start and Stop that a MIDI foot switch can drive (through MIDI learn).
- Three ways a new pass meets the loop: **Overdub** (added), **Replace** (overwrites),
  **Tape** (added, with what was there fading each time round).
- The first pass can set the loop's length, and the project's tempo from it.
- Tape behaviour for speed: a Speed knob with inertia, and Warble. Speed can be
  modulated from the mod matrix.
- The loop shows as a waveform that can be dragged to another Sound.
- It looks like a cassette, its reels turning with the loop, in the mixer and on the
  MK3's screens alike.
- Input is whatever the Sound's own audio input is set to. No side-chain.

## Non-goals (this design)

- Several loops or layers in one Looper, or undo of the last pass.
- Reverse, half-speed buttons, or time-stretching (speed always moves the pitch).
- Changing how any other instrument takes input.

## Anti-goals

- Clicks at the loop point or when a pass starts or ends.
- A digital jump when Speed is turned: it must glide.
- Recording the Looper's own output back into itself when it listens to the Master
  or its own Group.
- A project Maschine can no longer open. (It will report the plug-in missing, as for
  DECKARD's other instruments, and keep its state.)

## Approaches considered

1. **One of DECKARD's own instruments** (`docs/native-plugins.md`): a `native::Engine`
   listed in `native::CLASSES`. Parameters, MIDI learn, MK3 pages, undo and storage in
   the project come from the framework. **Chosen.**
2. **A recording mode of the Audio plug-in.** It plays loops in time already, but a take
   is a finished file that it time-stretches: overdubbing into it live and tape speed
   both go against it.
3. **An effect in the chain.** Loops whatever passes through, but can't be played or
   triggered as an instrument, and the Sound's input setting already chooses the source.

## What it does

### Controls

Parameters (normalized, as the framework has them). Ids are permanent once shipped.

| Parameter | Kind | Meaning |
|---|---|---|
| Start | trigger | see the states below |
| Stop | trigger | see the states below |
| Clear | trigger | empties the loop; back to Empty |
| Mode | choice | Overdub, Replace, Tape |
| Length | choice | Free, 1, 2, 4, 8, 16 bars |
| Fade | 0..1 | Tape only: how much of the old loop is left after one time round |
| Speed | bipolar | 0.5× .. 2×, 1× at centre; pitch follows |
| Inertia | 0..1 | how slowly the loop comes to a new Speed |
| Warble | 0..1 | depth of the wow and flutter |
| Set Tempo | on/off | the first pass sets the project's tempo |
| Bars | ÷2, ×2 triggers | halve or double the bar count the loop is taken to be |
| Monitor | on/off | the input is heard through the Looper |
| Offset | ±50 ms | trims where a dub lands (see Latency) |
| Level | 0..1 | the loop's playback level |

A trigger fires when its value rises past one half, so a momentary foot switch (127 on
the press, 0 on the release) fires once a press, and the framework's own MIDI learn
needs no change. Triggers also fire from notes on the Looper's Sound, so pads and
patterns can drive it: C3 Start, D3 Stop, E3 Clear (the builder may choose the notes,
and should show them in the editor).

### States

```
Empty ──Start──▶ Recording ──Stop──▶ Playing ──Start──▶ Dubbing ──Stop──▶ Playing
                     │                  │  ▲
                     └─Start─▶ Dubbing  │  └──Start── Stopped ◀──Stop── Playing
```

- **Recording** is the first pass. With Length = Free, Stop (or Start) closes the loop
  at that moment. With Length = N bars, the loop closes by itself after N bars and goes
  on in Dubbing.
- **Dubbing** writes the input into the loop as the Mode says, while the loop plays.
- **Stopped** keeps the loop; Start plays it from its beginning.
- Clear works in any state.
- **Start while Dubbing** ends the dub (back to Playing), so one switch on Start alone
  can record, close the loop and punch in and out.
- **Stop during a first pass with Length = N bars** stops writing; the loop is still N
  bars long (silent after that point) and plays.
- **A Free first pass that fills the buffer** closes there.
- **A press that waits for a bar line** (song playing) arms: the light blinks until the
  bar line. The same button pressed again before it disarms.

### The three modes

- **Overdub:** loop += input.
- **Replace:** loop = input, crossfaded in and out over a few milliseconds.
- **Tape:** as Overdub, and while dubbing, what the write head passes is first
  multiplied by Fade's gain. Fade is set per time round, so the same setting sounds
  the same for a short loop and a long one. At Fade = 1 Tape is Overdub.

The loop is stereo, 32-bit float, at the engine's sample rate. Longest loop: 16 bars at
the slowest tempo it may be taken for, and no less than two minutes; the buffer is
allocated up front, never on the audio thread.

### Timing and tempo

- **Song stopped, Set Tempo on, Length = Free:** the loop's length sets the tempo. The
  loop is taken to be 1, 2, 4, 8 or 16 bars of the project's time signature, whichever
  gives the tempo nearest 120 BPM (nearest in ratio, so 85 to 170 BPM comes out). The
  project's tempo is set to it. Bars ÷2 and ×2 change the count and re-set the tempo.
- **Song playing:** the pass starts and ends on a bar line (the press waits for the
  next one), the loop is a whole number of bars, and the tempo is left alone.
- **Length = N bars with the song stopped:** N bars at the project's tempo.
- The loop remembers the tempo it was made at. At Speed = 1× its playback rate is
  project tempo ÷ loop tempo, so it stays in time if the tempo changes, pitch moving
  with it as tape would. While the song plays and Speed is 1×, the loop's place follows
  the song position; once Speed is moved it runs free, and it comes back to the song's
  place at the next loop start after Speed returns to 1×.
- **The song's transport and an existing loop** (author's call):
  - Stopping the song does not stop or silence the loop: it goes on, running free, as a
    pedal beside the song would. Only Stop and Clear end it. (Today a song stop reaches
    an engine as `Engine::reset`; the Looper must be able to tell the two apart, so the
    framework needs that distinction.)
  - Starting the song restarts a whole-bar loop from the place the song position gives,
    with a short crossfade. Jumps in the song do the same.
  - A loop that is not a whole number of bars (Free, Set Tempo off, song stopped) never
    follows the song position: it always runs free.
- **Bars ÷2 and ×2** act only on a loop that set the tempo (Free with Set Tempo on).
  For any other loop they do nothing.
- **Latency** (author's call): a dub is written earlier by the input and output latency
  the audio device reports, where it reports them, plus an **Offset** parameter
  (±50 ms, default 0) to trim by ear.

### Tape speed

- The playback rate glides to its target with Inertia (a one-pole on the rate, from
  about 20 ms at 0 to about 2 s at 1), so turning Speed pulls the pitch up or down.
- Warble adds to the rate: a slow wow (about 0.5 Hz) and a faster flutter (about 6 Hz),
  each slightly irregular (their own rates wander), up to about ±3 % at full.
- Reading is interpolated (cubic at least). Writing while the rate is not 1× writes at
  the read head's place, so a dub lands where it was heard.
- Speed is an ordinary parameter, so the mod matrix reaches it as it does any
  plug-in parameter.

### Input

The Looper listens through `Engine::input` with `InputSource::Sound`, as Zhora does:
the Sound's own audio input. Today the engine feeds only external inputs that way
(`AudioSource::Ext`), and the channel page offers only those.

**Phase 1** uses that as it is: guitar, bass, a microphone.

**Phase 2** adds the internal sources for a Sound that holds a Looper: another Sound,
a Group, the Master (`AudioSource::Sound / Group / Master`, already in the model and
read from projects). The channel page offers them for a Looper's Sound, and the engine
feeds them:

- The tap is what that Sound or Group put out in the previous block (one block late;
  the Looper writes that much earlier to make up for it).
- Another Sound or Group is tapped after its effects and fader: what it sends on.
- **Master** and the Looper's **own Group** are taken without the Looper's own Sound in
  them, and before that bus's own effects, so the loop never records itself.
- Two Loopers listening to each other (both on the Master, say), or a Looper whose
  output reaches its source through a send, do record each other. That is accepted and
  said in the manual, not blocked.

Phase 2 is a second pull request, after Phase 1 is merged.

## The waveform and dragging it

The Looper's editor (where the Sampler's and the synths' editors are) shows the loop's
waveform with its play head, the state, and the bar count and tempo it was taken for.
Dragging the waveform onto another Sound gives that Sound the loop as an audio file, as
dropping a file from the browser does. The Looper keeps its loop.

## The cassette

Where the mixer shows the plug-in, the Looper is drawn as a cassette, and the MK3's
screens show the same drawing over its knobs (the MK3's pictures are drawn in Rust:
DEVELOPMENT.md, "The MK3's pictures"). One drawing routine serves both, so they can't drift
apart.

- **The reels turn with the loop:** one turn a bar at 1×, faster and slower with Speed,
  wavering with Warble, gliding with Inertia, still when Stopped or Empty. They show the
  rate the loop is really playing at, not the knob.
- **The tape moves across:** the left reel's pack shrinks and the right one's grows over
  one time round the loop, then starts over.
- **The state shows on it:** a red light while Recording or Dubbing, the label carrying
  the bar count and tempo ("4 bars · 120.00"), blank when Empty.
- The cassette is the Looper's face in the mixer. The waveform, for dragging, stays in
  the editor below.

The engine reports what the drawing needs (state, place in the loop, current rate) the
way `readout` does; nothing is read from the audio thread directly.

## Storage

Parameters are stored by the framework. The loop's audio is not put in the project:
it is written as a WAV where the project keeps its recordings (see `Recordings` in
`apps/viewer/src/main.rs`), and the engine's saved state holds its name, length, bar
count and tempo. A project opened without the file opens with an empty Looper and
says so.

- The file is written when the project is saved (and with its backups), off the audio
  thread, under a new name each time the loop has changed; the one it replaces is
  removed once the save has succeeded. So a saved project always opens with the loop it
  was saved with, and a loop never saved is lost with the session.
- Dragging the loop to another Sound writes that Sound its own copy. Later passes on
  the Looper don't change it.
- Clear empties the loop in memory; the file goes at the next save.
- When the project's state is applied again with the same loop named (an undo of
  something else), the loop in memory is kept: nothing reloads during a performance.

## What the framework needs

The `native::Engine` trait has no way yet for an engine to ask the app for something.
The Looper needs two:

- "set the project's tempo to X" (taken up by the app as `Act::SetTempo` is, so it is
  undoable and follows the same rules as the header);
- "the loop changed: here is its audio to store", and the reverse on load.

Add these as the trait's existing reports are (`readout`, `changed`, `take_changed`):
polled by the app, nothing called from the audio thread.

## Where the code goes

- `crates/plugins/src/looper.rs`: the engine and its `CLASS`; tests in
  `crates/plugins/src/looper_tests.rs`.
- Phase 2's routing in its own file in `crates/engine/src`, not in `lib.rs`.
- The editor in its own file under `apps/viewer/src/layout/strip/`.
- AGENTS.md's rules apply: no tests inline in `main.rs` or `lib.rs`, no raised limits.

## Tests the builder must have

All without audio hardware, driving the engine with buffers:

- every state transition in the diagram, and Clear from each state;
- Overdub sums, Replace overwrites, Tape leaves Fade's share after one time round;
- no step larger than the signal's own at the loop point or at a pass's edges;
- the tempo guess: 8 s → 4 bars at 120; 13 s → 8 bars at about 147.7; 2 s → 1 bar at 120;
- a trigger fires once per rise, and not on the fall;
- Speed moved from 1× to 2× reaches it gradually, and the rate never jumps;
- with the song playing, a pass starts and ends on bar lines;
- the cassette's reel angle advances a turn a bar at 1× and stays put when Stopped;
- Phase 2: a Looper listening to the Master records the other Sounds and not itself.

## Left to the builder

The class id; parameter ids and page layout; the exact glide and warble curves within
the ranges given; the editor's and the cassette's look within what is said above; file
naming; the note numbers for triggers.

## Manual

This is a feature Maschine doesn't have, so it needs a chapter section in the DECKARD
manual when the pull request is opened.
