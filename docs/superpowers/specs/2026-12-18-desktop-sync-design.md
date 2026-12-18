# Desktop ↔ Maschine+ sync — design

## Why

The Maschine+ running DECKARD is a standalone instrument, but the person's libraries,
sounds and projects live on their desktop. Today they get onto the Maschine+ by copying to
the SD card by hand. The desktop app should find the Maschine+ on the network and send it
what it needs; projects made or changed on the Maschine+ should come back to the desktop.

## Goals

- The desktop app finds a Maschine+ running DECKARD on the same network by itself; an
  address can also be typed (another subnet, mDNS blocked).
- Pairing: the desktop asks; the Maschine+ shows a 6-digit code on its screen; the person
  types it on the desktop. Only a paired desktop can sync.
- One way to the Maschine+: NI libraries and expansions, the person's own Maschine content
  (presets, samples), projects with every sample they use, and plug-ins that can run there
  (Linux VST3 builds).
- Projects back to the desktop: ones saved or changed on the Maschine+, with samples
  recorded there.
- Only what is missing or changed is copied, and an interrupted sync picks up where it
  stopped (file by file).
- The same compare-and-copy can target the SD card in the desktop's card reader, for the
  first big copy of libraries (far faster than Wi-Fi).
- A project whose plug-in or effect isn't on the Maschine+ loads anyway and says "Not
  available: …" (done: `00fe4841`; a plug-in that throws while loading no longer crashes:
  `e200be9e`).

## Non-goals

- Two-way sync of libraries, presets or plug-ins (the desktop is their source).
- Deleting on the Maschine+: sync adds and replaces, never removes. (The file server
  deletes nothing today; this stays so.)
- Running Mac or Windows plug-ins on the Maschine+ (it is Linux x86-64).
- Activating NI products on the Maschine+. Libraries are copied as files; one that needs
  activation there (some Kontakt libraries) plays only if it is activated.
- Over the internet: the same network only.

## Anti-goals (a failure even if it works)

- An unpaired device on the network can write to or read from the Maschine+ through the
  sync. (The browser file server, Settings ▸ WI-FI ▸ FILES, stays as it is: open while
  switched on, as the person chose.)
- A sync that fills the SD card and leaves a project or library half-written.
- A desktop project overwritten by an older copy from the Maschine+, or work on either side
  lost when both changed.
- Projects rewritten to point at new sample paths: the file stays as Maschine wrote it.

## Approach

Chosen (by the person): **build on the Maschine+'s file server, with a pairing code.**
Considered: rsync over SSH (fast and proven, but needs SSH on with a key or password,
rsync on the unit, and has no Windows counterpart; progress is hard to show), and SD card
only with Wi-Fi for projects (simplest, but the card has to come out for every sync).

## Design

### On the Maschine+ (apps/viewer/src/file_server.rs, a new sync module beside it)

- **Endpoints under `/_deckard/`**, beside the browser pages:
  - `GET /_deckard/hello` (open): `{name, version, paired}`; the desktop's check that it
    found a DECKARD.
  - `POST /_deckard/pair` (open): the Maschine+ makes a 6-digit code, good for 2 minutes
    and one use, and shows it on the controller ("Pairing code 482913", the notice line,
    held while it's good). A new request replaces the code.
  - `POST /_deckard/pair/<code>` (open): with the right code, a new random token (32 bytes,
    hex) is returned and kept in the settings with the desktop's name; wrong codes are
    limited to 5 per code.
  - With `Authorization: Bearer <token>` only: `GET /_deckard/list/<path>` (every file
    under it, recursively: path relative to the card, size, modified time, as JSON),
    `GET /_deckard/space` (free and total bytes on the card), `GET /_deckard/files/<path>`
    and `PUT /_deckard/files/<path>` (a file; `X-Deckard-Modified` sets its modified time;
    folders are made as needed; written beside and renamed into place, as now), and
    `POST /_deckard/rescan` (look for new libraries, below).
  - Paths stay inside the card, as now. Uploads stream to disk (library files run to
    hundreds of MB): never whole in memory.
- **When it runs:** the server runs while FILES is on *or* any desktop is paired. With
  FILES off, only `/_deckard/` answers.
- **Settings ▸ WI-FI** gains PAIRED: how many desktops, and FORGET to forget them all.
- **Found on the network:** the image announces `_deckard._tcp` on port 80 through Avahi
  (a static service file); the hostname stays `deckard-plus.local`.
- **New libraries are found:** the appliance seeds `library_folder` lines only on first
  start. It instead adds, at every start and on `rescan`, each folder in the card's
  `Native Instruments` folder that isn't listed yet (as `content_folders` picks them).

### Where things go on the card

| From the desktop | To the card |
| --- | --- |
| A library or expansion folder (Preferences' library folders, NI's installed content) | `Native Instruments/<its folder name>` |
| Maschine's user folder (presets, user samples) | `Native Instruments/Maschine 3/…` (the same layout) |
| A project | `Native Instruments/Maschine 3/Projects/<name>.mxprj` |
| A sample a project names by full path, not in a library | `DECKARD/From Desktop/<its full path>` (`/Users/a/k.wav` → `DECKARD/From Desktop/Users/a/k.wav`; `C:\x\k.wav` → `…/C/x/k.wav`) |
| A Linux VST3 (a `.vst3` folder holding `Contents/x86_64-linux`) | `Native Instruments/VST/<name>.vst3` |

### Samples found where they were sent

- **On the Maschine+:** when a full-path sample isn't where the project says, the sample
  lookup (crates/engine/src/library.rs `resolve`) also tries the same path under
  `<card>/DECKARD/From Desktop/`. The project file is not changed.
- **On the desktop:** a project from the Maschine+ names samples recorded there by their
  card path (`/run/media/mmcblk0p1/…`). Bringing it back copies those samples into
  `<Maschine 3 user folder>/From Maschine+/<path under the card>`, and the lookup tries
  that folder for a missing path under the card's mount. Again, the file isn't changed.

### On the desktop: the Maschine+ window

- Opened from the menu (Maschine+…). It lists the Maschine+ units found (and one typed by
  address), each with Pair or Sync.
- Sync shows, per category, what would be sent and its size: Libraries (each, chosen one
  by one, since they're large), My Maschine content, Projects (each, chosen; their samples
  come with them), Plug-ins: the Linux VST3 builds found in a **Linux plug-ins folder** (a new desktop
  setting, chosen in the Maschine+ window, where the person keeps Linux downloads) and any
  bundle in the desktop's usual plug-in folders that also holds `Contents/x86_64-linux`
  (decided by the person).
  Then the free space on the card; a sync that wouldn't fit is refused before it starts.
- "Coming back": projects on the Maschine+ that are newer than the desktop's copy, or
  that the desktop doesn't have.
- Compare: a file is sent when it is missing there or its size or modified time differs.
  Projects coming back are compared with what the desktop last sent or fetched (kept in
  the desktop's settings folder): changed only on the Maschine+, it replaces the
  desktop's; changed on both, it comes back beside it as "<name> (Maschine+)".
- Progress (files and bytes), Cancel (what's copied stays; the next sync goes on from
  there). The copying runs off the UI thread.
- Card reader: the same window offers the SD card if it is mounted on the desktop (a
  volume holding `Native Instruments` and `DECKARD/`), and copies there directly with the
  same compare.
- Remembered in the desktop's settings: paired units (name, address, token) and the
  choices made.

## Constraints

- Rust workspace rules (AGENTS.md): the sync's code in its own files, tests in their own
  files, no new state on `App` beyond one field for the feature's struct.
- No new background service on the Maschine+ beyond DECKARD and the Avahi file.
- Plain HTTP on the home network, as the file server now; the token is the guard.

### Projects in both directions

- Listed on the desktop: the projects in its Maschine 3 user folder's Projects (and
  below), and the recent projects wherever they are. A project is known by its desktop
  path; on the card it is `Projects/<name>.mxprj`, or `<name> (2).mxprj` and so on when
  another desktop project of that name got there first.
- One remembered record per project (desktop path, card path, and the size and modified
  time of each side at the last sync) serves both directions.
- A sync brings projects back first, then sends.
- Sending: a project changed only on the desktop replaces the card's. Changed on both
  since the last sync, it goes beside it as "<name> (Desktop)": nothing is overwritten.
  The project open on the Maschine+ (`hello` says which) is never replaced; it goes beside
  as "<name> (Desktop)" too.
- Coming back: to the project's desktop path; one made on the Maschine+ goes to the
  desktop's Maschine 3 Projects folder.

### A project's library that isn't chosen

Before a sync, each chosen project's library samples are checked against the libraries on
the card and those chosen. One that is neither is named on the project's row ("uses Deep
Matter (12 GB), not chosen") with ADD, which chooses that library. Without it the project
still goes, and plays without those samples. (Decided by the person: warn and offer, not
a partial library and not the whole library unasked.)

### Samples a project names by full path

They always go to `DECKARD/From Desktop/<full path>`, even when they are inside Maschine's
user folder and that folder is also sent. A few files may exist twice on the card. In
return, the lookup on the Maschine+ needs one rule, not a map of the desktop's folders.

### The card in a card reader

The appliance makes `DECKARD/` on the card at every start. The desktop offers a mounted
volume that holds `Native Instruments` and `DECKARD/`, and the person can also choose a
volume by hand (for a card that has never been in a Maschine+ running DECKARD).

## Left to the builder

- The mDNS browsing crate for the desktop (one in pure Rust, as `mdns-sd`), and how often
  it looks.
- The JSON shapes beyond the fields named here.
- The window's layout, within the categories and order above.
- How the pairing code shows on the controller (the notice line, or a page of its own if
  it needs more room).

## My calls (to check)

- With FILES off, the server still runs for a paired desktop (only `/_deckard/` answers).
- Libraries are chosen one by one rather than "everything", because of their size.
- Sync never deletes on the Maschine+.
- Both-changed projects come back beside the desktop's copy, not over it, and go out
  beside the card's copy as "<name> (Desktop)".
- The project open on the Maschine+ is never replaced by a sync.
- Projects are known by their desktop path; same-named ones get " (2)" on the card.
- Full-path samples always go under `DECKARD/From Desktop`, even if that means a few
  duplicates.
- The appliance makes `DECKARD/` on the card; a volume can also be chosen by hand.
