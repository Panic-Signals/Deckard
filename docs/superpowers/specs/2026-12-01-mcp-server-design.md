# MCP server in DECKARD: design

2026-12-01

## Intent

Josh wants to talk to an AI (Claude Code, Claude Desktop or any other MCP client) about
the project open in DECKARD and have it make real edits while the app is open, playing
or stopped. His examples:

- "Create a track with a delay and a compressor so it sounds like X style." The AI asks
  which group to put it in when that isn't clear.
- "Take pattern A, copy it, and add a fill at the end so it sounds like X style."
- "Take the bass I recorded, in that key, and change it into a dub-style bass."
- "Export everything so I can open it in Ableton Live."

The musical judgment (what a dub bass is, which compressor settings suit a style, when
to ask a question) belongs to the model in the client. DECKARD's part is to give it
tools that read the open project, change it and export it.

His stated aim for the server as a whole: "It should be able to have all the features
and make changes similar to a user with the software." So the end state is that an AI
can do through the server what a person can do in the app. That is far more than one
piece of work, so it is built in rounds (below). This document designs the base and
round 1; each later round gets its own short design.

### Rounds

1. **The base, and notes, patterns, built-in instruments and effects, mixer,
   transport, undo, export.** This document. It covers the track, the fill and the
   export examples, and the bass example when the bass is recorded notes, which Josh
   says is the most likely case.
2. **Audio and samples.** Slicing a recorded take or sample and spreading the slices
   over pads (the app's own chop and slices-to-pads features), loading samples and
   presets from the library, Sampler and zone settings. This covers the bass example
   when the bass is recorded audio.
3. **The other synths.** Reading and setting the knobs of Replicant, Plaits, Zhora and
   hosted plug-ins.
4. **The rest of the app**, in whatever order Josh wants it: scenes, sections and
   clips, modulation and LFOs, macros, sampling and recording, song tracing once it is
   defined.

The rule that makes this reach "all the features": a tool never has logic of its own
for changing the project. It calls the function the UI calls for the same action.
Covering a feature is then a matter of adding its tool.

## Goals

- A switch in Preferences starts an MCP server inside the running app.
- Every edit made through it appears in the app at once, is heard at once if the
  project is playing, and is undone with the app's ordinary Undo.
- The tools cover: reading the project, notes, patterns, groups, internal instruments
  and effects and their knobs, mixer values, tempo, transport, undo and redo, and
  export of audio stems and MIDI.
- Adding a tool later is one entry in a table and one function.

## Non-goals (round 1)

Most of these are later rounds, not things the server will never do.

- Song tracing. Josh raised it; what he means by it is not settled. Round 4.
- Reworking recorded audio (slicing, chopping to pads). Round 2. In round 1 the AI
  sees that a sound holds audio and says it can't change it yet.
- Writing an Ableton Live set (`.als`). "Open in Live" means a folder of audio stems
  and MIDI files at the project tempo.
- Setting the parameters of hosted VST3/AU plug-ins. They can be added to a chain at
  their default state, no more.
- Loading samples or presets from the browser's library.
- A chat box inside DECKARD. The user types in their MCP client.
- A helper program for clients that can only launch a command (stdio). It can be added
  later as a relay to the same endpoint.
- Opening, saving or closing projects.

## Anti-goals

- An edit that Undo doesn't take back, or that takes more than one Undo per tool call.
- A request that stalls audio or the UI. Tool calls do the same work a click does.
- A listener that is on without the user having switched it on, or that another
  machine or a web page can reach.
- New code in `apps/viewer/src/main.rs` beyond the few one-line calls and the one field
  named below. The file is 77 lines under its size limit.

## Constraints

- The open project is `Rc<RefCell<Document>>` on the UI thread. Plug-ins are only
  created there too. So every tool call runs on the UI thread.
- AGENTS.md, "Where code goes": feature code and state in the feature's own files,
  tests in `<topic>_tests.rs`, no raised limits in `scripts/file-size-limits.txt`.
- Tasks run through mise.

## Approaches

1. **Server inside DECKARD, reached by URL (chosen).** A thread in the app listens on
   127.0.0.1 and speaks MCP over HTTP. Requests are queued and run on the UI thread.
   One piece; edits are live, audible and undoable. Josh picked this.
2. **The same, plus a helper program** the client launches, relaying to the app. Works
   with clients that can't connect to a URL, but two pieces to ship. Claude Code and
   Claude Desktop both take a URL. Left for later; nothing here blocks it.
3. **A separate program editing the `.mxprj` on disk.** Rejected: nothing changes in
   the open app, nothing is heard, nothing is undoable.

For the tool surface: about fifteen typed tools (chosen, my call) rather than one
scripting tool. Typed tools are easier for a model to call correctly and to test.

## How it works

```
MCP client ──HTTP POST /mcp──▶ listener thread ──channel──▶ UI thread (App::mcp_poll)
            ◀──JSON response── (waits for reply) ◀─reply──   runs the tool on Document/App
```

### The protocol crate: `crates/mcp` (`deckard-mcp`)

Knows MCP and HTTP, nothing about DECKARD's project.

- Listens on `127.0.0.1:<port>`; one endpoint, `POST /mcp`, MCP's Streamable HTTP
  transport with plain JSON responses (no SSE stream; `GET /mcp` answers 405).
- Handles `initialize`, `notifications/initialized`, `ping`, `tools/list` itself.
  Check the current MCP specification for the protocol version to announce and the
  exact shapes; don't write them from memory.
- For `tools/call`, sends `Request { tool: String, args: serde_json::Value, reply:
  Sender<Result<Value, String>> }` down an `mpsc` channel, calls a wake function the
  app gave it (`egui::Context::request_repaint`), and waits for the reply, up to a
  time limit (30 s; export has its own, below). An `Err` becomes an MCP tool result
  with `isError: true` and the message as text, so the model can read and correct.
- Rejects any request whose `Origin` header is present and isn't a localhost origin
  (so a web page can't reach it).
- The tool table (name, description, JSON schema) is passed in by the app, so the
  crate has no list of its own.
- `initialize` returns `instructions` text supplied by the app (below).
- HTTP: `tiny_http` (small, synchronous, no async runtime). My call; a hand-written
  listener over `std::net` is acceptable if the dependency is unwelcome.
- Stopping: dropping the server closes the listener and ends the thread.

Tests in the crate: protocol round trips against a fake handler (initialize, list,
call, error result, bad Origin, unknown tool, malformed JSON).

### The app side: `apps/viewer/src/mcp.rs` and `apps/viewer/src/mcp_tools.rs`

- `pub struct Mcp { server: Option<deckard_mcp::Server>, requests: Receiver<Request>,
  export: Option<…> }`: the feature's state. `App` gets one field, `mcp: Mcp`.
- `impl App { pub fn mcp_poll(&mut self, ctx) }`: starts or stops the server to match
  the setting, then drains the channel and runs each request. It must run every frame
  whether or not the window is visible: `App::background` runs only while the window
  is hidden (`App::logic` returns early otherwise), so `mcp_poll` is called from
  `logic` before that early return, or from both `background` and the visible frame's
  path. One line at each call site.
- `main.rs` also gets the `mod` lines and one line in `fn preferences` calling the
  section's drawing function, which lives in `mcp.rs`.
- `mcp_tools.rs`: the tool table and one function per tool, each taking `&mut App` and
  the arguments and returning `Result<Value, String>`. Each calls the same `Document`
  or `App` function the UI calls for that action, so undo, the engine taking up the
  change and the controller displays all follow as they do for a click.
- After a successful edit the status line reads what was done, e.g. `MCP: Add
  Compressor`, so the user sees what the AI changed.
- With no project open, every tool but `get_project` returns the error "no project is
  open".

Tests in `apps/viewer/src/mcp_tests.rs`, calling the tool functions on an `App` built
the way the existing tests build one: each edit tool changes the project as expected,
one `undo` restores it, bad indices return errors and change nothing.

### Preferences

A new section, "AI control (MCP)":

```
[x] Let AI assistants control DECKARD (MCP server)
    Port  [ 7391 ]
    http://127.0.0.1:7391/mcp                          [Copy]
    claude mcp add --transport http deckard http://127.0.0.1:7391/mcp   [Copy]
```

Off by default. Two settings saved with the others: on/off and port. If the port is
taken, the section shows the error and the server stays off. No access token in this
version (my call): the listener is local only, off by default, and anything running
as the user can already edit their project files.

### Addressing and units

- Groups, sounds, patterns, scenes and chain slots are addressed by 0-based index, as
  in the code. `get_project` gives each one's index beside its name and its label in
  the app ("A1", "Pattern 3"), so the model can map what the user says.
- A chain is `{"group": g, "sound": s}`, `{"group": g}` or `"master"`.
- Note positions and lengths are in ticks, 960 per quarter note; `get_project` states
  that, the time signature and the tempo.
- Pitch is a MIDI note number; velocity 1–127; probability 0–100.
- Internal effect and instrument knobs are set by field name with the stored value
  (mostly 0..1). `get_chain` returns, per knob: page, label, field, stored value and
  the text the app shows for it ("-18.0 dB"), from `module_ui`'s pages, so the model
  can set a value, read the text back and adjust.
- Level is stored 0..1 with 0.75 = 0 dB; pan −1..1.

### Tools

Read:

| Tool | Returns |
|---|---|
| `get_project` | Name, tempo, time signature, ticks per quarter; groups (name, label, level, pan, mute, group chain summary) with their sounds (name, level, pan, mute, chain summary: module names); each group's patterns (name, length, note count); scenes and which pattern each group plays; sections; what is focused in the app (group, sound, pattern, scene); transport state |
| `get_notes` | A pattern's notes: sound, position, length, pitch, velocity, probability. Optional sound filter |
| `get_chain` | A chain's slots: module, name, active, knobs as above |
| `list_modules` | What can be added: internal effects, internal instruments, DECKARD's own plug-ins and scanned plug-ins (name and kind) |

Edit (each one undo step):

| Tool | Does |
|---|---|
| `add_group` | New group, optional name; returns its index |
| `rename` | A group, sound, pattern or scene |
| `add_pattern` | New empty pattern in a group, optional name and length |
| `duplicate_pattern` | Copy of a pattern in the same group, optional name; returns its index |
| `set_pattern_length` | In ticks |
| `edit_notes` | In one pattern: `remove` (notes as read), `add` (notes), and optionally `clear: {sound?, from?, to?}` to remove everything in a range first. One step |
| `assign_pattern` | Which pattern a group plays in a scene (or none) |
| `add_module` | An effect, instrument or plug-in by name into a chain at a position (default: end; instruments first). Returns the slot index |
| `remove_module` | A slot of a chain |
| `set_module` | A slot's knobs `{field: value, …}` and/or `active`; returns the knobs' new display text |
| `set_mixer` | Level, pan, mute of a group or sound |
| `set_tempo` | BPM |

Other:

| Tool | Does |
|---|---|
| `transport` | `play` (`pattern`, `scene` or `song`) or `stop` |
| `undo` / `redo` | The app's own; returns the label of the step undone or redone |
| `export` | `kind`: `audio` (source `master`, `groups` or `sounds`) or `midi`; `range`; optional folder (default: the app's export folder). Uses the existing export code. The call waits for the render to finish (limit 10 minutes) and returns the files written and any warnings |

Export details (my calls):

- `range` is `song` (the whole arrangement) or `{"scene": n}`. Default: `song` when
  the project has sections, otherwise the focused scene. It does not follow whichever
  view the app is showing; the tool sets the range itself.
- Audio and MIDI exported with the same range start at the same point, so they line
  up when dropped into Live at bar 1.
- MIDI is one type 1 file with a track per sound, as `App::export_song_midi` writes
  today. Live opens it as one track per sound.
- The result carries warnings as text: the existing one about Zhora parts being left
  out of offline export, and one naming any scene in the range that has its own
  tempo, since the stems then don't sit at a single tempo.

Own plug-ins (my call): Replicant, Plaits and Zhora can be added to a chain at their
default state, like hosted plug-ins, but their knobs can't be read or set in this
version. They are stored as plug-in state, not as fields, and need a second parameter
path. Instruments the AI can shape in this version are BassSynth, PolySynth and the
drum synths. `get_chain` says so for such a slot (`"knobs": null, "note": "…"`).

Audio and key (my calls): `get_project` and `get_notes` report when a pattern or sound
holds recorded audio takes (name and length), so the model can say it can't rework
audio rather than find no notes. No key is reported; the model works it out from the
notes.

"Create a track" in Josh's words is, in tools: pick or add a group, `add_module` an
instrument on a free sound, `add_module` the effects, `set_module` their knobs,
`edit_notes` if notes are wanted.

### Instructions sent to the client

Short text returned from `initialize`, covering: call `get_project` first; when the
user doesn't say which group, sound or pattern, use what is focused if that is
plainly what they mean, otherwise ask them; prefer duplicating a pattern to
overwriting one unless told to change it in place; each tool call is one Undo step;
ticks per quarter.

### Errors

Tool functions return the `Document`'s own error strings ("an instrument can't go
after an effect") unchanged. Out-of-range indices, unknown module names (with the
nearest matches listed) and unknown knob fields (with the valid ones listed) are
errors that change nothing.

## Documentation

A section in DEVELOPMENT.md ("MCP server"): how it is wired, how to add a tool, how to
try it with `curl` and with Claude Code. Whether the user manual needs a page is asked
when the pull request is written.

## Left to the builder

- Exact JSON schemas and wording of tool descriptions.
- How `get_chain` gets a knob's display text out of `module_ui` without drawing.
- Whether `export` reuses `App::start_export` with temporary settings or calls
  `export::plan`/`export::start` directly.
- The split of `mcp_tools.rs` into more files if it nears the size limit.
- Build order. Suggested: the crate with a fake handler; the app wiring and
  `get_project`; read tools; edit tools; transport and undo; export; Preferences;
  docs.

## Later

Rounds 2 to 4 above, plus a stdio helper and Live set export if wanted.
