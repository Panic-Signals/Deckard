#!/bin/bash
# Keeps the Maschine+ on the Wi-Fi access point it joined. A network with several access
# points (a router's 2.4 and 5 GHz radios, a mesh) has them all under one name; when none
# is strong the Wi-Fi hops between them every few minutes, and a router can give it a new
# address at each one, which loses SSH and the file server.
#
#   wifi-stay.sh <interface> <action>   # NetworkManager's dispatcher (its hook links here)
#   wifi-stay.sh boot                   # before NetworkManager starts: every lock let go
#
# up:   the connection is locked to the access point it's on, and comes up again once to
#       take the lock.
# down: the lock is let go when that access point is gone (another is joined, and locked).
# boot: locks are let go, so a Maschine+ moved elsewhere finds its network again.
#
# DECKARD_NM_CONNECTIONS: the saved connections (tests).
set -uo pipefail

connections="${DECKARD_NM_CONNECTIONS:-/etc/NetworkManager/system-connections}"

if [ "${1:-}" = boot ]; then
    for f in "$connections"/*.nmconnection; do
        [ -f "$f" ] || continue
        # (Rewritten in place: the file keeps its owner and mode, which NetworkManager checks.)
        kept="$(sed '/^bssid=/d' "$f")" && printf '%s\n' "$kept" > "$f"
    done
    exit 0
fi

iface="${1:-}"
action="${2:-}"
uuid="${CONNECTION_UUID:-}"
[ -n "$iface" ] && [ -n "$uuid" ] || exit 0
case "$action" in up | down) ;; *) exit 0 ;; esac

# A field of the connection, without nmcli's escaping of colons.
field() { nmcli -g "$1" connection show uuid "$uuid" 2> /dev/null | sed 's/\\//g'; }

[ "$(field connection.type)" = 802-11-wireless ] || exit 0
mode="$(field 802-11-wireless.mode)"
[ -z "$mode" ] || [ "$mode" = infrastructure ] || exit 0
locked="$(field 802-11-wireless.bssid)"
# The access points in sight ("yes:" the one joined), as NetworkManager saw them last.
seen="$(nmcli -g ACTIVE,BSSID device wifi list ifname "$iface" --rescan no 2> /dev/null | sed 's/\\//g')"

if [ "$action" = up ]; then
    on="$(printf '%s\n' "$seen" | sed -n 's/^yes://p' | head -n 1)"
    if [ -z "$locked" ] && [ -n "$on" ]; then
        nmcli connection modify uuid "$uuid" 802-11-wireless.bssid "$on"
        # (Not waited for: the dispatcher waits for this script.)
        nmcli connection up uuid "$uuid" > /dev/null 2>&1 &
    fi
elif [ -n "$locked" ] && ! printf '%s\n' "$seen" | grep -qiF -- ":$locked"; then
    nmcli connection modify uuid "$uuid" 802-11-wireless.bssid ""
fi
exit 0
