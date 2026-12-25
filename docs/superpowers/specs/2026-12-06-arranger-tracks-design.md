# Arranger tracks, stage 1: audio clips on Sound rows

## Intent

DECKARD's Song view (the Arranger) follows Maschine: one lane per Group, holding the
section's pattern or pattern clips. Audio can only live inside a pattern, as the Audio
plug-in's loop, so it starts where its pattern starts and always loops.

The user wants to finish whole tracks in DECKARD the way they would in a DAW: record a
full performance with several tracks armed (audio and MIDI together), see every track
as its own row, move and edit the material freely along the song, mix it, and export
one file for release. Export already exists (File ▸ Export Audio renders the Song
through the master chain). What is missing is everything before it.

This is the first of four stages. It adds the thing the others stand on: a row per
Sound in the Song view, holding audio clips that can sit anywhere on the timeline, and
an engine that plays them.

The stages, each its own design and pull request:

1. **This one:** Sound rows with audio clips, placed and edited by hand.
2. Arming several Sounds and recording audio and MIDI together, onto these rows in the
   Song view and into patterns in the Ideas view.
3. Editing polish: fades, clip gain, crossfades, MIDI clips on rows.
4. Automation along the timeline.

## Goals

- In the Song view, a Group can be opened to show a row for each of its Sounds.
- A Sound's row holds audio clips: a stretch of an audio file, at any song position.
- Audio files and recorded takes can be dropped onto a row.
- A clip can be moved (along its row, to another Sound's row, to another Group's),
  trimmed at either end, split, duplicated and deleted, each with undo.
- With the Song playing, each clip is heard through its Sound's effects, level, pan,
  sends, mute and solo, and comes out of Export Audio and of stems.
- Clips are saved in the project and come back when it is opened in DECKARD.

## Non-goals (later stages, or not at all)

- Arming and recording (stage 2).
- Fade handles, clip gain, crossfades, MIDI clips on rows (stage 3).
- Automation lanes (stage 4).
- Time-stretching a clip to follow the tempo ("warping").
- Anything on the MK3, the JAM or the Launchpad.
- Changing how sections, scenes, patterns or pattern clips work.

## Anti-goals

- An existing project must look and sound exactly as it does now until someone opens a
  Group's rows and puts a clip on one.
- A project with audio clips must still open in Maschine. Maschine won't play them,
  and that is accepted, but nothing else in the project may be harmed.
- No edit may lose audio the user recorded or dropped in: clip edits never delete or
  rewrite files.

## Constraints

- Projects are Maschine project files. DECKARD's own data goes in `deckard:` fields in
  the document tree while open and in the DECKARD block when saved
  (`docs/deckard-block.md`, `crates/doc/src/block.rs`). Maschine opens such a project,
  ignores the block, and **drops it if it saves the project again**. So a project
  saved from Maschine loses its audio clips. This is the same for LFOs and the mod
  matrix today; the manual must say it.
- `AGENTS.md`: `apps/viewer/src/layout.rs` has about 35 lines of room, `main.rs` and
  `crates/engine/src/lib.rs` are near their limits. New code goes in new files;
  dispatcher arms are one call; no new fields on `App` or `Engine` where a feature's
  own struct can hold the state (say so in the pull request if one is unavoidable);
  tests in their own files.
- Nothing may allocate, lock or read a file on the audio thread.

## Approaches

Three were considered for the whole project.

- **A. Tracks beside the Maschine song (chosen).** Sound rows with free clips are
  added to the Song view; sections, scenes and patterns stay. Old projects and Maschine
  compatibility are untouched and it ships in stages. The cost is two ways of
  arranging side by side, which needs a rule for how they combine (below: they add).
- **B. Replace the Arranger's model** with tracks and clips only, converting songs on
  open. Cleanest and closest to a DAW, but the largest rewrite, converted songs no
  longer work in Maschine, and nothing ships until all of it does.
- **C. Stretch what exists:** a recorded take becomes a long pattern clip on the
  Group's lane. Least work, but audio still can't have its own row or start
  mid-pattern, so it doesn't give "move audio anywhere".

The user chose A.

## The design

Names: to the user these are **audio clips**. In code they are **regions**, because
`Clip` already means a pattern clip on a Group's lane.

### What a region is

A region belongs to a Sound and has:

| | |
|---|---|
| `position` | where it starts in the song, in ticks (960 a quarter note) |
| `sample` | the audio file |
| `start` | the first frame of the file it plays |
| `frames` | how many frames it plays |

A region plays its audio at the file's own speed and pitch (resampled to the device's
rate if they differ). Its start is fixed to a song position; how far it reaches along
the timeline follows from its duration and the tempo. If the tempo changes, the
region starts on the same beat and ends on a different one. Scenes with their own
tempo are allowed for: the region's end on screen and in the engine comes from the
same tick-to-time mapping the engine already has.

Any Sound may have regions, whatever its instrument. They are heard **in addition to**
what the Sound's instrument plays from patterns: both go into the Sound's channel
ahead of its effects.

Regions on one row may overlap. Where they do, the one that starts later is heard and
the earlier one is cut off there. Nothing is trimmed or deleted in the data, so moving
the later one away brings the earlier one's audio back.

Regions play only when the Song plays (the engine's Arrangement mode). In the Ideas
view (a scene or a pattern playing) they are silent. The song is as long as its
sections or the end of its last region or pattern clip, whichever is later.

### Where regions are stored

- In the model: a list on `Sound`, sorted by position.
- In the open document: one `deckard:` text field on the Sound's object, as the mod
  matrix's routes are (`crates/doc/src/mod_routes.rs`), so regions move, copy, paste
  and undo with their Sound with no index fix-ups.
- In the saved file: a new section at the end of the DECKARD block, with the block's
  version raised by one, and `docs/deckard-block.md` updated.
- Sound, Group and preset files don't carry regions (they carry none of DECKARD's
  fields today).

**When a Sound's contents are replaced.** Regions are the Sound's material, as its
notes are, so they follow what notes do today:

- Loading a Sound or a preset onto a Sound keeps its regions.
- Loading a Group keeps each Sound's regions, except with + PATTERNS, which replaces
  the Group's patterns and removes its regions too.
- Reset Sound removes its regions, as it removes its notes. The files stay, and it
  undoes.

**The file's path.** A file inside the project's folder is stored relative to that
folder; any other file by its absolute path. A relative path is looked for beside the
project. When a project is saved to a different folder, the files its regions name by
relative path are copied to the same relative place beside the new project (existing
files are left alone), so the saved copy is complete. This is new: Maschine's own
sample references are absolute, and stay as they are.

A region whose file can't be found is drawn hatched with the file's name and is
silent. The status line says so once when the project is opened.

### Playing them

A new source in the engine, in its own file, with one per Sound that has regions. It
is built where the engine is built (off the audio thread), with each region's sample
already decoded and its start and end already worked out in output frames from the
song's tempo map.

Each block it adds the audio of the region under the song's position into the Sound's
buffer at the point the interface input is added today (`render_sound`, before the
effects chain).

**Timing.** A region is tied to the song at one point only, its start. Once it is
sounding it plays on at the file's own speed, whatever the tempo does: a tempo change
by hand, a scene's tempo, or DECKARD following Link or MIDI clock, where the tempo
moves a little every block. It never jumps to keep up. Its place in the file is worked
out afresh from the song's position (at the tempo then) only when the song's position
itself jumps: Play, a seek, the song's loop coming round, a jump to a section. So the
source keeps, for the region sounding, where its read head is, and nothing else.

- A 5 ms fade at every region start and end, and whenever the read head is placed afresh,
  so there are no clicks.
- A Sound that has only regions (no instrument, no input, no effects) must still be
  run and mixed.
- It must sound the same whether or not the Sound is being rendered ahead; how that is
  achieved is the builder's choice.
- The engine's sample preloading must find regions' files.

Samples are decoded whole into memory, as all samples are today. A five-minute stereo
take is about 115 MB at 48 kHz. That is accepted for this stage and noted as a known
limit; playing long files from disk is later work.

### Export

Export runs the same engine, so regions are in the result. Two things need care:

- Exporting a range of sections must play the regions that fall in the range, at the
  right place, including one that starts before the range and reaches into it.
- A Sound with regions and nothing else counts as having sound, so it is offered as a
  stem.
- A region reaching past the end of the range is cut there.

Pattern clips look to be misplaced in a range export today (`export::playing` cuts the
sections but leaves `Group::clips` at their whole-song positions; read, not run). That
is not changed here, so existing exports stay as they are. It is to be checked and, if
real, fixed in a pull request of its own.

### The Song view

- Each Group's header gets a disclosure triangle. Opened, the Group's Sounds are
  listed under it, one row each, with the Sound's name and colour in the left column.
  Rows are taller than a Group's (about 40 px) so a waveform reads. Which Groups are
  open is kept for the session, not saved.
- A closed Group's lane shows a thin strip wherever any of its Sounds has a region,
  so audio is never invisible.
- The view's row positions come from one place (today `g * ROW` is written out four
  times in `layout/song.rs`); everything that draws or hit-tests a row uses it.
- A region is drawn as a block in its Sound's colour with its file's name and its
  waveform. Waveform peaks are computed off the UI thread and cached, as the pattern
  editor's loop waveforms are.

**Putting audio on a row**

- Drop an audio file from the Browser or from Finder onto a Sound's row.
- Drop a recorded take (the Sampling page's drag) onto a row.
- The new region starts where it was dropped and plays the whole file.

**Editing**

| | |
|---|---|
| Drag the body | Move along the row, or to any other Sound's row in any open Group |
| Drag either edge | Trim: the start edge moves `position` and `start` together, so the audio stays where it was in the song |
| Split | At the song's play position, or from the right-click menu at the pointer |
| Duplicate | A copy straight after the region |
| Delete | Removes the region; the file stays |
| Click | Selects it; a selected region takes the keyboard commands |

Moves and trims snap to bars, as pattern clips do in this view, with a modifier key to
place freely. Shortcuts and the right-click menu follow the pattern clips' (the
builder matches what `clips_ui.rs` and `song_menus.rs` do, and adds Split).

Every edit is one undo step with a label ("Move Audio Clip", "Split Audio Clip", …).

## Left to the builder

- The text encoding of the `deckard:` field and the block section.
- The exact row heights, colours and waveform drawing, within the app's theme.
- Which modifier key frees snapping, and the Split shortcut, chosen so they don't
  clash with existing ones.
- How render-ahead and the region source work together.
- File and type names, within `AGENTS.md`.

## How it will be checked

- Model and document: regions round-trip through the field and through a saved
  project; undo and redo; a Sound moved, copied or deleted takes its regions; Load
  Sound, Load Group and Reset Sound do what is said above; Save As
  to another folder copies relative files.
- Engine: a region is heard at its position and nowhere else; it goes through the
  Sound's effects and mute; a seek into the middle of one plays from the right frame;
  a song loop replays it; a later region cuts an earlier one; a different tempo moves
  its end and not its start; a tempo that changes while it sounds (by hand, and
  following a clock) leaves its audio unbroken; Ideas modes are silent; the export has it, including for
  a range of sections.
- Song view: a Group opens to its Sounds; a dropped file makes a region; move, trim,
  split, duplicate and delete each do what the table says and undo.
- An existing project with no regions renders bit-for-bit as before.
- The manual gets a section (the Song view's audio clips, and that Maschine drops them
  on save), with screenshots.
