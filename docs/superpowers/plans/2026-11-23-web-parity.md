# Web Parity Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The MK3 page paints what the on-screen panel paints, lit-vs-lit indistinguishable at tablet distance.

**Architecture:** The page stops owning look and starts reading it: per-kind finish, ink, and tick geometry move into the layout table beside the (not yet existent, MK3-side) style block, served with `layout.json`; gradients, wheel, rings and trail become JS paint code mirroring the Rust functions by name, so the two stay diffable. A fixed-frame harness (app shot + web shot, same `lit()` frame) gates every visual step.

**Tech Stack:** Rust (viewer binary crate: `mk3_layout`, `onscreen_mk3_paint`, `mk3_server`), vanilla JS + CSS pages, `egui_kittest` shots + headless Chromium harness. No new dependencies.

**Spec:** `docs/superpowers/specs/2026-11-23-web-parity-design.md` — the plan argues from the spec; executors read both.

## Global Constraints

- The app painter is the authority: where it does arithmetic, the page mirrors the arithmetic, never a screenshot of it.
- No layout changes, no geometry work: the table settled that; `as_json` keeps its shape, extended only.
- Jam page untouched in this pass (explicit non-goal).
- The page stays DOM: no PNG/SVG per control, no new runtime dependency.
- `cargo fmt --all --check` clean; full workspace suite green after every task.
- The harness frame is fixed: the `lit()` frame from `mk3_panel_shots` (strip `LED_TS_11..15`, wheel buttons white, PLAY `0x7f`, pads red/cyan/green, screen buttons mixed). Neither half changes content without the other.

## Review Focus

- A control kind with no finish entry in the style block falls back to the page's old glossy gradient — pin a fallback (matte cap) in Task 1.
- A lit level the painter resolves but the page never saw (e.g. a new shade index) renders as unlit rather than wrong — pin unknown-level handling in Task 4.
- The custom `logo.ttf` path stays app-only by design, so the page always shows the fallback mark even when the panel shows the font — pin the divergence as intended in Task 2.
- A tablet viewport narrower than the panel scales the whole surface (existing `fitSurface`); tick and ring geometry must scale, not clip — pin in Task 3.
- A light frame arriving before the table must still paint once the table lands (existing `pendingLights`); ported paint must not drop it — pin in Task 4.

---

## File Structure

- Modify: `apps/viewer/src/mk3_layout.rs` — a style block beside the table (per-kind finish, silkscreen ink, knob tick geometry, wheel tick geometry), served through `as_json()`.
- Modify: `apps/viewer/src/mk3_server_tests.rs` — table-style and page-reads-style pinning tests (Jam's `the_page_serves_the_same_table_the_painter_reads` / `the_served_script_owns_no_geometry` are the models).
- Modify: `apps/viewer/assets/mk3/mk3.js` — read style from each control; mirrored paint fns (`paintWheelTicks`, `paintKnobRing`, `paintTrail` — same jobs as `paint_turn`, `paint_knob`); `paintLight` maps `LED_WHEEL_BUTTON_*`; join flow untouched.
- Modify: `apps/viewer/assets/mk3/mk3.css` — DECKARD wordmark with the cut (exact per `deckard_logo_scaled`); finishes driven by per-control classes the script sets from table data; MASCHINE static dressing removed.
- Modify: `apps/viewer/assets/mk3/index.html` — wordmark block replaces the MASCHINE logo div; join block untouched.
- Create: `apps/viewer/src/mk3_parity_shots.rs` (name follows `mk3_panel_shots.rs`) — the ignored harness test producing the web half of the pair against the fixed frame; app half already exists.

---

### Task 1: The table serves the painter's style

**Files:**
- Modify: `apps/viewer/src/mk3_layout.rs` (style block + `as_json`)
- Modify: `apps/viewer/src/mk3_server_tests.rs` (two pinning tests)

**Interfaces:**
- Consumes: `Kind`/`Cap`/`cap()` (already per-control), `onscreen_mk3_paint::{paint_cap, paint_knob, paint_turn}` (the arithmetic to mirror).
- Produces: `as_json().style = { finishes: {silicon, rgb, bare, …}, ink: {dim, bright}, ticks: {knob, wheel}, segments: … }` — exact keys the builder fixes from the painter; Tasks 2–4 read them, never redefine them.
- Produces: `as_json().style = { finishes: {silicon, rgb, bare, …}, ink: {dim, bright}, ticks: {knob, wheel}, segments: … }` — the exact keys are fixed by this task's implementation and documented in the style block's doc comment; Tasks 2–4 read them from `mk3_layout.rs`, never redefine them.
- [ ] **Step 1: Write the failing tests** in `mk3_server_tests.rs`:
```rust
#[test]
fn the_table_serves_the_painters_style() {
    let table = crate::mk3_layout::as_json();
    let style = table.get("style").expect("the table serves a style block");
    for finish in ["silicon", "rgb", "bare"] {
        assert!(style["finishes"].get(finish).is_some(), "the table names the {finish} finish");
    }
    assert!(style.get("ink").is_some(), "the table names the silkscreen inks");
    assert!(style.get("ticks").is_some(), "the table names the tick geometry");
}
#[test]
fn the_served_page_reads_style_from_the_table() {
    let script = include_str!("../assets/mk3/mk3.js");
    assert!(script.contains("table.style"), "the page styles each control from the table");
```
- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p deckard --bin deckard style_from_the_table table_serves_the_painters`
Expected: FAIL — `the table serves a style block` (no block) and the `table.style` read (the page reads kind/cap today, not style)
- [ ] **Step 3: Implement** the style block in `mk3_layout.rs` (values transcribed from the painter, not eyeballed) and switch `mk3.js` to read per-control style. Unknown kinds fall back to the matte cap — never the old glossy gradient.
- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p deckard --bin deckard -- mk3_layout mk3_server`
Expected: PASS, including the pre-existing geometry tests unmodified
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/src/mk3_layout.rs apps/viewer/src/mk3_server_tests.rs apps/viewer/assets/mk3/mk3.js
git commit -m "panels: the MK3 table serves the painter's style"
```

### Task 2: The DECKARD wordmark, exact

**Files:**
- Modify: `apps/viewer/assets/mk3/index.html` (wordmark block replaces MASCHINE logo div)
- Modify: `apps/viewer/assets/mk3/mk3.css` (wordmark with the cut)
- Modify: `apps/viewer/src/mk3_server_tests.rs` (static pin)

**Interfaces:**
- Consumes: Task 1 style block (ink levels); `layout::deckard_logo_scaled` (the construction: letterspaced capitals, 2.5 tracking at 18 units, cut a third down the capitals, dimmer above / brighter below, cut overhanging both ends).
- Produces: `#deckard-logo` block the harness shows; `logo.ttf` path stays app-only by design.

- [ ] **Step 1: Write the failing test**:
```rust
#[test]
fn the_served_page_signs_deckards_name() {
    let html = include_str!("../assets/mk3/index.html");
    assert!(html.contains("deckard-logo"), "the page carries the DECKARD block");
    assert!(!html.contains("MASCHINE"), "the fork's mark is gone");
}
```
- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard signs_deckards_name`
Expected: FAIL on the `deckard-logo` assertion
- [ ] **Step 3: Implement** — wordmark HTML + CSS mirroring the construction arithmetic (tracking, cut position, two-tone split, overhang); remove the `.mk3-logo` static div and its CSS. The custom-font divergence is intended and stays untested-by-assert (harness shows it).
- [ ] **Step 4: Run the test plus a live check** — serve the page, screenshot, read the mark against the app panel shot: same tracking, same cut, same split.

Run: `cargo test -p deckard --bin deckard signs_deckards_name`
Expected: PASS
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/assets/mk3/index.html apps/viewer/assets/mk3/mk3.css apps/viewer/src/mk3_server_tests.rs
git commit -m "panels: the MK3 page signs DECKARD's name"
```

### Task 3: Wheel and knobs

**Files:**
- Modify: `apps/viewer/assets/mk3/mk3.js` (mirrored paint fns + tick/dot/trail rendering)
- Modify: `apps/viewer/assets/mk3/mk3.css` (ring and wheel styling the fns drive)

**Interfaces:**
- Consumes: Task 1 tick geometry; `onscreen_mk3_paint::{paint_turn, paint_knob, turn_trail}` (angles, dot, trail-as-speed).
- Produces: `paintWheelTicks`, `paintKnobRing`, `paintTrail` in `mk3.js` — same jobs, same names wherever JS allows, so the two stay diffable.

- [ ] **Step 1: Write the failing test** (static presence + scaling rule):
```rust
#[test]
fn the_served_page_paints_the_wheel_like_the_panel() {
    let script = include_str!("../assets/mk3/mk3.js");
    for owned in ["paintWheelTicks", "paintTrail"] {
        assert!(script.contains(owned), "the page mirrors the wheel paint by name");
    }
    assert!(!script.contains("fixed wheel radius"), "tick geometry comes from the table, not a literal");
}
```
(Adjust the negative literal to whatever hard-coded value the current script actually owns — read it first; the assertion must fail on today's code.)
- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard paints_the_wheel`
Expected: FAIL on the mirrored-name assertion
- [ ] **Step 3: Implement** — port the tick angles, centre dot, and speed trail; knob ring/size from table ticks; everything scales with `fitSurface` (narrow viewports scale, never clip).
- [ ] **Step 4: Run the test plus a live check** — serve the fixed frame, turn the wheel (page press/wheel event), screenshot mid-trail against the app's `turn.png`: ticks, dot, trail match.
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/assets/mk3/mk3.js apps/viewer/assets/mk3/mk3.css apps/viewer/src/mk3_server_tests.rs
git commit -m "panels: the MK3 page paints wheel and knobs like the panel"
```

### Task 4: Caps, pads, wheel LEDs, strip

**Files:**
- Modify: `apps/viewer/assets/mk3/mk3.js` (`paintLight` maps `LED_WHEEL_BUTTON_*`; finishes from control style; PLAY level)
- Modify: `apps/viewer/assets/mk3/mk3.css` (per-finish cap classes, pad plate/recess, dot-row width)
- Modify: `apps/viewer/src/mk3_server_tests.rs` (mapping pin)

**Interfaces:**
- Consumes: Task 1 finishes/ink; `onscreen_mk3_paint::{paint_cap, led_dot, key_shift}`; `mk3_layout::led` (the id vocabulary, including `LED_WHEEL_BUTTON_*`).
- Produces: every lit id the server can send has a visible page element; unknown levels render unlit, never wrong.

- [ ] **Step 1: Write the failing test**:
```rust
#[test]
fn every_lit_id_reaches_the_page() {
    let script = include_str!("../assets/mk3/mk3.js");
    assert!(script.contains("WHEEL_BUTTON"), "the wheel-button LEDs map to elements");
}
```
(The unlit fallback needs no test: `paintLight`'s else branch already drops the class, verified by reading. Unknown levels render unlit by construction; the live check below pins the visible levels.)
- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard every_lit_id`
Expected: FAIL
- [ ] **Step 3: Implement** — per-finish cap classes from table data, PLAY at the painter's level (one down from full white), pad plate + recess, wheel-button LED elements, strip dot row to strip width. Pending frames (`pendingLights`/`pendingScreen`) still paint once the table lands.
- [ ] **Step 4: Run the tests plus a live check** — fixed frame, screenshot, read against the app `panel.png`: finishes, PLAY level, pads in (not on) the panel, four white dots, full-width dot row.
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/assets/mk3/mk3.js apps/viewer/assets/mk3/mk3.css apps/viewer/src/mk3_server_tests.rs
git commit -m "panels: the MK3 page finishes caps, pads and wheel LEDs"
```

### Task 5: The permanent harness

**Files:**
- Create: `apps/viewer/src/mk3_parity_shots.rs` (ignored harness test, `mk3_panel_shots.rs` pattern)
- Modify: `apps/viewer/src/main.rs` (declare the module)

**Interfaces:**
- Consumes: Tasks 1–4 output; the fixed `lit()` frame; headless Chromium (cached, `playwright-core` + `executablePath` — the tablet thread's recipe).
- Produces: one saved pair per run (app shot + web shot, same frame), compared by eye on every visual change.

- [ ] **Step 1: Write the harness as the failing-first gate** — an ignored test `mk3_parity_pair` that starts a paired server, shows the fixed frame, screenshots the page with the token, and asserts the shot file exists and is non-empty. It fails until the serve+screenshot path works from inside the suite.
- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard -- --ignored mk3_parity_pair`
Expected: FAIL (no harness yet)
- [ ] **Step 3: Implement** the harness; save the pair next to the app shots (`$DECKARD_SHOTS`, never the repo).
- [ ] **Step 4: Run it and read the pair** — the final lit-vs-lit gate for the whole plan. Any remaining gap returns to its owning task; the harness itself stays green-or-ignored, never red.
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/src/mk3_parity_shots.rs apps/viewer/src/main.rs
git commit -m "panels: permanent MK3 parity harness"
```
