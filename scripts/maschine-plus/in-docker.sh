#!/usr/bin/env bash
# Runs a command as root in the Maschine+ build environment (Ubuntu 22.04, x86-64), with
# loop devices, for the scripts here that need Linux. The repository is mounted at the
# same path, so paths inside it work unchanged. The Docker volume deckard-plus-work is
# /work (DECKARD_PLUS_WORK), a Linux filesystem that keeps sparse images sparse.
#
#   scripts/maschine-plus/in-docker.sh <command> [args...]
set -euo pipefail
REPO="$(cd "$(dirname "$0")/../.." && pwd)"
IMAGE="deckard-plus-build:$(shasum -a 256 "$REPO/scripts/maschine-plus/build.Dockerfile" | cut -c1-12)"
docker image inspect "$IMAGE" >/dev/null 2>&1 \
    || docker build --platform linux/amd64 -t "$IMAGE" -f "$REPO/scripts/maschine-plus/build.Dockerfile" "$REPO/scripts/maschine-plus"
exec docker run --rm --privileged --platform linux/amd64 -v "$REPO:$REPO" -v deckard-plus-work:/work \
    -e DECKARD_PLUS_WORK=/work -w "$PWD" "$IMAGE" "$@"
