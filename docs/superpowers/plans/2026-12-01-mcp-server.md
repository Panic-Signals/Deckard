# MCP Server (Round 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** An MCP server inside the running DECKARD app, switched on in Preferences, through which an AI client reads, edits and exports the open project with live, undoable changes.

**Architecture:** A new crate, `crates/mcp` (`deckard-mcp`), speaks MCP over HTTP on 127.0.0.1 and knows nothing about projects; it hands each `tools/call` to the app over a channel and waits for the reply. The app drains that channel once per frame on the UI thread (`App::mcp_poll`) and runs the tool, which calls the same `Document`/`App` function the UI calls.

**Tech Stack:** Rust 2024, `tiny_http`, `serde_json`, `std::sync::mpsc`, egui/eframe (existing).

**Spec:** `docs/superpowers/specs/2026-12-01-mcp-server-design.md`. Read it first; this plan argues from it.

## Global Constraints

- Run everything through mise: `mise run build`, `mise run test`, `mise run lint`. Never bare `cargo`.
- Work on a branch named `mcp-server`, not `main`.
- `apps/viewer/src/main.rs` gets only: `mod mcp; mod mcp_tools; #[cfg(test)] mod mcp_tests;`, one field `mcp: mcp::Mcp` on `App`, one-line calls to `mcp_poll`, and one line in `fn preferences`. It is 77 lines under its limit. Do not raise any limit in `scripts/file-size-limits.txt`.
- No test inline in `main.rs` or a crate's `lib.rs`. Tests go in `<topic>_tests.rs` beside the code.
- Don't move or reformat code you aren't changing.
- The listener binds `127.0.0.1` only. Off by default. Default port `7391`.
- Every edit tool is exactly one undo step and calls the function the UI calls; a tool has no project-changing logic of its own.
- A tool that returns `Err` has changed nothing.
- Indices are 0-based. Ticks: 960 per quarter note (`PPQ`). Pitch 0–127, velocity 1–127, probability 0–100. Level 0..1 (0.75 = 0 dB), pan −1..1.
- A chain argument is `{"group": g, "sound": s}`, `{"group": g}` or `"master"`.
- Protocol shapes and the protocol version string come from the current MCP specification (modelcontextprotocol.io, "Lifecycle", "Transports: Streamable HTTP", "Tools"). Read it; don't write them from memory.
- Commit messages end with the repository's attribution line if the session supplies one.

## Review Focus

1. **A tool call arrives while the project is being replaced or none is open** (New, Open, Close while a request is queued). Expected: the request is answered with the error `no project is open` or runs against the new project; never a panic or a hang. Test in Task 3.
2. **`edit_notes` with bad notes**: negative position, position at or past the pattern's length, pitch outside 0–127, a `remove` note that isn't in the pattern. Expected: an error naming the bad note, and the pattern unchanged. Test in Task 5.
3. **`set_module` with a non-finite or out-of-range value, or an unknown field.** Expected: non-finite is an error; out-of-range is clamped to the knob's range; unknown field is an error listing the valid fields; on error nothing changes. Test in Task 6.
4. **A second `export` while one is running** (from the tool or the Export panel). Expected: the error `an export is already running`; the running one is untouched. Test in Task 8.
5. **A malformed or oversized HTTP request**: invalid JSON, a body over 4 MB, a non-localhost `Origin`, a JSON-RPC batch array. Expected: a JSON-RPC parse error / HTTP 413 / HTTP 403 / an invalid-request error respectively; the server keeps serving. Test in Task 2.
6. **The client gives up before the UI thread answers** (reply receiver dropped). Expected: the tool still runs once, the failed reply send is ignored. Test in Task 3.

---

## File structure

| File | Responsibility |
|---|---|
| `crates/mcp/Cargo.toml`, `crates/mcp/src/lib.rs` | Public types and re-exports only |
| `crates/mcp/src/protocol.rs` | JSON-RPC and MCP message handling as pure functions |
| `crates/mcp/src/http.rs` | The listener thread, `Origin` check, size cap, the channel to the app |
| `crates/mcp/src/protocol_tests.rs`, `crates/mcp/src/http_tests.rs` | Tests |
| `apps/viewer/src/mcp.rs` | `Mcp` state, `App::mcp_poll`, `App::mcp_call`, the Preferences section, the instructions text |
| `apps/viewer/src/mcp_tools.rs` | The tool table, shared argument helpers, read tools |
| `apps/viewer/src/mcp_edit.rs` | Edit tools (patterns, notes, mixer, tempo, modules) |
| `apps/viewer/src/mcp_export.rs` | Transport, undo/redo, export |
| `apps/viewer/src/mcp_tests.rs` | All app-side tests |
| `apps/viewer/src/settings.rs` | Two settings: `mcp_enabled`, `mcp_port` |

`mcp_edit.rs` and `mcp_export.rs` are declared from `mcp_tools.rs` (`mod` lines there, using `#[path]` if needed) so `main.rs` gains no further lines.

---

### Task 1: The protocol, as pure functions

**Files:**
- Create: `crates/mcp/Cargo.toml`, `crates/mcp/src/lib.rs`, `crates/mcp/src/protocol.rs`, `crates/mcp/src/protocol_tests.rs`
- Modify: `Cargo.toml` (add `"crates/mcp"` to `members`)

**Interfaces:**
- Produces:

```rust
pub struct ToolDef { pub name: &'static str, pub description: &'static str, pub schema: serde_json::Value }
pub struct Info { pub name: String, pub version: String, pub instructions: String, pub tools: Vec<ToolDef> }
/// One HTTP body in, one body out (`None`: a notification, answer 202 with no body).
/// `call` runs a tool: Ok is the tool's JSON result, Err its error text.
pub fn handle(info: &Info, body: &str, call: &mut dyn FnMut(&str, serde_json::Value) -> Result<serde_json::Value, String>) -> Option<String>
```

- [ ] **Step 1: Create the crate** with `serde_json = "1"` as its only dependency, package name `deckard-mcp`, edition 2024, and add it to the workspace members. `lib.rs` declares `mod protocol; #[cfg(test)] mod protocol_tests;` and re-exports the three items above.

- [ ] **Step 2: Write failing tests** in `protocol_tests.rs`, each feeding `handle` a JSON string and parsing the answer:
  - `initialize_reports_tools_capability_and_instructions`: result has `serverInfo.name == "deckard"`, a `capabilities.tools` object, `instructions` equal to `info.instructions`, and a `protocolVersion` string.
  - `initialized_notification_has_no_answer`: `handle` returns `None`.
  - `ping_answers_empty_result`.
  - `tools_list_names_every_tool_with_its_schema`: `inputSchema` equals the `ToolDef`'s `schema`.
  - `tools_call_ok_wraps_json_as_text_content`: `result.content[0].type == "text"`, its `text` parses back to the tool's value, `isError` is false or absent.
  - `tools_call_err_is_an_error_result_not_a_protocol_error`: `result.isError == true`, text is the error string, no top-level `error`.
  - `unknown_tool_is_an_error_result` with text `no tool named "x"`; `call` is not invoked.
  - `unknown_method_is_method_not_found` (code −32601).
  - `invalid_json_is_parse_error` (code −32700, `id` null).
  - `batch_array_is_invalid_request` (code −32600).

- [ ] **Step 3: Run** `mise run test` (or the crate's tests through mise). Expected: the new tests fail to compile or fail.

- [ ] **Step 4: Implement `handle`** in `protocol.rs` to the MCP specification. `tools/call` reads `params.name` and `params.arguments` (absent arguments: `{}`).

- [ ] **Step 5: Run** the tests. Expected: all pass.

- [ ] **Step 6: Commit** `feat(mcp): MCP protocol handling as a crate`.

---

### Task 2: The HTTP listener

**Files:**
- Create: `crates/mcp/src/http.rs`, `crates/mcp/src/http_tests.rs`
- Modify: `crates/mcp/Cargo.toml` (`tiny_http`; dev-dependency `ureq`, matching the app's version and features), `crates/mcp/src/lib.rs`

**Interfaces:**
- Consumes: `Info`, `handle` from Task 1.
- Produces:

```rust
pub struct Request { pub tool: String, pub args: serde_json::Value, pub reply: std::sync::mpsc::Sender<Result<serde_json::Value, String>> }
pub struct Server { /* listener thread; dropping it stops listening and joins */ }
impl Server {
    /// Listen on 127.0.0.1:`port` (0: any free port). `wake` is called after each request is queued.
    /// `limit`: how long a call waits for the app's reply, given the tool's name.
    pub fn start(port: u16, info: Info, wake: Box<dyn Fn() + Send>, limit: fn(&str) -> std::time::Duration)
        -> std::io::Result<(Server, std::sync::mpsc::Receiver<Request>)>;
    pub fn port(&self) -> u16;
}
pub const MAX_BODY: usize = 4 * 1024 * 1024;
```

- [ ] **Step 1: Write failing tests** in `http_tests.rs`. Each starts a server on port 0 and a helper thread that answers every `Request` with `Ok(json!({"echo": tool}))`:
  - `post_tools_call_reaches_the_handler_and_returns_its_answer` (also asserts `wake` was called).
  - `get_is_405`.
  - `other_paths_are_404`.
  - `foreign_origin_is_403`: header `Origin: https://example.com`. `Origin: http://localhost:3000` and `http://127.0.0.1:1` and no `Origin` are served.
  - `oversized_body_is_413`: body of `MAX_BODY + 1` bytes.
  - `invalid_json_gets_a_parse_error_and_the_server_keeps_serving`: follow with a good request.
  - `no_reply_in_time_is_an_error_result`: a handler that never answers, `limit` of 50 ms; result has `isError` true and text `DECKARD did not answer in time`.
  - `dropping_the_server_frees_the_port`: bind the same port again after drop.
  - `port_in_use_is_an_error`: start twice on the same port; the second is `Err`.

- [ ] **Step 2: Run** the tests. Expected: fail.

- [ ] **Step 3: Implement `Server`.** One thread loops on `tiny_http`'s `recv_timeout` (so drop can stop it). `POST /mcp` only. Answer `application/json`; a `None` from `handle` is 202 with no body. The `call` closure passed to `handle` builds a `Request`, sends it, calls `wake`, and waits `limit(tool)` on the reply.

- [ ] **Step 4: Run** the tests. Expected: pass.

- [ ] **Step 5: Commit** `feat(mcp): local HTTP listener for the MCP crate`.

---

### Task 3: Wire it into the app, with `get_project`

**Files:**
- Create: `apps/viewer/src/mcp.rs`, `apps/viewer/src/mcp_tools.rs`, `apps/viewer/src/mcp_tests.rs`
- Modify: `apps/viewer/Cargo.toml` (`deckard-mcp = { path = "../../crates/mcp" }`), `apps/viewer/src/settings.rs`, `apps/viewer/src/main.rs` (only what Global Constraints allows)

**Interfaces:**
- Consumes: `deckard_mcp::{Server, Request, Info, ToolDef}`.
- Produces:

```rust
// settings.rs: saved as `mcp_enabled = true|false`, `mcp_port = N`
pub mcp_enabled: bool,   // default false
pub mcp_port: u16,       // default 7391

// mcp_tools.rs
pub(crate) struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: fn() -> serde_json::Value,
    pub run: fn(&mut crate::App, &serde_json::Value) -> Result<serde_json::Value, String>,
    /// Shown in the status line after it succeeds ("MCP: <label>"); None for read tools.
    pub label: Option<&'static str>,
}
pub(crate) fn tools() -> &'static [Tool];
// argument helpers every later task uses:
pub(crate) fn index(args: &Value, key: &str) -> Result<usize, String>;          // "missing `group`" / "`group` must be a whole number ≥ 0"
pub(crate) fn opt_index(args: &Value, key: &str) -> Result<Option<usize>, String>;
pub(crate) fn chain(args: &Value, key: &str) -> Result<deckard_doc::Chain, String>;
pub(crate) fn doc(app: &crate::App) -> Result<crate::Shared, String>;           // Err("no project is open")

// mcp.rs
#[derive(Default)] pub struct Mcp { /* server, receiver, running port, last start error, export job (Task 8) */ }
impl App {
    pub(crate) fn mcp_poll(&mut self, ctx: &egui::Context);
    pub(crate) fn mcp_call(&mut self, tool: &str, args: &serde_json::Value) -> Result<serde_json::Value, String>;
}
pub(crate) const INSTRUCTIONS: &str;
pub(crate) const EXPORT_LIMIT: std::time::Duration; // 10 min; every other tool 30 s
```

- [ ] **Step 1: Write failing tests** in `mcp_tests.rs`. Add a fixture `fn blank() -> App` that builds the app as `tests::blank_harness` does (same field values, then `new_project()`), without a harness.
  - `settings_round_trip_mcp`: `to_text` then parse keeps `mcp_enabled = true`, `mcp_port = 9000`; defaults are `false` and `7391`.
  - `get_project_describes_a_new_project`: `blank().mcp_call("get_project", &json!({}))` has `ticks_per_quarter == 960`, a `tempo`, `time_signature`, one entry in `groups` with `index == 0`, `label == "A1"`, 16 `sounds`, a `patterns` array, `scenes` with one entry, `focus` with `group`/`sound`/`pattern`/`scene`, and `transport.playing == false`.
  - `get_project_with_no_project_says_so`: an `App::default()` with no document returns `open == false` and no error.
  - `any_other_tool_with_no_project_is_an_error`: (use a tool from this task's table once more exist; for now assert `doc(&app)` is `Err("no project is open")`).
  - `unknown_tool_is_an_error`.
  - `poll_answers_a_queued_request`: push a `Request` into the `Mcp`'s channel through a test-only constructor, call `mcp_poll` with `egui::Context::default()`, receive the reply.
  - `poll_survives_a_dropped_reply` (Review Focus 6): drop the reply receiver before `mcp_poll`; no panic, and the tool ran (use an edit tool once Task 5 exists; until then `get_project`).
  - `poll_after_the_project_closed_answers_with_an_error` (Review Focus 1): queue a non-`get_project` request, set `app.doc = None`, poll; the reply is `Err("no project is open")`. (Enable when Task 4 adds `get_notes`.)
  - `poll_starts_and_stops_the_server_with_the_setting`: with `mcp_port = 0` and `mcp_enabled = true`, after `mcp_poll` the `Mcp` reports a running port; set `mcp_enabled = false`, poll, it reports none.

- [ ] **Step 2: Run** `mise run test`. Expected: fail.

- [ ] **Step 3: Add the settings** to `Settings`, its default, its parser and `to_text`, following `scan_on_start`.

- [ ] **Step 4: Implement `mcp.rs`.**
  - `mcp_poll`: if `settings.mcp_enabled` and no server (or the port changed), start one with `wake` = a clone of `ctx` calling `request_repaint`, and `limit` returning `EXPORT_LIMIT` for `"export"` and 30 s otherwise; keep a start error as text for Preferences and don't retry until the setting or port changes. If disabled, drop the server. Then `try_recv` every queued request, run `mcp_call`, send the reply ignoring a send error.
  - `mcp_call`: find the tool, run it; on `Ok` with a `label`, set `self.status = format!("MCP: {label}")`.
  - `INSTRUCTIONS`: the points in the spec's "Instructions sent to the client".

- [ ] **Step 5: Implement `mcp_tools.rs`**: the helpers, the table, and `get_project` returning everything the spec's Read table lists for it. Group labels are the app's ("A1", "B1", …): reuse the app's existing label function; don't write a second one. Patterns that hold audio takes report them (`audio: [{name, length}]`).

- [ ] **Step 6: Edit `main.rs`**: the `mod` lines, the `mcp` field, and a call `self.mcp_poll(ctx);` in `App::logic` after the boot check and before the `visible()` early return, so it runs every frame, hidden or not. If `logic` turns out not to run on visible frames, add the second one-line call where the visible frame does its per-frame syncing, and say so in the commit message.

- [ ] **Step 7: Run** `mise run test`. Expected: pass.

- [ ] **Step 8: Check by hand.** Set `mcp_enabled = true` in a scratch settings folder (`DECKARD_SETTINGS`), run the app, and:

```sh
curl -s -X POST http://127.0.0.1:7391/mcp -H 'content-type: application/json' \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"get_project","arguments":{}}}'
```

Expected: a result whose text is the project as JSON, with the window visible and with it minimised.

- [ ] **Step 9: Commit** `feat(mcp): MCP server in the app with get_project`.

---

### Task 4: Read tools

**Files:**
- Modify: `apps/viewer/src/mcp_tools.rs`, `apps/viewer/src/mcp_tests.rs`

**Interfaces:**
- Consumes: Task 3's helpers and table.
- Produces: tools `get_notes {group, pattern, sound?}`, `get_chain {chain}`, `list_modules {}`; and

```rust
/// A slot's knobs as the app shows them: every page of `module_ui`'s for the module.
/// None for plug-in slots (hosted and DECKARD's own).
pub(crate) fn knobs(app: &crate::App, c: deckard_doc::Chain, slot: usize) -> Option<Vec<KnobInfo>>;
pub(crate) struct KnobInfo { pub page: String, pub label: String, pub field: String, pub value: f64, pub min: f64, pub max: f64, pub text: String }
/// A note as JSON and back; `from_json` validates ranges (Global Constraints) and names the bad field.
pub(crate) fn note_json(n: &deckard_model::Note) -> serde_json::Value;
pub(crate) fn note_from(v: &serde_json::Value) -> Result<deckard_model::Note, String>;
```

- [ ] **Step 1: Write failing tests:**
  - `get_notes_lists_a_patterns_notes`: add two notes with `Document::add_note`, read them back with every field; with `sound` set, only that sound's.
  - `get_notes_bad_pattern_is_an_error`: text names the group and how many patterns it has.
  - `get_chain_lists_knobs_with_display_text`: after `Document::add_slot_in(Chain::Group(0), 0, &NewModule::Effect("Compressor"))`, `get_chain {"chain": {"group": 0}}` has one slot, `module == "Compressor"`, `active == true`, and a knob with `field == "threshold"` whose `text` is non-empty and whose `value` equals the stored default.
  - `get_chain_plugin_slot_has_no_knobs`: `knobs` is null and `note` says its knobs can't be set yet. (Use the fixture pattern in `plugin_pages_tests.rs`, `app_with_hosted_plugin`.)
  - `list_modules_names_effects_and_instruments`: `effects` contains `"Compressor"` and `"BeatDelay"`; `instruments` contains `"BassSynth"`, `"PolySynth"`, `"Kick"`; `plugins` is an array of `{name, kind}`.
  - Enable `poll_after_the_project_closed_answers_with_an_error` from Task 3.

- [ ] **Step 2: Run.** Expected: fail.

- [ ] **Step 3: Implement.** `knobs` walks `module_ui::pages(module)` and `module_ui::page(...)` / `page_for` for each page and reads each knob's label, field, range and value text without drawing; if a knob's text needs a function that is private to `module_ui`, make it `pub(crate)` rather than copying it. `list_modules` reads `deckard_model::INTERNAL_EFFECTS`, the internal instrument classes named in `NewModule::Instrument`'s doc comment, and the app's plug-in catalog.

- [ ] **Step 4: Run.** Expected: pass.

- [ ] **Step 5: Commit** `feat(mcp): read tools for notes, chains and modules`.

---

### Task 5: Pattern, note, mixer and tempo tools

**Files:**
- Create: `apps/viewer/src/mcp_edit.rs`
- Modify: `apps/viewer/src/mcp_tools.rs` (table entries, `mod` line), `apps/viewer/src/mcp_tests.rs`

**Interfaces:**
- Consumes: helpers, `note_from`, `note_json`.
- Produces tools (arguments → result), each with a `label`:

| Tool | Arguments | Calls | Result |
|---|---|---|---|
| `add_group` | `name?` | `Document::add_group`, then `rename` | `{group}` |
| `rename` | `target: {group} \| {group, sound} \| {group, pattern} \| {scene}`, `name` | `Document::rename` | `{}` |
| `add_pattern` | `group`, `name?`, `length?` | the function the app's "new pattern" action calls | `{pattern}` |
| `duplicate_pattern` | `group`, `pattern`, `name?` | `Document::duplicate_pattern` | `{pattern}` |
| `set_pattern_length` | `group`, `pattern`, `length` | `Document::set_pattern_length` | `{}` |
| `edit_notes` | `group`, `pattern`, `remove?: [note]`, `add?: [note]`, `clear?: {sound?, from?, to?}` | `Document::edit_notes("Edit Notes", …)` once | `{notes: <count after>}` |
| `assign_pattern` | `scene`, `group`, `pattern?` (null: none) | `Document::assign_pattern` | `{}` |
| `set_mixer` | `target: {group} \| {group, sound}`, `level?`, `pan?`, `mute?` | `Document::set_many` | `{}` |
| `set_tempo` | `bpm` | `Document::set_tempo` | `{tempo}` |

Where a tool makes more than one `Document` call (`add_group` + name, `duplicate_pattern` + name, `add_pattern` + name/length), it must still be one undo step: use the document's existing way of merging or relabelling steps (`relabel_last` and its neighbours in `crates/doc/src/lib.rs`); if none merges two steps, add a small `Document` method for it in `crates/doc/src/lib.rs`'s neighbour file for the topic, with its own test there.

- [ ] **Step 1: Write failing tests.** A helper `fn undone_equals(app: &mut App, before: &Project)` calls the `undo` path on the document once and asserts the project equals `before`. For every tool: it changes the project as described; one undo restores it; a bad index is an error and changes nothing. Plus:
  - `edit_notes_clear_then_add_is_one_step`: clear a range holding two notes and add three; one undo restores the two.
  - `edit_notes_clear_respects_sound_and_range`.
  - `edit_notes_rejects_bad_notes` (Review Focus 2): each of negative position, position ≥ pattern length, pitch 128, pitch −1, and a `remove` note not in the pattern returns an error naming that note; the pattern's notes are unchanged after each.
  - `edit_notes_rejects_bad_velocity`: velocity 0 → error; 200 → error. (Ranges are errors, not clamps, so the model learns the range.)
  - `duplicate_pattern_keeps_notes_and_takes_the_name`.
  - `set_mixer_sets_only_what_is_given`.
  - `edit_tool_sets_the_status_line`: `status == "MCP: Edit Notes"`.

- [ ] **Step 2: Run.** Expected: fail.

- [ ] **Step 3: Implement** the tools in `mcp_edit.rs`. Validate every argument before the first `Document` call.

- [ ] **Step 4: Run.** Expected: pass.

- [ ] **Step 5: Commit** `feat(mcp): pattern, note, mixer and tempo tools`.

---

### Task 6: Module tools

**Files:**
- Modify: `apps/viewer/src/mcp_edit.rs`, `apps/viewer/src/mcp_tools.rs`, `apps/viewer/src/mcp_tests.rs`

**Interfaces:**
- Consumes: `chain`, `knobs`, `KnobInfo`.
- Produces tools:

| Tool | Arguments | Calls | Result |
|---|---|---|---|
| `add_module` | `chain`, `module` (a name from `list_modules`), `at?` | `Document::add_slot_in` with `NewModule::Effect` / `Instrument` / `Plugin` (empty chunk), through the app function the plug-in menu uses for a plug-in so it is loaded | `{slot}` |
| `remove_module` | `chain`, `slot` | `Document::remove_slot_in` | `{}` |
| `set_module` | `chain`, `slot`, `params?: {field: number}`, `active?` | `Document::set_many` with `Target::Module` / `Target::ChainModule`; `set_slot_active_in` | `{knobs: [...]}` as `get_chain` gives them |

`at` defaults to the end of the chain for an effect and to 0 for an instrument. `module` matches case-insensitively; an unknown name is an error listing up to five nearest names.

- [ ] **Step 1: Write failing tests:**
  - `add_module_effect_to_group_chain_then_undo`.
  - `add_module_instrument_goes_first_on_a_sound`: `BassSynth` on `{"group":0,"sound":0}` returns `slot == 0`.
  - `add_module_instrument_on_group_chain_is_the_documents_error`: text is `an instrument goes in a sound's chain`.
  - `add_module_unknown_name_suggests`: `"Compresor"` → error containing `Compressor`.
  - `set_module_changes_knobs_and_reports_text`: set `threshold` to 0.5 on a Compressor; the returned knob has `value == 0.5` and text different from the default's; one undo restores.
  - `set_module_params_and_active_is_one_step`.
  - `set_module_bad_values` (Review Focus 3): `NaN`/`null`/a string → error; `7.0` on a 0..1 knob → stored 1.0; unknown field → error listing the module's fields; after each error the slot's params equal those before.
  - `set_module_on_plugin_slot_is_an_error`: text says plug-in knobs can't be set yet.
  - `remove_module_then_undo`.

- [ ] **Step 2: Run.** Expected: fail.

- [ ] **Step 3: Implement.**

- [ ] **Step 4: Run.** Expected: pass.

- [ ] **Step 5: Commit** `feat(mcp): add, remove and set modules`.

---

### Task 7: Transport, undo, redo

**Files:**
- Create: `apps/viewer/src/mcp_export.rs`
- Modify: `apps/viewer/src/mcp_tools.rs`, `apps/viewer/src/mcp_tests.rs`

**Interfaces:**
- Produces tools:

| Tool | Arguments | Calls | Result |
|---|---|---|---|
| `transport` | `action: "play" \| "stop"`, `what?: "pattern" \| "scene" \| "song"` (default `"scene"`), `group?`, `pattern?`, `scene?` (default: focused) | `App::play(Mode::…)`, `App::stop` | `{playing, mode}` |
| `undo` | – | `App::undo` | `{undone: <label>}` or error `nothing to undo` |
| `redo` | – | `App::redo` | `{redone: <label>}` or error `nothing to redo` |

Read the label with `Document::undo_label` / `redo_label` before calling.

- [ ] **Step 1: Write failing tests:**
  - `undo_tool_undoes_the_last_edit_and_names_it`: after `set_tempo`, `undo` returns `{"undone": "Tempo"}` and the tempo is back; `redo` returns `{"redone": "Tempo"}`.
  - `undo_with_nothing_is_an_error`.
  - `transport_play_and_stop_change_the_playing_state`: follow how `tests/window_and_transport.rs` asserts playing without an audio device; if it needs a device, assert the app's requested mode instead.
  - `transport_bad_scene_is_an_error`.

- [ ] **Step 2: Run.** Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: pass.
- [ ] **Step 5: Commit** `feat(mcp): transport, undo and redo tools`.

---

### Task 8: Export

**Files:**
- Modify: `apps/viewer/src/mcp_export.rs`, `apps/viewer/src/mcp.rs`, `apps/viewer/src/mcp_tools.rs`, `apps/viewer/src/mcp_tests.rs`; `apps/viewer/src/export.rs` only if a private item must become `pub(crate)`

**Interfaces:**
- Consumes: `export::{plan, start, warning, Settings, Source, Where, Offline}`, `App::export_song_midi`, `App::export_folder`, `App::project_name`.
- Produces: tool `export {kind: "audio" | "midi", source?: "master" | "groups" | "sounds" (audio; default "groups"), range?: "song" | {scene: n}, folder?}` → `{files: [path], warnings: [text]}`.

Unlike the other tools, `export` (audio) can't answer inside `mcp_call`: the render runs in the background. `Tool::run` starts the job and returns a marker; `mcp_poll` keeps the request's `reply` in `Mcp` with the `Offline` job, polls it each frame (requesting a repaint every 100 ms while it runs), and sends the reply when it ends. Add to `Tool`: `pub deferred: bool` (false for all others), and have `mcp_call` in tests wait on the job with `Offline::wait`.

- Range default: `song` when `project.sections` is non-empty, else the focused scene. Build `Where { song_view: range is song, section: None, scene }` and a fresh `export::Settings` (the user's panel settings are neither read nor changed) with the source, everything checked, and the panel's current file format.
- Warnings: `export::warning(&project)` if any; `Scene "<name>" has its own tempo (<bpm>)` for each scene in the range with one.
- MIDI: `export_song_midi(Some(folder.join(format!("{name}.mid"))))`, with the range applied the same way; synchronous.
- `folder` must be an absolute path; it is created if missing.

- [ ] **Step 1: Write failing tests** (use `tempfile::tempdir()` for the folder; put a note or two in the blank project first so there is something to render):
  - `export_midi_writes_one_file_with_a_track_per_loaded_sound`: the file exists and `midi_file::import_channels` reads it.
  - `export_audio_groups_writes_a_file_per_group`: files exist, are in `folder`, and are readable by `hound`.
  - `export_does_not_touch_the_panels_settings`: `app.export.settings` debug-prints the same before and after.
  - `export_range_defaults`: with no sections the result's files are for the focused scene; after `Document::add_section`, for the song.
  - `export_warns_about_a_scene_tempo`.
  - `second_export_while_one_runs_is_an_error` (Review Focus 4): set `app.export.running` to a job that blocks until released (`export::Offline::start` with a closure waiting on a channel), call `export`; error `an export is already running`; the running job is still there.
  - `export_relative_folder_is_an_error`.
  - `export_nothing_to_export_is_an_error`: an empty project → the app's `nothing to export`.

- [ ] **Step 2: Run.** Expected: fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run.** Expected: pass.
- [ ] **Step 5: Commit** `feat(mcp): export audio stems and MIDI`.

---

### Task 9: Preferences, documentation, and a real client

**Files:**
- Modify: `apps/viewer/src/mcp.rs`, `apps/viewer/src/main.rs` (one line in `fn preferences`), `apps/viewer/src/mcp_tests.rs`, `DEVELOPMENT.md`

**Interfaces:**
- Produces: `impl App { pub(crate) fn mcp_preferences(&mut self, ui: &mut egui::Ui) }` and `pub(crate) fn url(port: u16) -> String` (`http://127.0.0.1:{port}/mcp`), `pub(crate) fn claude_command(port: u16) -> String` (`claude mcp add --transport http deckard http://127.0.0.1:{port}/mcp`).

- [ ] **Step 1: Write failing tests:**
  - `url_and_command_carry_the_port`: exact strings above for 7391.
  - `preferences_section_shows_the_switch_and_the_url`: with `egui_kittest`, draw `mcp_preferences` alone; a checkbox labelled `Let AI assistants control DECKARD (MCP server)` exists; with it on, a label with the URL exists; clicking the checkbox flips `settings.mcp_enabled`.
  - `preferences_shows_a_start_error`: start a `deckard_mcp::Server` on a port, point the app at it, poll; the section shows text containing the port number and "in use".

- [ ] **Step 2: Run.** Expected: fail.

- [ ] **Step 3: Implement `mcp_preferences`** as the spec's sketch: heading `AI control (MCP)`, the checkbox, a port field (1024–65535), the URL and the Claude command each with a Copy button, and the start error if any. Call it from `fn preferences` in the tab that holds general app settings (the one with the update and controller choices); settings are saved by the existing compare-with-`before` logic there.

- [ ] **Step 4: Run.** Expected: pass.

- [ ] **Step 5: Document.** Add `## MCP server` to DEVELOPMENT.md after "The open project": the picture from the spec, where the code is, how to add a tool (an entry in `tools()`, a function, a test; one undo step; call what the UI calls), the `curl` line from Task 3, and the `claude mcp add` line. Add `crates/mcp` to the workspace table.

- [ ] **Step 6: Try it with Claude Code.** Run the app on a scratch settings folder with a project open, add the server with the `claude mcp add` line, and in a new Claude Code session ask: "In DECKARD, copy the focused pattern and add a drum fill in its last bar." Expected: a new pattern appears in the app with added notes while it plays; Undo in the app removes the notes, a second Undo removes the pattern. Then ask for a compressor and a delay on a group and an export of stems and MIDI to a folder. Note anything the model got wrong because a tool description or the instructions were unclear, and fix the wording.

- [ ] **Step 7: Run** `mise run lint` and `mise run test`. Expected: both pass, including the file-size check.

- [ ] **Step 8: Commit** `feat(mcp): Preferences section and documentation`.
