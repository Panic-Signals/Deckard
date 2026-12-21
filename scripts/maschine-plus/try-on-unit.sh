#!/usr/bin/env bash
# Try a Linux x86-64 DECKARD on a Maschine+ running its stock system, before there's a
# stick: Maschine is stopped (its unit starts the watchdog stand-in), the displays go to
# NI's framebuffer driver, DECKARD runs windowless in the foreground, and on exit or
# Ctrl-C the displays and Maschine are given back. Needs SSH enabled on the unit
# (Settings > System > Advanced > SSH Access); ssh asks for the password it shows.
#
#   scripts/maschine-plus/try-on-unit.sh <path-to-linux-deckard> [host]
#
# The binary goes to /ni/deckard-dev on the unit (NI: programs go to /ni); its settings
# stay there between tries.
set -euo pipefail

BIN="${1:?usage: try-on-unit.sh <path-to-linux-deckard> [host]}"
HOST="${2:-maschine-plus.local}"
DIR=/ni/deckard-dev
SD="/run/media/mmcblk0p1/Native Instruments"
# One connection for the copy and the run, so the password is asked once.
CTL="$(mktemp -u "${TMPDIR:-/tmp}/deckard-ssh.XXXXXX")"
SSH=(ssh -o ControlMaster=auto -o ControlPath="$CTL" -o ControlPersist=60 "root@$HOST")
trap '"${SSH[@]}" -O exit 2>/dev/null || true' EXIT

"${SSH[@]}" "mkdir -p $DIR"
# The unit has no rsync: copy over the ssh connection.
"${SSH[@]}" "cat > $DIR/deckard.new && chmod 755 $DIR/deckard.new && mv $DIR/deckard.new $DIR/deckard" < "$BIN"
"${SSH[@]}" -t "
    give_back() { ni-mh1071-display off; systemctl start maschine; }
    trap give_back EXIT
    trap 'exit 130' INT TERM
    systemctl stop maschine
    ni-mh1071-display on
    # The kernel text console would draw over DECKARD; display off reattaches it.
    for vt in /sys/class/vtconsole/vtcon*; do grep -q 'frame buffer' \$vt/name && echo 0 > \$vt/bind; done
    cd $DIR
    DECKARD_SETTINGS=$DIR/settings \
    DECKARD_USER_DIR='$SD/Maschine 3' \
    DECKARD_CONTENT='$SD:/ni/content/Native Instruments' \
    DECKARD_VST3_PATH='/ni/plugins/vst:$SD/VST' \
    VST_PATH='/ni/plugins/vst:$SD/VST' \
    ./deckard --appliance
"
