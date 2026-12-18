#!/usr/bin/env bash
# Builds DECKARD for the Maschine+ on Linux x86-64 with glibc 2.35 or older (Ubuntu 22.04,
# as NativeOS has): the release workflow runs it on its runner, build-linux-docker.sh in a
# container. Uses the cargo on PATH (rustup's honours RUSTUP_TOOLCHAIN).
#
#   scripts/maschine-plus/build-deckard.sh [out]     # default: dist/maschine-plus/deckard
#   scripts/maschine-plus/build-deckard.sh test <cargo test args>
set -euo pipefail
cd "$(dirname "$0")/../.."

# The C++ runtime linked in: Ubuntu 22.04 links GCC 12's libstdc++ (GLIBCXX_3.4.30),
# newer than the GCC 11 one NativeOS ships (3.4.29).
export CXXSTDLIB="static:-bundle=stdc++"
if [ "${1:-}" = test ]; then
    shift
    exec cargo test --locked "$@"
fi
OUT="${1:-dist/maschine-plus/deckard}"
# NativeOS keeps the loader in /lib (it has no /lib64). With --target the flag reaches
# DECKARD only, not the build scripts, which run on this machine.
T=x86_64-unknown-linux-gnu
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=-Wl,--dynamic-linker=/lib/ld-linux-x86-64.so.2"
# The Maschine+'s Atom has no fused multiply-add: the engine's DSP multiplies and adds
# instead of calling the software routine that stands in for it (crates/engine/src/madd.rs).
cargo build --release --locked --target "$T" -p deckard --features deckard-engine/no-fma
install -D -m 755 "${CARGO_TARGET_DIR:-target}/$T/release/deckard" "$OUT"
echo "$OUT"
