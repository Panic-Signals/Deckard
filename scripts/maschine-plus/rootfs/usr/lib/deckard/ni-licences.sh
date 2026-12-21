#!/bin/sh
# The drive's own folder for Native Instruments' licences, mounted where its plug-ins and
# licensing service look for them. The Maschine+'s own there are for its own system (an
# activation is for the system it was made on) and stay as they are, unseen.
# DECKARD_ROOT, DECKARD_HOME: other places for / and DECKARD's folder (tests).
set -eu
at="${DECKARD_ROOT:-}/ni/shared/Native Access"
ours="${DECKARD_HOME:-/data/deckard}/ni/licences"
mkdir -p "$ours/ras3"
chown -R deckard:deckard "${ours%/*}"
chmod 700 "${ours%/*}"
mountpoint -q "$at" || mount --bind "$ours" "$at"
