#!/usr/bin/env bash
# shellcheck disable=SC2016,SC2329 # the checks are code that check() runs with eval
# Tests for keeping the stick on one Wi-Fi access point
# (rootfs/usr/lib/deckard/wifi-stay.sh): each case runs the script with a stand-in nmcli
# that answers from environment variables and records its arguments.
#
#   scripts/maschine-plus/wifi-stay.test.sh   # prints "ok <case>" or "FAIL <case>" per case
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
stay="$here/rootfs/usr/lib/deckard/wifi-stay.sh"
failed=0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# An nmcli that logs each call as one line of |-joined arguments, and answers with
# TYPE, MODE, LOCKED (the connection's BSSID) and SEEN (the access points, nmcli -g style).
setup() {
    rm -rf "${tmp:?}/bin" "${tmp:?}/calls" "${tmp:?}/run"
    mkdir -p "$tmp/bin" "$tmp/run"
    : > "$tmp/calls"
    cat > "$tmp/bin/nmcli" <<'EOF'
#!/usr/bin/env bash
(IFS='|'; echo "$*") >> "$CALLS"
case "$*" in
    *"-g connection.type "*) echo "${TYPE:-802-11-wireless}" ;;
    *"-g 802-11-wireless.mode "*) echo "${MODE:-infrastructure}" ;;
    *"-g 802-11-wireless.bssid "*) echo "${LOCKED:-}" ;;
    *"-g ACTIVE,BSSID "*) printf '%b' "${SEEN:-}" ;;
esac
exit 0
EOF
    chmod 755 "$tmp/bin/nmcli"
}

run() {
    CALLS="$tmp/calls" DECKARD_RUN="$tmp/run" PATH="$tmp/bin:$PATH" CONNECTION_UUID=u-1 bash "$stay" "$@" > /dev/null 2>&1
    wait
    sleep 0.1
}

check() {
    if eval "$2"; then
        echo "ok $1"
    else
        echo "FAIL $1"
        echo "  calls:"; sed 's/^/    /' "$tmp/calls"
        failed=1
    fi
}

called() { grep -qF -- "$1" "$tmp/calls"; }

two='no:6C\\\\:4B\\\\:B4\\\\:FC\\\\:1F\\\\:2C\nyes:6C\\\\:4B\\\\:B4\\\\:FC\\\\:1F\\\\:24\n'

setup
SEEN="$two" run wlp1s0 up
check "joined: locked to the access point it's on, and up again to take it" \
    'called "connection|modify|uuid|u-1|802-11-wireless.bssid|6C:4B:B4:FC:1F:24" && called "connection|up|uuid|u-1"'

setup
SEEN="$two" LOCKED="6C:4B:B4:FC:1F:24" run wlp1s0 up
check "already locked: left alone (no coming up again and again)" '! called "modify" && ! called "connection|up"'

setup
SEEN="$two" run wlp1s0 up
: > "$tmp/calls"
SEEN="$two" LOCKED="6C:4B:B4:FC:1F:24" run wlp1s0 down
check "down to come up again with the lock: the lock stays" '! called "modify"'
SEEN="$two" LOCKED="6C:4B:B4:FC:1F:24" run wlp1s0 up
SEEN="$two" LOCKED="6C:4B:B4:FC:1F:24" run wlp1s0 down
check "its access point gone, though still among those seen last: the lock is let go" \
    'called "connection|modify|uuid|u-1|802-11-wireless.bssid|"'

setup
SEEN="$two" MODE=ap run wlp1s0 up
check "the hotspot isn't locked" '! called "modify"'

setup
SEEN="$two" TYPE=802-3-ethernet run eth0 up
check "a wired connection isn't touched" '! called "modify"'

setup
SEEN="$two" run wlp1s0 dhcp4-change
check "other events do nothing" '! called "modify"'

setup
mkdir -p "$tmp/conns"
printf '[wifi]\nbssid=6C:4B:B4:FC:1F:24\nmode=infrastructure\nseen-bssids=6C:4B:B4:FC:1F:24;\nssid=Home\n' > "$tmp/conns/Home.nmconnection"
DECKARD_NM_CONNECTIONS="$tmp/conns" bash "$stay" boot
check "boot: every lock let go, the rest kept" \
    '! grep -q "^bssid=" "$tmp/conns/Home.nmconnection" && grep -q "^ssid=Home" "$tmp/conns/Home.nmconnection" && grep -q "^seen-bssids=" "$tmp/conns/Home.nmconnection"'

exit "$failed"
