#!/bin/sh
# After the .deb or .rpm is installed: the udev rule applies to an MK3 already plugged
# in, and the desktop learns the entry, the icon and the .mxprj file type, without a
# log-out. Each step is skipped where its tool isn't there (a container, a minimal
# system) and never fails the install.
#
# A rule file in /etc/udev/rules.d replaces the packaged one of the same name, so a copy
# placed there by hand (from the tarball or the repository) hides every device the
# package has added since. Remove a copy that holds no rule the packaged file lacks;
# leave any other, and say that it is in the way.
for packaged in /usr/lib/udev/rules.d/*-deckard-*.rules; do
    copy=/etc/udev/rules.d/${packaged##*/}
    [ -f "$packaged" ] && [ -f "$copy" ] || continue
    if grep -v -e '^[[:space:]]*#' -e '^[[:space:]]*$' "$copy" | grep -qvxFf "$packaged"; then
        echo "deckard: $copy replaces $packaged and has rules of its own, so it was left. A controller it doesn't list won't open until it is updated or removed." >&2
    else
        rm -f "$copy" && echo "deckard: removed $copy, an older copy of $packaged"
    fi
done
if command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules >/dev/null 2>&1 || true
    udevadm trigger --subsystem-match=usb --subsystem-match=hidraw >/dev/null 2>&1 || true
    udevadm trigger --subsystem-match=misc --sysname-match=cpu_dma_latency >/dev/null 2>&1 || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications >/dev/null 2>&1 || true
fi
if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database /usr/share/mime >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor >/dev/null 2>&1 || true
fi
exit 0
