#!/usr/bin/env bash
# shellcheck disable=SC2016,SC2329 # the checks are code that check() runs with eval
# Tests for the stick's Wi-Fi from the SD card (rootfs/usr/lib/deckard/wifi.sh): each case
# writes a wifi.txt to a temporary card folder and runs the script with a stand-in nmcli
# that records its arguments.
#
#   scripts/maschine-plus/wifi.test.sh      # prints "ok <case>" or "FAIL <case>" per case
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
wifi="$here/rootfs/usr/lib/deckard/wifi.sh"
failed=0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# A fresh card folder, and an nmcli that logs each call as one line of |-joined arguments.
# NMCLI_UP_FAILS=1 makes "connection up" fail.
setup() {
    rm -rf "${tmp:?}/card" "${tmp:?}/bin" "${tmp:?}/calls"
    mkdir -p "$tmp/card" "$tmp/bin"
    : > "$tmp/calls"
    cat > "$tmp/bin/nmcli" <<'EOF'
#!/usr/bin/env bash
(IFS='|'; echo "$*") >> "$CALLS"
case "$*" in
    *"connection up"*) [ "${NMCLI_UP_FAILS:-0}" = 1 ] && exit 4 ;;
    *IP4.ADDRESS*) echo "192.168.1.23/24" ;;
esac
exit 0
EOF
    chmod 755 "$tmp/bin/nmcli"
}

run() {
    DECKARD_CARD="$tmp/card" CALLS="$tmp/calls" PATH="$tmp/bin:$PATH" bash "$wifi" > /dev/null 2>&1
}

check() {
    if eval "$2"; then
        echo "ok $1"
    else
        echo "FAIL $1"
        echo "  calls:"; sed 's/^/    /' "$tmp/calls"
        [ -f "$tmp/card/wifi-result.txt" ] && { echo "  result:"; sed 's/^/    /' "$tmp/card/wifi-result.txt"; }
        failed=1
    fi
}

called() { grep -qF -- "$1" "$tmp/calls"; }
result_says() { grep -qiF -- "$1" "$tmp/card/wifi-result.txt" 2>/dev/null; }

setup
run
check "no file, nothing done" '[ ! -s "$tmp/calls" ] && [ ! -e "$tmp/card/wifi-result.txt" ]'

setup
printf 'network = Home\npassword = correct horse\n' > "$tmp/card/wifi.txt"
run
check "a network is added and connected" 'called "ssid|Home|" && called "wifi-sec.psk|correct horse" && called "connection|up|id|DECKARD Wi-Fi"'
check "the file with the password is removed" '[ ! -e "$tmp/card/wifi.txt" ]'
check "the result names the network and the address" 'result_says "Connected to Home" && result_says "192.168.1.23"'

setup
printf '\xef\xbb\xbf# my wifi\r\n  Network=My Home Wi-Fi  \r\n\r\nPASSWORD =  p@ss word=1 \r\n' > "$tmp/card/wifi.txt"
run
check "Windows line ends, a BOM, comments and spaces" 'called "ssid|My Home Wi-Fi|" && grep -q "wifi-sec.psk|p@ss word=1\$" "$tmp/calls"'

setup
printf 'network = Cafe\n' > "$tmp/card/wifi.txt"
run
check "an open network gets no password" 'called "ssid|Cafe|" && ! called "wifi-sec"'

setup
printf 'network = Secret\npassword = 12345678\nhidden = yes\n' > "$tmp/card/wifi.txt"
run
check "a hidden network" 'called "802-11-wireless.hidden|yes"'

setup
printf 'password = 12345678\n' > "$tmp/card/wifi.txt"
run
check "no network name: told, nothing added, file removed" \
    'result_says "network = " && ! called "connection|add" && [ ! -e "$tmp/card/wifi.txt" ]'

setup
printf 'network = Home\npassword = short\n' > "$tmp/card/wifi.txt"
run
check "a WPA password under 8 characters is refused" 'result_says "8 to 63" && ! called "connection|add" && [ ! -e "$tmp/card/wifi.txt" ]'

setup
printf 'network = Home\npassword = correct horse\n' > "$tmp/card/wifi.txt"
NMCLI_UP_FAILS=1 run
check "saved but not connected is said so" 'result_says "saved" && ! result_says "Connected to"'

setup
printf 'network = Home\npassword = correct horse\n' > "$tmp/card/wifi.txt"
run
check "the network set before is replaced, not added beside" \
    '[ "$(grep -n "connection|delete|id|DECKARD Wi-Fi" "$tmp/calls" | cut -d: -f1)" -lt "$(grep -n "connection|add" "$tmp/calls" | cut -d: -f1)" ]'

exit "$failed"
