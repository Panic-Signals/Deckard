#!/bin/sh
# Root's SSH keys from the SD card, passwords off, then SSH on.
set -eu
KEYS=/run/media/mmcblk0p1/DECKARD/authorized_keys
[ -f "$KEYS" ] || exit 0
mkdir -p /root/.ssh /etc/ssh/sshd_config.d
chmod 700 /root/.ssh
cp "$KEYS" /root/.ssh/authorized_keys
chmod 600 /root/.ssh/authorized_keys
printf 'PasswordAuthentication no\nKbdInteractiveAuthentication no\nPermitEmptyPasswords no\n' > /etc/ssh/sshd_config.d/deckard.conf
systemctl start sshd.socket
