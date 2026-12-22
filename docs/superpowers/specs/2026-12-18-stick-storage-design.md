# The USB stick as the Maschine+'s storage

Builds on [2026-12-18-sync-mirror-design.md](2026-12-18-sync-mirror-design.md).

## Intent

DECKARD's drive has a data partition of nearly the whole stick (99 GB on a 128 GB one)
that holds only settings. It becomes the main storage; the SD card is optional, for what
it has already (NI's downloads among it) and for who wants more room or faster loading.

Measured on a Maschine+: the stick reads 40 MB/s (its port is USB 2, so a faster stick
doesn't help), the card 80 MB/s. 40 MB/s plays samples; large kits load slower.

## Approaches

- **One merged tree, the Maschine+ choosing where a file goes.** The desktop couldn't say
  what fits before it starts.
- **The stick beside the card, as the folder `USB stick` of what's served (chosen).** The
  same layout under it (`USB stick/Native Instruments/…`). Listing, sending, fetching and
  the FILES pages work on it as on any folder; an older desktop or Maschine+ doesn't see it
  and goes on with the card.

## Stages

Writing a DECKARD image erases the stick, so what can't be sent again waits for an update
that keeps it.

1. **Libraries, pictures and Linux plug-ins** go to the stick, or to the card if the
   person chooses so. One the card has in part or whole goes on there: never two copies.
   The window shows both free spaces, and each is checked before anything is copied.
   Both are one list in the browser.
2. **An update that leaves the data partition alone.**
3. **Projects and user content** on the stick, and starting without a card.

## Constraints

- The stick's files: `/data/deckard/files` (`DECKARD_STORAGE`), with a `Native Instruments`
  folder as the card has. 1 GB is kept back, so settings and the session can always be
  written.
- Nothing already on the card is moved.
