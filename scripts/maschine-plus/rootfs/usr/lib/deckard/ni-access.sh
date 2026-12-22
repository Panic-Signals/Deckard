#!/bin/sh
# Native Instruments' licensing service (NTKDaemon) for DECKARD's Settings ▸ NI ACCOUNT, as
# it is on the Maschine+'s own system: nothing of it is on the drive. By
# deckard-ni-access.service, as root for the mounts (seen by this service alone), then as
# DECKARD's user. The Maschine+'s storage and the SD card are read-only to it; its sign-in
# and NI's catalogue of products are kept in DECKARD's folder, and the licences go where
# ni-licences.sh mounts the drive's.
# DECKARD_ROOT, DECKARD_HOME: other places for / and DECKARD's folder (tests).
set -eu
root="${DECKARD_ROOT:-}"
home="${DECKARD_HOME:-/data/deckard}/ni"
run="$root/run/deckard-ni"
card="$root/run/media/mmcblk0p1"
# (NI's catalogue of products, which the service fetches and must keep to know them by.)
catalogue="$root/usr/share/Native Instruments/Service Center"

# The Maschine+'s own system: "rootfs" on the disk that has "ni" (the drive has one too).
ni="$(readlink -f "$root/dev/disk/by-label/ni")"
system=""
for part in "${ni%p*}"p*; do
    [ "$(blkid -s LABEL -o value "$part")" = rootfs ] && system="$part" && break
done
[ -n "$system" ] || { echo "the Maschine+'s own system wasn't found" >&2; exit 1; }

mkdir -p "$run/system" "$run/registry" "$run/tmp" "$home/service-center" "$catalogue"
mount -t ext4 -o ro,noload,nosuid,nodev "$system" "$run/system"
# (A copy of the list of installed products: the service writes to it.)
cp -R "$root/ni/registry/." "$run/registry"
mount --bind "$run/registry" "$root/ni/registry"
mount --bind "$home/service-center" "$catalogue"
if mountpoint -q "$card"; then
    mount --bind "$card" "$card"
    mount -o remount,bind,ro "$card"
fi
chown -R deckard:deckard "$run/registry" "$run/tmp" "$home"

set -a
# shellcheck disable=SC1091 # NI's, on the Maschine+
. "$run/system/etc/ni-user.env"
set +a
export HOME="$home" TMPDIR="$run/tmp" XDG_DOWNLOADS_DIR="$run/tmp/" NI_SYSTEM_UPDATE_DIR="$run/tmp/"
export NTK_DAEMON_NI_CONTENT_WHITELIST="$run/system/etc/Native Instruments/common/internal-content.list"
# (Text conversions the drive's system lacks.)
gconv="$(find "$run/system/usr" -name gconv-modules | head -n 1)"
[ -z "$gconv" ] || export GCONV_PATH="${gconv%/*}"
cd "$home"
exec setpriv --reuid deckard --regid deckard --init-groups "$run/system/usr/bin/NTKDaemon"
