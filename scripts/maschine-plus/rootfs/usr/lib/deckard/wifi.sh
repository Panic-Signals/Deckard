#!/bin/bash
# The Wi-Fi network written on the SD card, as DECKARD/wifi.txt:
#
#   network = My Wi-Fi
#   password = its password      (leave out for an open network)
#   hidden = yes                 (only for a network that hides its name)
#
# It becomes the stick's own (NetworkManager keeps it, and connects at every start), the
# file is deleted so the password doesn't stay on the card, and DECKARD/wifi-result.txt
# says what happened. Run as root when the card is mounted (deckard-wifi.service).
set -uo pipefail
CARD="${DECKARD_CARD:-/run/media/mmcblk0p1/DECKARD}"
FILE="$CARD/wifi.txt"
RESULT="$CARD/wifi-result.txt"
NAME="DECKARD Wi-Fi"
[ -f "$FILE" ] || exit 0

trim() {
    local v="$1"
    v="${v#"${v%%[![:space:]]*}"}"
    printf '%s' "${v%"${v##*[![:space:]]}"}"
}
say() { printf '%s\n' "$*" > "$RESULT"; }

network="" password="" hidden=""
while IFS= read -r line || [ -n "$line" ]; do
    line="${line%$'\r'}"
    line="${line#$'\xef\xbb\xbf'}"
    line="$(trim "$line")"
    case "$line" in '' | '#'*) continue ;; esac
    [ "${line#*=}" = "$line" ] && continue
    key="$(trim "${line%%=*}" | tr '[:upper:]' '[:lower:]')"
    value="$(trim "${line#*=}")"
    case "$key" in
        network | ssid) network="$value" ;;
        password | psk) password="$value" ;;
        hidden) hidden="$value" ;;
    esac
done < "$FILE"
# Nothing with the password stays on the card, whatever happens next.
rm -f "$FILE"

if [ -z "$network" ]; then
    say "DECKARD couldn't use wifi.txt: it has no \"network = <name>\" line. Write it again with the network's name."
    exit 0
fi
if [ -n "$password" ] && { [ "${#password}" -lt 8 ] || [ "${#password}" -gt 64 ]; }; then
    say "DECKARD couldn't use wifi.txt: a Wi-Fi password is 8 to 63 characters. Check it and write the file again."
    exit 0
fi

args=(connection add type wifi con-name "$NAME" ifname '*' ssid "$network" connection.autoconnect yes)
case "$(printf '%s' "$hidden" | tr '[:upper:]' '[:lower:]')" in
    yes | true | 1) args+=(802-11-wireless.hidden yes) ;;
esac
[ -n "$password" ] && args+=(wifi-sec.key-mgmt wpa-psk wifi-sec.psk "$password")

# Airplane mode blocks the radio.
command -v rfkill > /dev/null && rfkill unblock wifi
nmcli radio wifi on
nmcli connection delete id "$NAME" > /dev/null 2>&1
if ! nmcli "${args[@]}" > /dev/null; then
    say "DECKARD couldn't save the Wi-Fi network \"$network\". Check wifi.txt and write it again."
    exit 0
fi
if nmcli -w 30 connection up id "$NAME" > /dev/null 2>&1; then
    address="$(nmcli -g IP4.ADDRESS connection show id "$NAME" 2> /dev/null | head -n 1)"
    say "Connected to $network. The Maschine+ is at ${address%%/*} (and deckard-plus.local)."
else
    say "\"$network\" is saved, but the Maschine+ couldn't connect to it yet: check the name, the password, and that the network is in range. It tries again at every start."
fi
