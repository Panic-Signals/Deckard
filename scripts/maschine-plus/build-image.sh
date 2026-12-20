#!/usr/bin/env bash
# Builds the DECKARD Maschine+ stick image: NI's Maschine+ developer image (Maschine Plus
# Lab) with DECKARD added, starting at boot, and the base system locked down.
#
#   scripts/maschine-plus/build-image.sh <linux-deckard-binary> [version]
#
# Writes dist/deckard-<version>-maschine-plus.wic (sparse), .wic.bmap and .wic.bz2.
# Write a stick with: bmaptool copy <image>.wic.bz2 /dev/<stick>
# Needs Linux and root (loop devices); elsewhere it runs itself in Docker.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../.." && pwd)"
BIN="${1:?usage: build-image.sh <linux-deckard-binary> [version]}"
VERSION="${2:-$(git -C "$REPO" describe --tags --always --dirty)}"
if [ "$(uname -s)" != Linux ] || [ "$(id -u)" != 0 ]; then
    exec "$HERE/in-docker.sh" "$HERE/build-image.sh" "$BIN" "$VERSION"
fi
# shellcheck source=SCRIPTDIR/base-image.env
. "$HERE/base-image.env"

CACHE="$REPO/dist/maschine-plus/cache"
# The images are sparse: most of their 13.5 GB is empty space, which the bmap leaves out
# so a drive is written in a fraction of the time. A folder shared from a Mac into Docker
# loses the holes (the bmap maps all of it), so there in-docker.sh gives a Docker volume
# (DECKARD_PLUS_WORK) for the image while it's made; the .bmap and .bz2 are written out.
WORK="${DECKARD_PLUS_WORK:-$REPO/dist/maschine-plus/build/work}"
FINAL="$REPO/dist/deckard-$VERSION-maschine-plus.wic"
OUT="$FINAL"
[ -n "${DECKARD_PLUS_WORK:-}" ] && OUT="$WORK/$(basename "$FINAL")"
mkdir -p "$CACHE" "$WORK"

# NI's image, downloaded once and checked.
for f in "$BASE_NAME.wic.bz2" "$BASE_NAME.wic.bmap"; do
    if [ ! -f "$CACHE/$f" ]; then
        curl -fL --retry 3 -o "$CACHE/$f.part" "$BASE_URL/$f"
        mv "$CACHE/$f.part" "$CACHE/$f"
    fi
done
echo "$BASE_SHA256  $CACHE/$BASE_NAME.wic.bz2" | sha256sum -c --quiet
# (Unpacked straight into the new image: a kept copy of NI's would need its room again.)
rm -f "$OUT"
bmaptool copy --bmap "$CACHE/$BASE_NAME.wic.bmap" "$CACHE/$BASE_NAME.wic.bz2" "$OUT"

start="$(sfdisk -d "$OUT" | awk -v n="name=\"$ROOT_NAME\"" 'index($0, n) { sub(/.*start= */, ""); sub(/,.*/, ""); print }')"
[ -n "$start" ] || { echo "build-image: no partition named $ROOT_NAME" >&2; exit 1; }

R="$(mktemp -d)"
LOOP=""
# shellcheck disable=SC2329 # the EXIT trap runs it
cleanup() {
    mountpoint -q "$R" && umount "$R"
    [ -n "$LOOP" ] && losetup -d "$LOOP"
    rmdir "$R"
}
trap cleanup EXIT
LOOP="$(losetup --find --show --offset $((start * 512)) "$OUT")"
mount "$LOOP" "$R"

# DECKARD, its units and the rest of the overlay, owned by root.
install -D -o 0 -g 0 -m 755 "$BIN" "$R/usr/lib/deckard/deckard"
tar -C "$HERE/rootfs" --owner=0 --group=0 -cf - . | tar -C "$R" -xpf - --no-overwrite-dir
chmod 755 "$R/usr/lib/deckard/ssh-keys.sh" "$R/usr/lib/deckard/wifi.sh" "$R/usr/lib/deckard/ssh.sh" \
    "$R/usr/lib/deckard/wifi-stay.sh" "$R/usr/lib/deckard/ni-access.sh" "$R/usr/lib/deckard/ni-licences.sh"
# What Linux plug-ins with windows are linked to, which the base system lacks.
"$HERE/plugin-libs.sh" "$R"
# Wi-Fi keeps to the access point it joined: NetworkManager's dispatcher runs the hook.
ln -sf /usr/lib/deckard/wifi-stay.sh "$R/etc/NetworkManager/dispatcher.d/50-deckard-wifi-stay"

# Its user: the panel and screens (video), sound (audio), the SD card (disk).
useradd --root "$R" --system --home-dir /data/deckard --no-create-home --shell /sbin/nologin \
    --user-group --groups audio,video,disk deckard

systemctl --root="$R" enable deckard.service ni.mount deckard-ssh-keys.service deckard-wifi.service \
    deckard-wifi-stay.service deckard-ni-lock.service deckard-ni-licences.service
# NI's demo and root console would take the screens and panel.
systemctl --root="$R" mask ni-maschine-plus-demo.service ni-mh1071-console.service
# No network logins or open services by default: SSH comes on with a key on the SD card.
systemctl --root="$R" disable sshd.socket rpcbind.socket rpcbind.service ni-mcp-proxy.socket
# The base system's own address server: it holds the port NetworkManager's needs, and the
# hotspot (Settings > WI-FI) couldn't start.
systemctl --root="$R" disable dnsmasq.service
usermod --root "$R" --lock root

cleanup
trap - EXIT
"$HERE/check-image.sh" "$OUT"

mkdir -p "$(dirname "$FINAL")"
bmaptool create -o "$FINAL.bmap" "$OUT"
grep -E "MappedBlocksCount|BlocksCount" "$FINAL.bmap"
lbzip2 -9 -c "$OUT" > "$FINAL.bz2"
chmod 644 "$FINAL.bz2" "$FINAL.bmap"
[ "$OUT" = "$FINAL" ] || rm -f "$OUT"
ls -lsh "$FINAL"*
