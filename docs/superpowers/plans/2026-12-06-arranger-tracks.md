# Arranger tracks, stage 1 — implementation plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** In the Song view, a row per Sound that holds audio clips ("regions") placed anywhere on the timeline, played by the engine through the Sound's channel, saved in the project.

**Architecture:** A region is DECKARD-only data on a Sound: a `deckard:regions` text field in the document (as `deckard:mod_routes` is), a new section of the DECKARD block when saved. The engine gets one new source that writes each Sound's region audio into that Sound's existing input buffer (`SoundBufs::inp`), so effects, mixing, stems and export need no new path. The Song view gets variable row geometry (one place computes it) and a region layer.

**Tech Stack:** Rust workspace (`deckard-model`, `deckard-doc`, `deckard-engine`, the `deckard` app with egui). Run through mise.

**Spec:** `docs/superpowers/specs/2026-12-06-arranger-tracks-design.md`

## Global Constraints

- `AGENTS.md` binds every task: new code in new files; tests in their own files (`src/<topic>_tests.rs`, or the crate's `src/tests/` where it has one), never inline in `main.rs` or a `lib.rs`; dispatcher arms one call; no new field on `App` or `Engine` where a feature's own struct can hold it; don't move or reformat code you aren't changing; never raise a limit in `scripts/file-size-limits.txt`.
- `apps/viewer/src/layout.rs` has about 35 lines of room: this plan spends at most 8 there (two `Act` variants, their two dispatch arms, two `mod` lines).
- Run targeted tests only (`mise exec -- cargo test -p <crate> … -- <filter>`); the whole suite takes about 45 minutes and CI runs it. `mise run lint` before the last commit.
- Nothing allocates, locks or reads a file on the audio thread.
- To the user these are "audio clips"; in code `Region` / `regions` (`Clip` is taken).
- Ticks: `deckard_model::PPQ` = 960 a quarter note.
- A project with no regions must render bit-for-bit as before.
- Commits end with `Co-Authored-By: Claude Fable 5.2 <noreply@anthropic.com>`.

## Review Focus

1. A project with regions opened, saved and reopened by DECKARD after Sounds were reordered or a Group deleted: every region still on its own Sound (Task 2 pins it).
2. The tempo wobbling every block (Link, MIDI clock): a sounding region's audio stays continuous (Task 3 pins it).
3. A region's file missing or unreadable: silent, drawn hatched, no panic, the project still plays (Tasks 3 and 7 pin it).
4. A region file at a different sample rate from the device: plays at its own speed and pitch (Task 3 pins it).
5. Trimming a region's start past its end, or to before the song's start: clamped, never negative `frames` or `position` (Task 5 pins it).

---

### Task 1: The region in the model

**Files:**
- Create: `crates/model/src/region.rs`, `crates/model/src/region_tests.rs`
- Modify: `crates/model/src/lib.rs` (`pub mod region;`, the `regions` field on `Sound` beside `mod_routes` at ~:500, its read beside `mod_routes` at ~:1775, `arrangement_length()` at ~:1561)

**Interfaces — Produces:**

```rust
pub const FIELD: &str = "deckard:regions";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    /// Where it starts in the song (ticks).
    pub position: i64,
    /// Its file: relative to the project's folder, or absolute.
    pub path: String,
    /// The file's sample rate, and how many frames it has.
    pub rate: u32,
    pub length: u64,
    /// The first frame of the file it plays, and how many.
    pub start: u64,
    pub frames: u64,
}

pub fn to_text(regions: &[Region]) -> String;      // one line a region: position, rate, length, start, frames, path, tab-separated, path last
pub fn from_text(text: &str) -> Vec<Region>;       // a line that doesn't parse is skipped; result sorted by position
impl Region { pub fn seconds(&self) -> f64; }      // frames / rate
/// The song tick `seconds` after `tick`, by the song's tempo and its sections' scene tempos.
pub fn tick_after(p: &Project, tick: i64, seconds: f64) -> i64;
/// Seconds from `a` to `b` (b >= a) by the same tempos.
pub fn seconds_between(p: &Project, a: i64, b: i64) -> f64;
impl Region { pub fn end(&self, p: &Project) -> i64; }  // tick_after(p, position, seconds())
```

`Sound.regions: Vec<Region>`, read from `FIELD` with `from_text`. `Project::arrangement_length()` is at least the latest `Region::end`.

- [ ] **Step 1: Write the failing tests** in `region_tests.rs`:
  - `text_round_trips`: two regions, one path containing a tab and spaces → `from_text(&to_text(&v)) == v`.
  - `a_bad_line_is_skipped_and_the_rest_sorted`: `from_text("x\n1920\t48000\t10\t0\t10\tb.wav\n0\t48000\t10\t0\t10\ta.wav")` → positions `[0, 1920]`.
  - `the_end_follows_the_tempo`: 120 BPM, a 48 000-frame region at 48 kHz at tick 0 → `end == 1920`; at 60 BPM → `960`.
  - `a_scene_tempo_changes_the_end`: one 4/4 bar section at 120 then a section whose scene has tempo 60; a 3 s region at tick 0 → `end == 3840 + 960` (2 s in the first bar, 1 s at 60).
  - `seconds_between_is_tick_afters_inverse`: `tick_after(p, a, seconds_between(p, a, b)) == b` across the tempo change.
  - `the_song_is_as_long_as_its_last_region`: no sections, one region ending at 5760 → `arrangement_length() == 5760`.
- [ ] **Step 2: Run, expect failure:** `mise exec -- cargo test -p deckard-model --lib -- region` → does not compile (`region` missing).
- [ ] **Step 3: Implement.** For the tempo walk, read how the engine builds `Timeline::tempos` in `crates/engine/src/lib.rs` (`timeline`, ~:386) and apply the same rule (a section's scene tempo holds from that section on; none before means the project's).
- [ ] **Step 4: Run, expect pass** (same command), then `mise exec -- cargo test -p deckard-model --lib` (whole crate, it is quick).
- [ ] **Step 5: Commit** `Arranger tracks: the region in the model`.

### Task 2: Regions in the document and the saved project

**Files:**
- Create: `crates/doc/src/regions.rs`, `crates/doc/src/regions_tests.rs`
- Modify: `crates/doc/src/lib.rs` (`mod regions;`, `save_as`), `crates/doc/src/block.rs` (`VERSION` 15 → 16, a `regions: Vec<(usize, usize, String)>` section encoded and decoded last, `block_payload`, `read_block`), `crates/doc/src/files.rs` (`load_sound_file` ~:242, `load_group_file_with` ~:266), `crates/doc/src/sounds.rs` (`reset_sound` ~:136), `docs/deckard-block.md`

**Interfaces — Consumes:** Task 1's `Region`, `FIELD`, `to_text`, `from_text`.

**Interfaces — Produces:**

```rust
impl Document {
    /// Give sound (g, s) these regions (sorted by position), one undo step named `label`.
    pub fn set_regions(&mut self, g: usize, s: usize, regions: Vec<Region>, label: &str) -> Result<(), String>;
    pub(crate) fn region_ops(&self, g: usize, s: usize, regions: &[Region]) -> Result<Vec<Op>, String>;
    /// Move a region to another sound in one step.
    pub fn move_region(&mut self, from: (usize, usize, usize), to: (usize, usize), position: i64) -> Result<(), String>;
}
/// `file` as a region stores it: relative to `project`'s folder when inside it, else absolute.
pub fn stored_path(project: Option<&Path>, file: &Path) -> String;
/// The file a stored path names, for the project at `project`.
pub fn resolved_path(project: Option<&Path>, stored: &str) -> PathBuf;
```

Model them on `crates/doc/src/mod_routes.rs` (`set_mod_routes`, `mod_route_ops`) and on how `block.rs` carries `routes`.

`save_as(path)`: when `path`'s folder differs from the current one, each region file stored relatively is copied to the same relative place under the new folder before the bytes are written (create folders; skip a file already there; a copy that fails is an `Err` naming the file, and nothing is written).

- [ ] **Step 1: Write the failing tests** in `regions_tests.rs` (use `Document::new_project()` as `mod_routes.rs`'s tests do):
  - `set_regions_undoes_and_redoes`.
  - `regions_survive_save_and_open`: `Document::from_bytes(d.to_bytes())` has them (use the constructor the block's own tests use).
  - `a_sound_moved_keeps_its_regions` and `a_group_deleted_above_leaves_them_on_their_sound` (Review Focus 1): save and reopen after each.
  - `a_copied_sound_brings_its_regions`.
  - `load_sound_keeps_regions`, `load_group_keeps_regions`, `load_group_with_patterns_removes_them`, `reset_sound_removes_them_and_undoes`.
  - `a_file_in_the_project_folder_is_stored_relatively`: `stored_path(Some("/p/Song.mxprj"), "/p/Recordings/a.wav") == "Recordings/a.wav"`; outside it → the absolute path; no project → absolute.
  - `save_as_elsewhere_copies_relative_files` (tempfile): the file exists under the new folder; an absolute-path region's file is not copied.
  - `an_older_block_still_reads`: a version-15 block decodes with no regions.
- [ ] **Step 2: Run, expect failure:** `mise exec -- cargo test -p deckard-doc --lib -- regions`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect pass**, then `mise exec -- cargo test -p deckard-doc --lib -- block` and `-- files` (the neighbours touched).
- [ ] **Step 5: Commit** `Arranger tracks: regions in the document and the DECKARD block`.

### Task 3: The engine plays regions

**Files:**
- Create: `crates/engine/src/region_rt.rs`, `crates/engine/src/tests/region_rt.rs`
- Modify: `crates/engine/src/lib.rs` (`mod region_rt;`; one `regions` field on `Engine` beside `zhoras` — unavoidable, the source needs per-engine state on the audio thread: say so in the pull request; built in `Engine::new` where `in_routes` is ~:3540; `takes_in` ~:3548 includes region sounds; swapped in `adopt_with` beside `in_routes` ~:3924; one call after `self.take_input(frames)` ~:6157; one call in `recue()` ~:4586; `timeline()` Arrangement length; `collect_sound_sample_refs` ~:2800), `crates/engine/src/tests/mod.rs`

**Interfaces — Consumes:** Task 1's model; Task 2's `resolved_path`.

**Interfaces — Produces (crate-private):**

```rust
pub(crate) struct RegionRt { /* (g, s), its regions with samples, the read head, a fade */ }
/// The sources for `project`: one a Sound with regions; none unless `mode` is Arrangement.
pub(crate) fn regions_of(project: &Project, path: Option<&Path>, cache: &mut SampleCache, mode: Mode) -> Vec<RegionRt>;
/// Add `frames` of each Sound's region audio into its input buffer (`inp`, `inp_on` set)
/// for the block starting at song tick `tick` with `spt` samples a tick.
pub(crate) fn feed(rts: &mut [RegionRt], bufs: &mut [Vec<Option<Box<SoundBufs>>>], tick: f64, spt: f64, frames: usize, sr: f64);
/// The song's position jumped: each head is placed afresh at the next block.
pub(crate) fn replace(rts: &mut [RegionRt]);
```

(Match `bufs`' real type; `zhora_rt::hear` shows the pattern.)

Behaviour, from the spec:
- Only while the engine is sequencing in Arrangement mode.
- The region under the song's position is the latest-starting one that covers it (its span: `position` to `Region::end`, worked out when built).
- Placing the head: file frame = `start + (tick - position) × spt / sr × rate`. This happens when a region is entered at its start (the head is `start`), and after `replace` (Play, seek, loop, jump, mode switch, an adopted engine). Otherwise the head advances `rate / sr` file frames a device frame (linear interpolation) whatever the tempo does.
- A 5 ms linear fade in when a head is placed and out at a region's end or when another region cuts it.
- A file that didn't load: that region is silent.

- [ ] **Step 1: Write the failing tests** in `tests/region_rt.rs` (build projects as `tests/looper_rt.rs` or `tests/playback.rs` do; a region file is a WAV written with `hound` into a `tempfile` dir, the project path beside it; render with `process`):
  - `a_region_is_heard_at_its_position_and_nowhere_else`: a 0.5 constant, 1 s region at bar 2 of a 120 BPM song; bar 1 silent, bar 2's middle ≈ 0.5 × the Sound's level, after its end silent.
  - `it_goes_through_the_sounds_mute`: muted Sound → silence.
  - `a_seek_into_it_plays_from_the_right_frame`: the file is a ramp (frame k has value k / N); `seek` to 0.25 s into the region → the first samples after the fade ≈ 0.25.
  - `the_songs_loop_replays_it`.
  - `a_later_region_cuts_an_earlier_one`: values 0.2 and 0.8 overlapping → 0.8 from the later one's start.
  - `a_different_tempo_moves_its_end_not_its_start`.
  - `a_wobbling_tempo_leaves_it_unbroken` (Review Focus 2): the ramp file; call `set_tempo` alternately 120.0 / 120.1 before every block for 2 s; successive output samples never differ by more than twice the ramp's step.
  - `a_file_at_another_rate_plays_at_its_own_speed` (Review Focus 4): a 44 100 Hz ramp of 1 s on a 48 000 Hz engine reaches its end after 48 000 output frames (±64).
  - `a_missing_file_is_silent` (Review Focus 3).
  - `ideas_modes_are_silent`: `Mode::Scene(0)` and `Mode::Pattern(0, 0)`.
  - `a_sound_with_only_regions_is_mixed`: no instrument, no chain.
  - `a_project_without_regions_renders_as_before`: the same project rendered with this branch's engine equals the bytes of a render with `regions_of` returning empty (assert `engine.regions.is_empty()` and that `inp_on` stays false).
  - `the_song_runs_to_its_last_regions_end`.
- [ ] **Step 2: Run, expect failure:** `mise exec -- cargo test -p deckard-engine --lib -- region_rt`.
- [ ] **Step 3: Implement.** Check how render-ahead decides a Sound is ineligible when it takes input (`takes_in`, ~:3548, and `ahead.rs`) and make region Sounds ineligible the same way; add a test `a_region_sound_is_not_rendered_ahead` asserting whatever that code exposes.
- [ ] **Step 4: Run, expect pass**; then `-- zhora` and `-- looper_rt` and `-- playback` (neighbours sharing `inp`).
- [ ] **Step 5:** `scripts/check-file-sizes.sh`. **Commit** `Arranger tracks: the engine plays regions`.

### Task 4: Export

**Files:**
- Modify: `crates/engine/src/export.rs` (`playing` ~:102, `sound_is_empty` ~:215)
- Create: `crates/engine/src/tests/region_export.rs`; modify `crates/engine/src/tests/mod.rs`

**Interfaces — Consumes:** Task 1's `seconds_between`, `tick_after`; Task 3's playback.

In `playing` for `Range::Sections(a, b)`: each region is shifted back by the range's start; one starting before the range has its `start` advanced by the frames that fall before it (`seconds_between × rate`) and its position set to 0; one wholly outside is dropped; one reaching past the range's end has `frames` cut there. Pattern clips are **not** touched (spec: a separate fix).

- [ ] **Step 1: Failing tests:**
  - `a_range_export_has_the_regions_in_it`: three one-bar sections, a region across bars 2–3; exporting section 2 alone gives the region's audio from its own start; exporting section 3 alone gives it from one bar in (ramp file → first value ≈ the bar's worth), and the render is one bar long.
  - `a_sound_with_only_regions_is_exportable`: `!sound_is_empty` and it is in `exportable_sounds`.
- [ ] **Step 2: Run, expect failure:** `mise exec -- cargo test -p deckard-engine --lib -- region_export`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect pass**; then `-- export`.
- [ ] **Step 5: Commit** `Arranger tracks: exports and stems have regions`.

### Task 5: Region edits in the app

**Files:**
- Create: `apps/viewer/src/regions_ui.rs`, `apps/viewer/src/regions_ui_tests.rs`
- Modify: `apps/viewer/src/layout.rs` (`Act::Region(usize, usize, usize, RegionAct)`, `Act::DropAudio(usize, usize, i64, std::path::PathBuf)`, their arms: `app.region_act(g, s, i, a)` and `app.drop_audio(g, s, tick, path)`), `apps/viewer/src/main.rs` (`mod regions_ui; #[cfg(test)] mod regions_ui_tests;`)

**Interfaces — Consumes:** Task 2's `set_regions`, `move_region`, `stored_path`.

**Interfaces — Produces:**

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum RegionAct {
    Select,
    /// To sound (group, sound) at this tick.
    Move((usize, usize), i64),
    /// The start edge to this tick: `position` and `start` move together.
    TrimStart(i64),
    /// The end edge to this tick.
    TrimEnd(i64),
    Split(i64),
    Duplicate,
    Delete,
}
impl App {
    pub(crate) fn region_act(&mut self, g: usize, s: usize, i: usize, act: RegionAct);
    pub(crate) fn drop_audio(&mut self, g: usize, s: usize, tick: i64, file: std::path::PathBuf);
    /// The selected region and the Groups open in the Song view (this feature's own state).
    pub(crate) fn selected_region(&self) -> Option<(usize, usize, usize)>;
    pub(crate) fn group_open(&self, g: usize) -> bool;
    pub(crate) fn toggle_group_open(&mut self, g: usize);
}
```

The selection and the open Groups live in this file's own state (a `thread_local!` struct, as `apps/viewer/src/looper.rs` keeps its), not on `App`; cleared when a project is opened.

Rules: undo labels "Add Audio Clip", "Move Audio Clip", "Trim Audio Clip", "Split Audio Clip", "Duplicate Audio Clip", "Delete Audio Clip". Tick↔frame conversions use `region::seconds_between` × `rate`. `TrimStart` clamps so `position >= 0`, `start >= 0` and at least 1 frame remains; `TrimEnd` clamps so `start + frames <= length` and at least 1 frame remains. `Split` at a tick inside the region makes two regions of the same file meeting there. `Duplicate` places the copy at the region's `end`. `drop_audio` reads the file's rate and length with `deckard_engine::sample::Sample::load`; a file that doesn't load sets `self.status` and adds nothing.

- [ ] **Step 1: Failing tests** in `regions_ui_tests.rs` (an `App` as `apps/viewer/src/looper_tests.rs` makes one; WAVs in a tempdir):
  - `dropping_a_file_makes_a_region_of_the_whole_file` (position, rate, length, frames, relative path when the project is saved beside it).
  - `move_to_another_sound_and_undo`.
  - `trimming_the_start_keeps_the_audio_in_place`: `TrimStart(position + 480)` at 120 BPM / 48 kHz → `position += 480`, `start += 12_000`, `frames -= 12_000`.
  - `trims_are_clamped` (Review Focus 5): `TrimStart` past the end leaves 1 frame; `TrimStart(-960)` on a region at 0 changes nothing; `TrimEnd` before the start leaves 1 frame; `TrimEnd` far past the file's end stops at `length`.
  - `split_makes_two_that_meet`: frames sum to the original, second `start` = first `start + frames`.
  - `duplicate_follows_the_region`, `delete_leaves_the_file`.
  - `an_unreadable_file_adds_nothing_and_says_so`.
- [ ] **Step 2: Run, expect failure:** `mise exec -- cargo test -p deckard --bin deckard -- regions_ui` (the app builds slowly: run in the background).
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect pass.** `scripts/check-file-sizes.sh`.
- [ ] **Step 5: Commit** `Arranger tracks: adding and editing regions`.

### Task 6: The Song view's rows

**Files:**
- Create: `apps/viewer/src/layout/song_rows.rs`, `apps/viewer/src/layout/song_rows_tests.rs`, `apps/viewer/src/tests/song_rows.rs`
- Modify: `apps/viewer/src/layout/song.rs` (the four places that write `g as f32 * ROW`: the header loop ~:34, track backgrounds ~:242, section pattern blocks ~:326, `clip_lanes` ~:427; the scroll height ~:31), `apps/viewer/src/layout.rs` (`mod song_rows;` only if `song.rs` can't declare it), `apps/viewer/src/tests/mod.rs`

**Interfaces — Consumes:** Task 5's `group_open`, `toggle_group_open`.

**Interfaces — Produces:**

```rust
pub(super) const SOUND_ROW: f32 = 40.0;
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Row { Group(usize), Sound(usize, usize) }
pub(super) struct Rows { /* each row and its top, from 0 */ }
impl Rows {
    pub(super) fn of(p: &Project, open: &dyn Fn(usize) -> bool) -> Rows;
    pub(super) fn group_top(&self, g: usize) -> f32;
    pub(super) fn sound_top(&self, g: usize, s: usize) -> Option<f32>;   // None while its Group is closed
    pub(super) fn height(&self) -> f32;                                    // every row, plus one ROW for "+"
    pub(super) fn at(&self, y: f32) -> Option<Row>;
    pub(super) fn iter(&self) -> impl Iterator<Item = (Row, f32)> + '_;
}
```

A Group row stays `ROW` (24) high. An open Group is followed by a `SOUND_ROW` row for each of its Sounds that has something loaded or has regions, plus every Sound up to the last such one (so empty Sounds between used ones show; trailing empty ones don't).

In the view: a disclosure triangle at the left of each Group's header toggles it; Sound rows show the Sound's name and colour in the column and a plain background lane (the Group's pattern blocks and pattern clips stay on the Group's row only). A closed Group's lane shows a 3 px strip along its bottom, in each Sound's colour, across every region's span.

- [ ] **Step 1: Failing unit tests** in `song_rows_tests.rs`: `all_closed_is_todays_layout` (`group_top(g) == g × 24`, `height == (groups + 1) × 24`); `an_open_group_pushes_the_next_down` (two used Sounds → next Group's top `24 + 80 + …`); `at_finds_the_row`; `trailing_empty_sounds_are_not_listed`.
- [ ] **Step 2: Failing harness tests** in `tests/song_rows.rs` (as `tests/song_coverage.rs` drives the Song view): `the_triangle_opens_a_groups_sounds` (click it; the Sound's name is drawn under the Group; the next Group's header moved down); `a_closed_group_shows_where_its_audio_is`.
- [ ] **Step 3: Run, expect failure:** `mise exec -- cargo test -p deckard --bin deckard -- song_rows`.
- [ ] **Step 4: Implement.** Existing Song-view tests must still pass untouched: run `-- song_coverage` and `-- song_ui`.
- [ ] **Step 5: Commit** `Arranger tracks: a Group opens to its Sounds in the Song view`.

### Task 7: Regions in the Song view

**Files:**
- Create: `apps/viewer/src/layout/song_regions.rs`, `apps/viewer/src/tests/song_regions.rs`
- Modify: `apps/viewer/src/layout/song.rs` (one call to draw the region layer after `clip_lanes`), `apps/viewer/src/layout/song_menus.rs` (a region's menu: Split, Duplicate, Delete), `apps/viewer/src/regions_ui.rs` (waveform peaks: computed on a worker thread, cached by path and range in this feature's state, as `App::update_loop_peaks` does for loops; the missing-file notice), `apps/viewer/src/tests/mod.rs`, `DEVELOPMENT.md` (a short "Arranger tracks" section: the model, the field and block section, the engine source, the row geometry)

**Interfaces — Consumes:** Task 5's acts; Task 6's `Rows`.

Behaviour (spec, "The Song view"): model the pointer handling on `clip_lanes` in `song.rs` (body `click_and_drag`, 8 px edge handles, a ghost while dragging, the act pushed on release).

- A region: a block in its Sound's colour, its file's name, its waveform; the selected one outlined.
- Body drag → `RegionAct::Move((g, s) under the pointer via Rows::at, tick)`; a drop on a Group row or a closed Group is refused (no act).
- Left edge → `TrimStart`, right edge → `TrimEnd`.
- Snap to bars as `clip_lanes` does; with Alt held, no snap.
- Keys on the selected region while the Song view has focus: Delete/Backspace → `Delete`; Cmd/Ctrl+D → `Duplicate`; Cmd/Ctrl+E → `Split` at the song's play position when it is inside the region. Check these don't shadow existing Song-view shortcuts in `keys.rs`; if one does, keep the existing one and put the region's command in the menu only.
- Right-click → the menu; Split there splits at the pointer.
- Drops onto a Sound row: the Browser's `DraggedFile`, the Sampling page's `DraggedTake`, and files dragged from the OS (`i.raw.dropped_files`, as `main.rs` ~:15489 reads them) → `Act::DropAudio(g, s, snapped tick, path)`.
- A region whose file isn't found: hatched, with the file's name; on opening a project, `status` names how many are missing, once.

- [ ] **Step 1: Failing harness tests** in `tests/song_regions.rs`: `a_dropped_file_becomes_a_region_on_that_row`; `dragging_moves_it_along_and_to_another_row`; `dragging_an_edge_trims_it`; `alt_frees_the_snap`; `the_menu_splits_at_the_pointer`; `delete_removes_the_selected_region`; `a_missing_file_is_drawn_and_said_once` (Review Focus 3); with `DECKARD_RENDER_DIR` set, save `song-regions.png` (an open Group, two Sounds, three regions) for the manual.
- [ ] **Step 2: Run, expect failure:** `mise exec -- cargo test -p deckard --bin deckard -- song_regions`.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run, expect pass**; rerun `-- song_rows`, `-- song_coverage`, `-- regions_ui`. Look at `song-regions.png` with Read.
- [ ] **Step 5:** `mise run lint`. **Commit** `Arranger tracks: audio clips in the Song view`.

---

After the last task: the whole-branch review, then the pull request with the `pull-request` skill (it needs a manual section: the Song view's audio clips, and that a project saved from Maschine loses them).
