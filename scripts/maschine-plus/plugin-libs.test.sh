#!/usr/bin/env bash
# Tests plugin-libs.sh with stand-in libraries: those the drive lacks are copied, its own
# are left alone, and one that can't be found stops it.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
T="$(mktemp -d)"
trap 'rm -rf "$T"' EXIT
mkdir -p "$T/from" "$T/root/usr/lib"
for lib in $(sed -n '/^LIBS="/,/"$/p' "$HERE/plugin-libs.sh" | tr -d '"' | sed 's/^LIBS=//'); do echo "ours" > "$T/from/$lib"; done
echo "theirs" > "$T/root/usr/lib/libxcb.so.1"

DECKARD_PLUGIN_LIBS_FROM="$T/from" "$HERE/plugin-libs.sh" "$T/root"
OUT="$T/root/usr/lib/deckard/plugin-libs"
for lib in libX11.so.6 libGL.so.1 libwayland-client.so.0; do
    [ -x "$OUT/$lib" ] || { echo "not ok $lib is copied"; exit 1; }
done
echo "ok the libraries it lacks are copied"
if [ -e "$OUT/libxcb.so.1" ] || ! grep -q theirs "$T/root/usr/lib/libxcb.so.1"; then echo "not ok its own are left alone"; exit 1; fi
echo "ok its own are left alone"
rm "$T/from/libGL.so.1" "$OUT/libGL.so.1"
if DECKARD_PLUGIN_LIBS_FROM="$T/from" "$HERE/plugin-libs.sh" "$T/root" 2>/dev/null; then echo "not ok a missing one stops it"; exit 1; fi
echo "ok a missing one stops it"
