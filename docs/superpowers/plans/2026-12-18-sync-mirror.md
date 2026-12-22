# Sync mirror Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** After a sync the Maschine+ browser shows what the desktop browser shows, chosen in the window by kind, with Sync all.

**Architecture:** The desktop side keeps copying each file to the same relative place it has
on the computer; `plus/desk.rs` learns the three user folders and classifies their files by
kind; `plus/job.rs` sends by kind and plans projects per user folder; the window shows
kinds. The Maschine+ side gains an ni-content discovery source that turns each card
library folder into an installation, so pictures and previews follow existing code.

**Tech Stack:** Rust, egui 0.36, egui_kittest; crates `deckard-ni-content`, app `apps/viewer`.

**Spec:** docs/superpowers/specs/2026-12-18-sync-mirror-design.md

## Global Constraints

- Tests in their own files (`plus/*_tests.rs`, `crates/ni-content/src/*_tests.rs` or its tests folder); nothing new in `main.rs`.
- Card layout: `Native Instruments/{Maschine 3, Maschine 2, User Content, NI Resources/image, <library>}`.
- Run targeted tests only (`cargo test -p deckard --bin deckard plus::`, `-p deckard-ni-content`).
- Don't raise `scripts/file-size-limits.txt` limits.

## Review Focus

- A user folder missing on the desktop (no Maschine 2): kinds still work, nothing sent for it.
- Records from an earlier sync (all Maschine 3) still match after projects are planned per folder.
- A group whose samples are in a library not chosen: group goes, library warned (as projects).
- Sync all when it won't fit: refused before copying, with needed and free.
- The Maschine+ with a library both in settings and as an installation: listed once.

---

### Task 1: User folders and kinds (desktop)

**Files:** Modify `apps/viewer/src/plus/desk.rs`; Test `apps/viewer/src/plus/desk_tests.rs`

**Interfaces — Produces:**
- `pub(crate) enum Kind { Projects, Groups, Sounds, Samples, Presets, Other }` with `key()`/`from_key()` strings `"projects" "groups" "sounds" "samples" "presets" "other"` and `label()`.
- `pub(crate) struct UserFolder { pub path: PathBuf, pub card: String }`; `user_folders(user: &Path) -> Vec<UserFolder>`: `user`, its sibling `Maschine 2`, sibling `User Content`, those that exist, `card` = `Native Instruments/<folder name>`.
- `kind_of(folder: &UserFolder, rel: &str) -> Kind`: User Content → Presets; else by first component: Projects, Groups, Sounds, `Samples|Recordings|Exports` → Samples, `Plug-ins` → Presets, else Other. Skips `From Maschine+/`.
- `user_files(folders: &[UserFolder]) -> Vec<(PathBuf, String, Stamp, Kind)>` (replaces `user_content`).
- `projects(folders, recent)` offers `.mxprj` under each folder's `Projects`.

- [ ] Test `kinds_follow_the_browsers_folders`: a temp `Maschine 3` with `Groups/a.mxgrp`, `Sounds/b.mxsnd`, `Recordings/r.wav`, `Plug-ins/p.nksf`, `Test/x`, sibling `Maschine 2/Samples/s.wav`, `User Content/Massive/m.nksf`; assert each file's card path (`Native Instruments/Maschine 2/Samples/s.wav`…) and kind.
- [ ] Run, fail; implement; pass; commit.

### Task 2: Samples of groups, sounds and projects in any user folder

**Files:** Modify `plus/desk.rs` (`needs`), `plus/job.rs` callers; Test `plus/desk_tests.rs`

**Interfaces:** `needs(files, item, folders: &[UserFolder], libraries) -> (Vec<(PathBuf, String)>, Vec<String>)`; a found file under a folder's `path` goes to its `card`/rel.

- [ ] Test `a_maschine_2_projects_user_folder_sample_goes_to_maschine_2` and keep `a_sample_in_the_user_folder_goes_with_its_project`.
- [ ] Check `Files::refs` reads a real `.mxgrp`/`.mxsnd` (parse with `mxprj::Project::parse`); if not, read them as the browser does. Test with a group fixture from the repo's test data if one exists.
- [ ] Implement, pass, commit.

### Task 3: Saved choices by kind

**Files:** `plus/store.rs`, `plus/store_tests.rs`

- [ ] `Store.kinds: Vec<String>` and `pictures: bool`, replacing `user_content`; reading `"user_content": true` gives `groups, sounds, samples, presets`. Test `an_old_choice_of_my_content_becomes_its_kinds`.
- [ ] Implement, pass, commit.

### Task 4: The job by kind, projects per folder, Sync all

**Files:** `plus/job.rs`, `plus/job_tests.rs`, `plus.rs`

**Interfaces:** `Choice { folders: Vec<UserFolder>, kinds: Vec<Kind>, pictures: Option<PathBuf>, … }` (drop `user_dir`, `user_content`); `Survey.kinds: Vec<(Kind, usize, u64)>` (count, bytes); `App::plus_sync_all()` ticks every kind, project, library and plug-in, saves, syncs.

- [ ] Projects planned per user folder: `plan::projects` once per folder with `home = folder/Projects`, `card_dir = folder.card + "/Projects"`, records and card listing filtered to that prefix. Test `a_maschine_2_project_goes_to_maschine_2_and_comes_back_there`.
- [ ] Groups and sounds sent with their samples (Task 2's `needs`). Test `a_group_takes_its_samples`.
- [ ] Pictures: every file of the pictures dir to `Native Instruments/NI Resources/image/…`. Test in the sync test.
- [ ] Survey counts kinds. Test extends `a_survey_shows_sizes…`.
- [ ] Commit.

### Task 5: The window by kind

**Files:** `plus/window.rs`, `plus/window_tests.rs`

- [ ] Rows: Projects (expand: each), Groups, Sounds, Samples, Effect & instrument presets, Other files, Libraries (expand: each), Linux plug-ins (expand), Pictures & previews; each `[x] label (count, size)`. Bar: **Sync now**, **Sync all**, Refresh, free space.
- [ ] Test `sync_all_ticks_everything` (press Sync all in a harness with a Reader target on temp dirs; store has every kind, project and library). Keep `sync_stays_in_sight…`. Render and look.
- [ ] Commit.

### Task 6: The Maschine+ reads the card as installations

**Files:** `crates/ni-content/src/catalog.rs` (+ new `folders.rs`, tests), `apps/viewer/src/appliance.rs`

**Interfaces:** `DiscoveryRequest.content_folders: Vec<PathBuf>` from `DECKARD_CONTENT`; `folders::discover(&[PathBuf]) -> DiscoveryReport`: each subfolder not in the non-library list → `Installation::registered("folders", name, Some(dir), None)` with `image_roots` + `<content>/NI Resources/image`; source `"folders"` complete.
- [ ] Test in ni-content: two libraries and `NI Resources`, `Maschine 3` → two installations, each with the image root.
- [ ] `NOT_LIBRARIES` gains `NI Resources`; the appliance stops adding card libraries to `library_folder` if the browser lists them twice (check `native_scan` dedupe; test).
- [ ] Commit.

### Task 7: Docs and the unit

- [ ] docs/maschine-plus.md sync section: kinds, Sync all, pictures.
- [ ] Build for the Maschine+, install, sync from the desktop, compare browsers.
