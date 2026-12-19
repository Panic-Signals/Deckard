#!/usr/bin/env bash
# Build DECKARD's Linux x86-64 binary for the Maschine+ (build-deckard.sh) in an Ubuntu
# 22.04 container (glibc 2.35, the unit's), from any machine with Docker (on Apple silicon
# it runs emulated). The Rust is the one mise.toml pins.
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
        RUSTUP_TOOLCHAIN="$RUST" scripts/maschine-plus/build-deckard.sh "${@:-/out/deckard}"
    ' deckard-build "$@"
[ "${1:-}" = test ] || echo "dist/maschine-plus/deckard"
