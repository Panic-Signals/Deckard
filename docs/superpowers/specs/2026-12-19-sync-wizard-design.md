# The sync, step by step

Builds on [2026-12-18-sync-mirror-design.md](2026-12-18-sync-mirror-design.md) and
[2026-12-18-stick-storage-design.md](2026-12-18-stick-storage-design.md). What is copied,
and where to, stays as they have it; this replaces the window.

## Intent

Syncing with a Maschine+ should explain itself. One long window of lists becomes an
installer: a button in the header, a step at a time, each with a picture and a sentence on
what it does, then a progress bar.

Not goals: changing how files are matched or placed; playing VST2 (offered here once the
`vst2-host` branch is merged).

## Approaches

- **Help text and icons in the present window.** It stays one long list.
- **A step-by-step window over the same job, survey and store (chosen).**

## The steps

1. **Connect**: a drawing of the Maschine+, the units found, pairing. Address and card
   reader under *Other ways to connect*. With a unit paired it connects by itself.
2. **Projects**: projects (with the samples each brings, and those not found), groups,
   sounds, presets, other files.
3. **Samples**: Maschine samples, recordings, exports, and the person's own folders.
4. **Libraries**: NI's artwork as tiles, in shelves by what plays them (Maschine, Kontakt,
   Reaktor, Massive, plain samples). Those there already say so. Those only for plug-ins
   the Maschine+ can't run are left out, with their number and names given, and are not
   sent even if an earlier version ticked them. A library a chosen project needs is offered.
5. **Plug-ins**: Linux VST3 bundles, and the folder they are kept in.
6. **Review**: what goes, USB stick or SD card, what comes back, and what a sync would copy
   now, worked out as the sync itself works it out. Too large is said here.

Then **syncing** (bar, current file, time left; it goes on with the window closed) and
**done** (what was copied, and everything that failed).

## Decisions

- The header's button shows from 1340 points across, with its word from 1500; below, the
  transport needs the room and the File menu has it.
- With choices from an earlier sync it opens at Review. Every step can be clicked.
- The first time, projects, groups, sounds, presets, samples, recordings and pictures are
  ticked; libraries aren't, as they are tens of GB.
- A shelf is decided by the files in the library: `.mxgrp`, `.mxsnd` or `.mxprj` Maschine;
  `.nki`, `.nkm`, `.nksn` or `.nkx` Kontakt; `.ens`, `.nrkt`, `.ism`, `.nksr` or `.rkplr`
  Reaktor; `.nmsv` Massive; only audio, samples; else left out.
- The time is worked out from the last sync's speed, remembered; before one, 3 MB/s over
  Wi-Fi (measured) and 20 MB/s in a card reader.
