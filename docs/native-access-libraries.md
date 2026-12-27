# Native Access libraries

Deckard discovers **installed** Native Access content and builds its own browser index. Maschine and `komplete.db3` are optional. There is no Native Access login, catalog download, Wine subprocess, or plug-in instantiation during discovery/indexing.

Open **Preferences → Library** to see discovered products, their availability, and refresh status. **Refresh** discovers newly installed or moved products and runs a background scan. Launching Deckard and opening Browser check for changes and reuse a completed index when the library is unchanged. Checks triggered by Browser opens are debounced for five seconds. There is no filesystem watcher.

- **Windows:** read-only `HKLM\SOFTWARE\Native Instruments` registrations in both registry views, using `ContentDir` and optional `ContentVersion`. Executable-only `InstallDir` is not a content library.
- **macOS:** system `/Library/Preferences/com.native-instruments.*.plist` registrations (XML or binary). HFS paths preserve the named volume. If no volume has that name and the same path exists on the startup disk, Deckard uses it there: the startup disk was renamed after the library was installed.
- **Linux:** read-only Wine `system.reg`. Prefix priority is explicit paths in Preferences, `WINEPREFIX`, prefixes identified from yabridgectl's `plugin_dirs`, then `~/.wine`. Drive letters use that prefix's `dosdevices` mappings. Ambiguous case matches and unmapped drives are reported, not guessed. No recursive search of the home directory is performed.

“Additional library folders” remains available for other sample packs. A parent folder overlapping an installed expansion does not create duplicate entries or replace its registered product name with “Libraries”. User-saved entries retain their User classification. Favorites use product-relative identities so a library can move without losing them.

A missing disk or unreadable source does not erase cached native metadata or favorites. A file or folder that cannot be read is reported and keeps its earlier entries; the rest of its library is still indexed. Successful per-product scans publish atomically. Queries run between bounded scan batches, and a newer refresh cancels unfinished work. Refresh completion and issues appear in Preferences; “refreshed” is not reported before scanning finishes.

## Metadata and resources

The browser indexes Maschine projects, groups, sounds, instruments and effects. It also indexes WAV, AIFF/AIFC and MP3 samples, NKS instrument and effect presets, and NKI, NKSN, NMSV, NFM8, NRKT, NBKT, NGRR, NIFX and NKSR files. Files without a supported description use a filename-based entry. Battery NBKT and Guitar Rig NGRR are browse-only formats. The browser loads NIFX presets for Driver, Replika, Replika XT, the three Solid effects, Supercharger, Supercharger GT and Transient Master through the corresponding installed VST3 effect. The embedded rack device type places NKSR files in Instruments or Effects. The index skips content inside packed archives.

To load a factory Reaktor rack (`.nksr`), double-click it under **Instruments** or **Effects** in the Browser. On the Maschine MK3, select the rack in the Browser and press **LOAD**. Instrument racks use the installed **Reaktor 6** VST3 plug-in, and effect racks use **Reaktor 6 FX** VST3. Install the Blocks required by the rack. Deckard saves the loaded rack as normal plug-in state with the project.

For Reaktor factory ensembles (`.ens` and `.rkplr`), the browser lists each supported embedded snapshot as a separate preset. The scanner reads supported NISound v1 snapshot banks, including the wrapped banks in Monark. It uses each visible snapshot’s selector to distinguish programs in the same file. Select a snapshot and choose **Load** to recall it through the installed Reaktor 6 VST3 instrument or Reaktor 6 FX VST3 effect. On Linux, loading uses yabridge and requires the ensemble to be accessible from the plug-in’s Wine prefix. Discovery and indexing work without the plug-in.

Deckard reads portable SoundInfo and NKS metadata for names, banks, vendor/author, types, characters, kind and tempo. Native presets use the embedded instrument or effect flag when available. For example, an FM8 effect preset appears in Effects even though it shares its extension with FM8 instruments. Embedded tempo takes precedence over filename tempo. Deckard reads NKS Characters when present and falls back to playing modes in older NKS descriptions. Audio and plug-in state are skipped; metadata blocks are limited to 4 MiB and total metadata to 16 MiB. Damaged metadata produces a diagnostic.

Factory audio needs a visible embedded description with a bank chain. A product by itself is sufficient, and Bank and Sub-bank can be empty. Hidden resources and audio with no chain stay out of Factory. Older banked samples can have no Type or Character at all. The WAV reader accepts complete metadata chunks within the file even when an older writer left an incorrect RIFF length or omitted a pad byte. Legacy sample SoundInfo XML can supply the description when newer metadata is absent. For eligible samples, legacy sample Type paths can distinguish loops from one-shots. A tagged sample without a kind defaults to One-shots. Deckard translates older Type paths into the visible filters. For example, a file tagged `Drums → Kick → Digital` appears under `Drums → Kick` with the Character `Digital`. The first embedded bank entry supplies the browser product when present. The registered root still owns the file for refresh and favorite identity. Manual sample folders outside registered locations continue to accept untagged audio.

The native scanner omits presets explicitly marked hidden or carrying an ineligible device flag. For native presets, Deckard also reads the SoundInfo description in Massive, FM8, Reaktor, Kontakt, and Battery files, and the XML description in Guitar Rig 6 and 7 rack presets. Deckard resolves structured and legacy tags in the context of the Browser category. Guitar Rig input sources appear as Characters, while rack styles appear under the Multi-FX Type. Exact-path matches in the optional Massive and FM8 product caches can fill missing tag fields. Caches are read only when checkpointed and are found in the active Windows or macOS user profile or the selected Wine prefix. Cache changes trigger refresh of affected entries. A missing cache does not block indexing. After a reader update, the next library refresh rereads cached entries with the new classification rules.

Artwork is discovered from `DECKARD_NI_IMAGE_DIR`, product-local `PAResources/image`, and installation-scoped shared NI Resources. Existing directory/key matches take priority. If none matches, image `.meta` name/vendor aliases are tried (for example `iZotope-Ozone 12 Equalizer`). Only after that does Deckard try Komplete Kontrol’s bundled `PAResources/image`: Windows common-files locations, macOS `/Library/Application Support/Native Instruments`, or the selected Wine prefix’s mapped common-files locations. Komplete Kontrol is optional; these resources do not register another library. Resource discovery and PNG decoding run on the catalog worker. Adjacent `.previews` are preferred; a registered Native Browser Preview Library can supply previews when an existing index provides a reliable preview subpath/UUID. No preview IDs are guessed.

Browser type/character facets feed the existing MK3 touch overlays. Protected content remains encrypted.

## Developer verification

Synthetic fixtures contain no proprietary database, library content, registry dumps, credentials or serials:

```
cargo test -p deckard-ni-content
cargo test -p deckard-library
cargo test -p deckard ni_library_tests
cargo test -p deckard-engine catalog_tests
```

Opt-in read-only checks on a consenting installation:

```
cargo run -p deckard-ni-content --example catalog -- /optional/wine/prefix
cargo run -p deckard-library --example native_catalog -- /optional/wine/prefix
```

The second command uses a temporary Deckard index and never changes the user's index or NI files. Compare names, kinds, tags and counts with a reference Maschine database if available; do not use that database as an installation prerequisite. Native Windows/macOS live runtime validation still needs those platforms; synthetic tests and Windows cross-compilation do not substitute for it.

### Checking Browser results

Export the Factory catalog after scanning the installed products, or export both Factory and User catalogs from a refreshed Deckard index:

```sh
cargo run -p deckard-library --example native_catalog -- --browser-jsonl /optional/wine/prefix > factory.jsonl
cargo run -p deckard-library --example native_catalog -- --browser-index /path/to/library.db3 > browser.jsonl
```

With the audited products installed, replay the Factory search, bank-menu and duplicate Reaktor snapshot checks against a temporary copy of the index:

```sh
DECKARD_BROWSER_TEST_INDEX=/path/to/library.db3 cargo test -p deckard-library --test maschine_browser_checks -- --ignored
```
