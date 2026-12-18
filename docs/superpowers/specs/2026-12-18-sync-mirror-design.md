# Sync: the Maschine+ browses what the desktop browses

Builds on [2026-12-18-desktop-sync-design.md](2026-12-18-desktop-sync-design.md).

## Intent

After a sync, browsing on the Maschine+ shows what DECKARD's browser shows on the
computer: the same libraries, the same user content, in the same folders, in the same
order, with the same pictures and previews. The sync window is chosen by kind (as the
browser groups things), not by folder, and a person who wants everything presses one
button.

## Goals

- Everything the desktop browser shows that can run on the Maschine+ goes over, in the
  folder layout the desktop has:
  - NI libraries: `Native Instruments/<library folder>` (as now, whole).
  - User folders: `Documents/Native Instruments/{Maschine 3, Maschine 2, User Content}` →
    `Native Instruments/{Maschine 3, Maschine 2, User Content}` on the card.
  - Pictures: `NI Resources/image` → `Native Instruments/NI Resources/image`.
  - Previews: beside the presets (they travel with them) and the Native Browser Preview
    Library (a library, sent whole).
- The window is grouped by kind: **Projects** (each pickable), **Groups**, **Sounds**,
  **Samples** (Samples, Recordings, Exports), **Effect & instrument presets** (Plug-ins
  folders, User Content), **Libraries** (each pickable), **Linux plug-ins** (each
  pickable), **Pictures & previews**, and **Other files** (anything else in the user
  folders). Each shows its count and size.
- **Sync all** ticks every kind, project, library and Linux plug-in, then syncs. If it
  won't fit, nothing is copied and the window says how much is needed and free.
- Groups and sounds take the samples they name with them, as projects do.
- Maschine 2 projects are offered and go to `Maschine 2/Projects`; ones made there on the
  Maschine+ come back to the desktop's Maschine 2 folder.
- The Maschine+ reads the card as the desktop reads its installs: each library folder on
  the card is an installation (its packed artwork and `PAResources` pictures used), the
  card's `NI Resources/image` gives product and preset pictures, the preview library on
  the card plays previews. `NI Resources` is not listed as a library.
- Order is by name on both sides already: same files, same order.

## Non-goals

- NI's own browser database (komplete.db3): its paths are the computer's; the Maschine+
  indexes the files themselves.
- Splitting a library by kind: a library's groups need its samples.
- Plug-in preset caches of desktop-only plug-ins.

## Approaches considered

1. **Kinds over the existing folder mirror (chosen).** Files are still copied to the same
   place they are on the desktop; the window only groups them by kind. The layout is
   identical, so everything the browser finds on the desktop it finds on the card.
2. Copy by kind into new folders (all groups in one folder…). Rejected: the layout would
   differ, relative sample paths (Maschine's user-folder references) would break, and the
   browser would not look the same.
3. Copy whole user folders with no choice. Rejected: the person asked to choose by kind.

## Decided

- Maschine 2 content keeps its own folder (the person: "in the same directories").
- Old saved choice `user_content: true` becomes Groups, Sounds, Samples, Presets ticked.
- A sample a group, sound or project names relative to a user folder goes to that user
  folder on the card; one named by full path goes to `DECKARD/From Desktop/…` (as now).
- On the Maschine+, the card's library folders become installations through a new
  discovery source fed from `DECKARD_CONTENT`; the appliance excludes `NI Resources` from
  libraries.

## Left to the builder

- Whether the Maschine+ also needs those folders in `library_folder` settings once they
  are installations (avoid listing a library twice).
- Exact wording and sizes in the window.
