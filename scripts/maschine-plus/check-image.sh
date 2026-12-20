#!/usr/bin/env bash
# Checks a DECKARD Maschine+ stick image: what boots, who logs in, what stays off.
# One line per failed check; exits non-zero if any failed.
#
#   scripts/maschine-plus/check-image.sh <image.wic>
#
# Needs Linux and root (loop devices); elsewhere it runs itself in Docker.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
IMG="${1:?usage: check-image.sh <image.wic>}"
if [ "$(uname -s)" != Linux ] || [ "$(id -u)" != 0 ]; then
    exec "$HERE/in-docker.sh" "$HERE/check-image.sh" "$IMG"
fi
# shellcheck source=SCRIPTDIR/base-image.env
. "$HERE/base-image.env"

# The root partition's first sector, by its GPT name.
start="$(sfdisk -d "$IMG" | awk -v n="name=\"$ROOT_NAME\"" 'index($0, n) { sub(/.*start= */, ""); sub(/,.*/, ""); print }')"
[ -n "$start" ] || { echo "check-image: no partition named $ROOT_NAME in $IMG" >&2; exit 1; }

R="$(mktemp -d)"
LOOP=""
# shellcheck disable=SC2329 # the EXIT trap runs it
cleanup() {
    mountpoint -q "$R" && umount "$R"
    [ -n "$LOOP" ] && losetup -d "$LOOP"
    rmdir "$R"
}
trap cleanup EXIT
LOOP="$(losetup --find --show --read-only --offset $((start * 512)) "$IMG")"
mount -o ro,noload "$LOOP" "$R"

failed=0
bad() {
    echo "check-image: $*" >&2
    failed=1
}
state() { systemctl --root="$R" is-enabled "$1" 2>/dev/null || true; }
member() { awk -F: -v g="$1" -v m="$2" '$1 == g && index("," $4 ",", "," m ",") { f = 1 } END { exit !f }' "$R/etc/group"; }

for f in deckard ssh-keys.sh wifi.sh ssh.sh wifi-stay.sh ni-access.sh ni-licences.sh; do
    [ -x "$R/usr/lib/deckard/$f" ] || bad "/usr/lib/deckard/$f is missing or not executable"
done
# (Linux plug-ins with windows load with these.)
for f in libX11.so.6 libGL.so.1 libwayland-client.so.0; do
    [ -e "$R/usr/lib/$f" ] || [ -e "$R/usr/lib/deckard/plugin-libs/$f" ] || bad "no $f for Linux plug-ins"
done
grep -q '^Environment=LD_LIBRARY_PATH=/usr/lib/deckard/plugin-libs$' "$R/etc/systemd/system/deckard.service" \
    || bad "deckard.service doesn't look in plugin-libs"
# (Settings ▸ WI-FI: polkit lets DECKARD's user ask NetworkManager, and start SSH's jobs.)
rules="$R/etc/polkit-1/rules.d/60-deckard-network.rules"
for want in 'subject.user != "deckard"' 'deckard-ssh@on.service' 'deckard-ni-access.service'; do
    grep -qF "$want" "$rules" 2>/dev/null || bad "$rules lacks $want"
done
[ -f "$R/etc/systemd/system/deckard-ssh@.service" ] || bad "deckard-ssh@.service is missing"
[ -f "$R/etc/systemd/system/deckard-ni-access.service" ] || bad "deckard-ni-access.service is missing"
# (The desktop's sync finds the Maschine+ by this.)
grep -q "<type>_deckard._tcp</type>" "$R/etc/avahi/services/deckard.service" 2>/dev/null \
    || bad "/etc/avahi/services/deckard.service doesn't announce _deckard._tcp"
[ "$(readlink "$R/etc/NetworkManager/dispatcher.d/50-deckard-wifi-stay")" = /usr/lib/deckard/wifi-stay.sh ] \
    || bad "the Wi-Fi access point hook is missing"
for unit in deckard.service ni.mount deckard-ssh-keys.service deckard-wifi.service deckard-wifi-stay.service deckard-ni-lock.service \
    deckard-ni-licences.service \
    ni-system-tools-watchdog.service; do
    [ "$(state "$unit")" = enabled ] || bad "$unit is not enabled ($(state "$unit"))"
done
for unit in ni-maschine-plus-demo.service ni-mh1071-console.service sshd.socket sshd.service \
    rpcbind.socket rpcbind.service ni-mcp-proxy.socket dnsmasq.service; do
    case "$(state "$unit")" in
        masked | disabled | "") ;;
        *) bad "$unit would start ($(state "$unit"))" ;;
    esac
done
case "$(awk -F: '$1 == "root" { print $2 }' "$R/etc/shadow")" in
    '!'* | '*'*) ;;
    *) bad "root can log in with a password (or none)" ;;
esac
opts="$(sed -n 's/^Options=//p' "$R/etc/systemd/system/ni.mount" 2>/dev/null || true)"
for o in ro noload nofail; do
    [[ ",$opts," == *",$o,"* ]] || bad "ni.mount lacks $o"
done
if grep -q '^deckard:' "$R/etc/passwd"; then
    for g in audio video disk; do
        member "$g" deckard || bad "deckard is not in group $g"
    done
else
    bad "no user deckard"
fi
[ "$(cat "$R/etc/hostname" 2>/dev/null || true)" = deckard-plus ] || bad "hostname is not deckard-plus"
[ -f "$R/usr/share/doc/deckard/NOTICE" ] || bad "no /usr/share/doc/deckard/NOTICE"
grep -q 'ATTRS{type}=="MMC".*GROUP="root".*RUN=""' "$R/etc/udev/rules.d/deckard-emmc.rules" 2>/dev/null \
    || bad "the eMMC is not kept from the disk group and NI's automount"

[ "$failed" = 0 ] && echo "check-image: $IMG passes"
exit "$failed"
