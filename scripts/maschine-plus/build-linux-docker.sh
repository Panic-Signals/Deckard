#!/usr/bin/env bash
# Build DECKARD's Linux x86-64 binary for the Maschine+ in an Ubuntu 22.04 container
# (glibc 2.35, the unit's), from any machine with Docker (on Apple silicon it runs
# emulated). The Rust is the one mise.toml pins.
#
#   scripts/maschine-plus/build-linux-docker.sh                 # the binary
#   scripts/maschine-plus/build-linux-docker.sh test <args>     # cargo test <args> there
#
# Output: dist/maschine-plus/deckard
# Caches (on this machine, not in Docker's disk): dist/maschine-plus/build/.
set -euo pipefail

cd "$(dirname "$0")/../.."
RUST="$(sed -n 's/^rust = { version = "\([^"]*\)".*/\1/p' mise.toml)"
[ -n "$RUST" ] || { echo "no pinned Rust in mise.toml" >&2; exit 1; }
mkdir -p dist/maschine-plus/build/cargo dist/maschine-plus/build/target

IMAGE="deckard-plus-build:$(shasum -a 256 scripts/maschine-plus/build.Dockerfile | cut -c1-12)"
docker image inspect "$IMAGE" >/dev/null 2>&1 \
    || docker build --platform linux/amd64 -t "$IMAGE" -f scripts/maschine-plus/build.Dockerfile scripts/maschine-plus

# SYS_NICE: the engine tests real-time scheduling.
docker run --rm --platform linux/amd64 --cap-add sys_nice \
    -v "$PWD":/src:ro \
    -v "$PWD/dist/maschine-plus":/out \
    -v "$PWD/dist/maschine-plus/build/cargo":/cargo \
    -v "$PWD/dist/maschine-plus/build/target":/target \
    -e RUST="$RUST" \
    "$IMAGE" bash -euo pipefail -c '
        export DEBIAN_FRONTEND=noninteractive CARGO_HOME=/cargo/home RUSTUP_HOME=/cargo/rustup CARGO_TARGET_DIR=/target
        export PATH="$CARGO_HOME/bin:$PATH"
        if ! command -v rustup >/dev/null; then
            curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain "$RUST" >/dev/null
        fi
        rustup toolchain install "$RUST" --profile minimal >/dev/null
        cd /src
        # The C++ runtime linked in: Ubuntu 22.04 links GCC 12 libstdc++ (GLIBCXX_3.4.30),
        # newer than the GCC 11 one NativeOS ships (3.4.29).
        export CXXSTDLIB="static:-bundle=stdc++"
        if [ "${1:-}" = test ]; then
            shift
            exec cargo +"$RUST" test --locked "$@"
        fi
        # NativeOS keeps the loader in /lib (it has no /lib64). With --target the flag
        # reaches DECKARD only, not the build scripts, which run here.
        T=x86_64-unknown-linux-gnu
        export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="-C link-arg=-Wl,--dynamic-linker=/lib/ld-linux-x86-64.so.2"
        cargo +"$RUST" build --release --locked --target "$T" -p deckard
        install -m 755 "/target/$T/release/deckard" /out/deckard
    ' deckard-build "$@"
[ "${1:-}" = test ] || echo "dist/maschine-plus/deckard"
