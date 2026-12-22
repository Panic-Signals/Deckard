#!/usr/bin/env bash
# shellcheck disable=SC2016 # the checks and stand-ins are code run later, not expanded here
# Tests for what runs Native Instruments' licensing service and mounts the drive's licences
# (rootfs/usr/lib/deckard/ni-access.sh, ni-licences.sh), with stand-ins for what needs root
# that record what they were given.
#
#   scripts/maschine-plus/ni-access.test.sh      # prints "ok <case>" or "FAIL <case>" per case
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
lib="$here/rootfs/usr/lib/deckard"
failed=0
tmp="$(cd "$(mktemp -d)" && pwd -P)"
trap 'rm -rf "$tmp"' EXIT

# A Maschine+ in "$tmp/root": its "ni" partition is mmcblk1p6, its own system LABELLED.
setup() {
    rm -rf "${tmp:?}/root" "${tmp:?}/home" "${tmp:?}/bin"
    mkdir -p "$tmp/root/dev/disk/by-label" "$tmp/root/ni/registry" "$tmp/root/ni/shared/Native Access" "$tmp/home" "$tmp/bin"
    touch "$tmp/root/dev/mmcblk1p2" "$tmp/root/dev/mmcblk1p3" "$tmp/root/dev/mmcblk1p6" "$tmp/root/dev/sda2"
    ln -s ../../mmcblk1p6 "$tmp/root/dev/disk/by-label/ni"
    ln -s ../../sda2 "$tmp/root/dev/disk/by-label/rootfs"
    echo product > "$tmp/root/ni/registry/Raum.yaml"
    : > "$tmp/calls"
    for tool in mount mountpoint chown setpriv; do
        printf '#!/usr/bin/env bash\necho "%s $*" >> "$CALLS"\n' "$tool" > "$tmp/bin/$tool"
    done
    # The mount of the system brings its settings; the service says where it would write.
    cat >> "$tmp/bin/mount" <<'X'
if [ "$1" = -t ]; then
    mkdir -p "${!#}/etc" "${!#}/usr/lib/gconv"
    touch "${!#}/usr/lib/gconv/gconv-modules"
    echo "NI_HW_PLATFORM='mas-x86_64'" > "${!#}/etc/ni-user.env"
fi
X
    echo 'echo "env $HOME $XDG_DOWNLOADS_DIR $NI_HW_PLATFORM $GCONV_PATH" >> "$CALLS"' >> "$tmp/bin/setpriv"
    printf '#!/usr/bin/env bash\n[ -z "${NOT_MOUNTED:-}" ]\n' > "$tmp/bin/mountpoint"
    printf '#!/usr/bin/env bash\ncase "${!#}" in *p%s) echo rootfs ;; *) echo other ;; esac\n' "${1:-3}" > "$tmp/bin/blkid"
    chmod 755 "$tmp"/bin/*
}

run() {
    CALLS="$tmp/calls" DECKARD_ROOT="$tmp/root" DECKARD_HOME="$tmp/home" PATH="$tmp/bin:$PATH" sh "$lib/$1" > "$tmp/out" 2>&1
}

check() {
    if eval "$2"; then echo "ok $1"; else echo "FAIL $1"; cat "$tmp/calls" "$tmp/out"; failed=1; fi
}

# shellcheck disable=SC2034 # the checks use it
R="$tmp/root"
setup
run ni-access.sh
check "the service runs from the Maschine+'s own system, not the drive's, as DECKARD's user" \
    'grep -qx "mount -t ext4 -o ro,noload,nosuid,nodev $R/dev/mmcblk1p3 $R/run/deckard-ni/system" "$tmp/calls" \
        && grep -qx "setpriv --reuid deckard --regid deckard --init-groups $R/run/deckard-ni/system/usr/bin/NTKDaemon" "$tmp/calls"'
check "it writes to a copy of the product list and DECKARD's folder only" \
    'grep -qx "mount --bind $R/run/deckard-ni/registry $R/ni/registry" "$tmp/calls" && [ -f "$R/run/deckard-ni/registry/Raum.yaml" ] \
        && grep -qx "env $tmp/home/ni $R/run/deckard-ni/tmp/ mas-x86_64 $R/run/deckard-ni/system/usr/lib/gconv" "$tmp/calls"'
check "NI's catalogue of products has somewhere to go, kept in DECKARD's folder" \
    '[ -d "$tmp/home/ni/service-center" ] && [ -d "$R/usr/share/Native Instruments/Service Center" ] \
        && grep -qx "mount --bind $tmp/home/ni/service-center $R/usr/share/Native Instruments/Service Center" "$tmp/calls" \
        && grep -q "^chown -R deckard:deckard .* $tmp/home/ni\$" "$tmp/calls"'
check "the SD card is read-only to it" 'grep -qx "mount -o remount,bind,ro $R/run/media/mmcblk0p1" "$tmp/calls"'

setup
NOT_MOUNTED=1 run ni-access.sh
check "without an SD card it runs all the same" '! grep -q mmcblk0 "$tmp/calls" && grep -q "^setpriv" "$tmp/calls"'

setup 9
run ni-access.sh
check "without the Maschine+'s own system it doesn't start" '! grep -q "^setpriv\|^mount" "$tmp/calls" && grep -q "found" "$tmp/out"'

setup
NOT_MOUNTED=1 run ni-licences.sh
check "the drive's licences are mounted where plug-ins look" \
    '[ -d "$tmp/home/ni/licences/ras3" ] && grep -qx "mount --bind $tmp/home/ni/licences $R/ni/shared/Native Access" "$tmp/calls"'

setup
run ni-licences.sh
check "once only" '! grep -q "^mount --bind" "$tmp/calls"'

exit "$failed"
