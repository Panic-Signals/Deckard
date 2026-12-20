#!/bin/sh
# SSH from DECKARD's Settings ▸ WI-FI ▸ SSH (as root, by deckard-ssh@on/off.service):
#   on   root's password from DECKARD's file (8 characters at least), and SSH on
#   off  SSH off, root's password locked
# Both stay so across restarts. DECKARD_HOME: DECKARD's folder, DECKARD_ROOT: the system's
# root folder (tests).
set -eu
home="${DECKARD_HOME:-/data/deckard}"
case "${1:-}" in
    on)
        pw="$(cat "$home/ssh-password")"
        [ "${#pw}" -ge 8 ] || { echo "the password needs 8 characters at least" >&2; exit 1; }
        printf 'root:%s\n' "$pw" | chpasswd
        # (The card's keys had passwords refused: ssh-keys.sh.)
        rm -f "${DECKARD_ROOT:-}/etc/ssh/sshd_config.d/deckard.conf"
        systemctl enable --now sshd.socket
        ;;
    off)
        systemctl disable --now sshd.socket
        # (Logged-in sessions end too.)
        systemctl stop 'sshd@*.service' || true
        passwd -l root
        ;;
    *)
        echo "usage: ssh.sh on|off" >&2
        exit 2
        ;;
esac
