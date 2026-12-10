# Task 5 report
Moved sidechain_sources, sidechain_listeners, sound_feeds_sidechain, sidechain_index (bodies and docs verbatim, now pub(crate)) from crates/engine/src/lib.rs to new crates/engine/src/sidechain.rs. lib.rs: `mod sidechain;`, a `use sidechain::{...}`, and sound_bus_id made pub(crate). fx::sidechain paths unaffected (different module path).
lib.rs lines: 8002 -> 7910.
Tests: `cargo test --offline -p deckard-engine --lib --tests`: 828 passed, 0 failed, 11 ignored. (Plain `-p deckard-engine` fails compiling the examples asio-probe/audio-latency/audio-info on unresolved devices/output imports; identical on the untouched tree, pre-existing.)
`mise run lint`: passes (file sizes ok).
