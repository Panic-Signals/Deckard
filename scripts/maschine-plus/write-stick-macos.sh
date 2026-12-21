#!/usr/bin/env bash
# Writes a DECKARD Maschine+ image to a USB drive on macOS, erasing the drive.
#
#   sudo scripts/maschine-plus/write-stick-macos.sh <image.wic.bz2 or .wic> <diskN>
#
# Refuses anything but an external, physical disk, and asks before writing. With the
# image's .bmap beside it (as the releases have), only the image's data is written (about
# 2.6 GB of its 13.5), each part checked (bmap-write.py); lbzip2 or pbzip2, if installed
# (brew install lbzip2), unpack it on every core.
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
# The image, unpacked, on standard output.
unpack() {
    case "$IMG" in
        *.bz2)
            if command -v lbzip2 >/dev/null; then
                lbzip2 -dc "$IMG"
            elif command -v pbzip2 >/dev/null; then
                pbzip2 -dc "$IMG"
            else
                bzcat "$IMG"
            fi
            ;;
        *) cat "$IMG" ;;
    esac
}
BMAP="${IMG%.bz2}.bmap"
if [ -f "$BMAP" ] && command -v python3 >/dev/null; then
    unpack | python3 -I "$(dirname "$0")/bmap-write.py" "$BMAP" "/dev/r$DISK"
else
    echo "No $(basename "$BMAP") beside the image (or no python3): writing all of it." >&2
    unpack | dd of="/dev/r$DISK" bs=16m status=progress
fi
sync
diskutil eject "/dev/$DISK"
echo "Done: put the drive in the Maschine+ and switch it on."
