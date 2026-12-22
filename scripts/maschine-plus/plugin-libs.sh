#!/usr/bin/env bash
# The libraries Linux plug-ins with a window of their own are linked to (X11, OpenGL,
# Wayland). The Maschine+ has no desktop, so NI's system lacks them, and without them a
# plug-in can't even be loaded to make sound; its window is never opened. Only those the
# system lacks are copied, so nothing of its own is replaced. deckard.service looks for
# them in /usr/lib/deckard/plugin-libs.
#
#   scripts/maschine-plus/plugin-libs.sh <the drive's root folder>
#
# Copies them from the machine it runs on: Ubuntu 22.04 (glibc 2.35, the Maschine+'s),
# the build environment of build.Dockerfile.
set -euo pipefail
ROOT="${1:?usage: plugin-libs.sh <root folder>}"
FROM="${DECKARD_PLUGIN_LIBS_FROM:-/usr/lib/x86_64-linux-gnu}"
OUT="$ROOT/usr/lib/deckard/plugin-libs"
LIBS="libX11.so.6 libX11-xcb.so.1 libXau.so.6 libXdmcp.so.6 libXext.so.6 libXfixes.so.3 libXrender.so.1
    libXcursor.so.1 libXrandr.so.2 libXi.so.6 libXinerama.so.1 libbsd.so.0 libmd.so.0
    libGL.so.1 libGLX.so.0 libGLdispatch.so.0 libEGL.so.1
    libwayland-client.so.0 libwayland-cursor.so.0 libwayland-egl.so.1 libxkbcommon.so.0 libxkbcommon-x11.so.0
    libxcb.so.1 libxcb-cursor.so.0 libxcb-icccm.so.4 libxcb-image.so.0 libxcb-keysyms.so.1 libxcb-randr.so.0
    libxcb-render.so.0 libxcb-render-util.so.0 libxcb-shm.so.0 libxcb-util.so.1 libxcb-xfixes.so.0 libxcb-xkb.so.1"

mkdir -p "$OUT"
for lib in $LIBS; do
    if [ -e "$ROOT/usr/lib/$lib" ] || [ -e "$ROOT/lib/$lib" ]; then continue; fi
    [ -e "$FROM/$lib" ] || { echo "plugin-libs: no $FROM/$lib" >&2; exit 1; }
    install -m 755 "$(readlink -f "$FROM/$lib")" "$OUT/$lib"
    # Its licence goes with it.
    package="$(dpkg -S "$FROM/$lib" 2>/dev/null | head -n 1 | cut -d: -f1 || true)"
    if [ -n "$package" ] && [ -f "/usr/share/doc/$package/copyright" ]; then
        install -D -m 644 "/usr/share/doc/$package/copyright" "$ROOT/usr/share/doc/deckard/plugin-libs/$package"
    fi
done
