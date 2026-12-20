#!/bin/sh
# Root's SSH keys from the SD card, then SSH on: with these keys only, unless SSH is on in
# DECKARD's Settings (ssh.sh), which takes its password too. Keys taken off the card log in
# no more; ones put on the Maschine+ some other way are left alone.
# DECKARD_ROOT: the system's root folder (tests).
set -eu
root="${DECKARD_ROOT:-}"
keys="$root/run/media/mmcblk0p1/DECKARD/authorized_keys"
installed="$root/root/.ssh/authorized_keys"
# A copy of what came from the card, to know it by.
from_card="$root/root/.ssh/deckard-from-card"
# (What sshd@.service starts sshd with. This sshd reads no sshd_config.d.)
no_passwords="$root/etc/default/ssh"

if [ ! -f "$keys" ]; then
    if [ -f "$from_card" ] && cmp -s "$from_card" "$installed"; then rm -f "$installed"; fi
    rm -f "$from_card"
    exit 0
fi
mkdir -p "$root/root/.ssh" "$(dirname "$no_passwords")"
chmod 700 "$root/root/.ssh"
cp "$keys" "$installed"
cp "$keys" "$from_card"
chmod 600 "$installed" "$from_card"
if systemctl is-enabled --quiet sshd.socket; then
    rm -f "$no_passwords"
else
    echo 'SSHD_OPTS="-o PasswordAuthentication=no -o KbdInteractiveAuthentication=no -o PermitEmptyPasswords=no"' > "$no_passwords"
    # No password, but not locked ("!"): this sshd turns keys away from a locked account too.
    usermod -p '*' root
fi
systemctl start sshd.socket
