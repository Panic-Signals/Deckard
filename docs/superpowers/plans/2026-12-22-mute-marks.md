# Mute marks Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Mark muted sounds' pads and muted groups' tiles with a wash and a crossed-out speaker.

**Architecture:** One new file, `apps/viewer/src/layout/mute_mark.rs`, paints the mark and
notes its rect (`note_rect`) for tests; `layout/pad_view.rs` and the group tiles in
`layout.rs` call it.

**Tech Stack:** Rust, egui, egui_kittest.

**Spec:** docs/superpowers/specs/2026-12-22-mute-marks-design.md

## Global Constraints

- Tests in their own files; no inline tests in `main.rs`; `layout.rs` stays under its limit (9000).
- Run through mise; `mise run lint` passes.

## Review Focus

- An empty pad's sound muted: no mark (nothing to hear anyway).
- A muted sound that is also lit (playing): the mark still shows.
- The mark must not take clicks: pads and tiles still click, drag and open menus.

---

### Task 1: The mark, on pads and tiles

**Files:**
- Create: `apps/viewer/src/layout/mute_mark.rs`, `apps/viewer/src/mute_mark_tests.rs`
- Modify: `apps/viewer/src/layout.rs` (mod line; group tile), `apps/viewer/src/layout/pad_view.rs`, `apps/viewer/src/main.rs` (test mod line)

**Interfaces:**
- Produces: `mute_mark::paint(ui: &Ui, painter: &Painter, r: Rect, glyph: Rect, name: &str)`; noted names `muted pad {i+1}`, `muted group tile {g}`.

- [ ] Write tests: a muted used pad is noted `muted pad 1`, an unmuted one isn't; a muted group's tile is noted `muted group tile 1`, an unmuted one isn't; clicking a muted pad still selects it.
- [ ] Run `cargo test -p deckard --bins -- mute_mark`: FAIL (not noted).
- [ ] Implement `paint` and the two calls.
- [ ] Run the tests: PASS. Screenshots of both, checked by eye.
- [ ] Commit.
