#!/usr/bin/env bash
# Writes a DECKARD Maschine+ image to a USB drive on macOS, erasing the drive.
#
#   sudo scripts/maschine-plus/write-stick-macos.sh <image.wic.bz2 or .wic> <diskN>
#
# Refuses anything but an external, physical disk, and asks before writing.
set -euo pipefail
IMG="${1:?usage: write-stick-macos.sh <image.wic.bz2|.wic> <diskN>}"
DISK="${2:?usage: write-stick-macos.sh <image.wic.bz2|.wic> <diskN>}"
DISK="${DISK#/dev/}"
[ "$(id -u)" = 0 ] || { echo "run it with sudo" >&2; exit 1; }
info="$(diskutil info "/dev/$DISK")"
if ! grep -Eq 'Device Location: +External' <<<"$info" || ! grep -Eq 'Virtual: +No' <<<"$info"; then
    echo "/dev/$DISK is not an external physical disk" >&2
    exit 1
fi
diskutil list "/dev/$DISK"
read -r -p "Erase /dev/$DISK and write $(basename "$IMG")? Type yes: " answer
[ "$answer" = yes ] || exit 1
diskutil unmountDisk "/dev/$DISK"
case "$IMG" in
    *.bz2) bzcat "$IMG" | dd of="/dev/r$DISK" bs=4m status=progress ;;
    *) dd if="$IMG" of="/dev/r$DISK" bs=4m status=progress ;;
esac
sync
diskutil eject "/dev/$DISK"
echo "Done: put the drive in the Maschine+ and switch it on."
