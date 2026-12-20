#!/usr/bin/env bash
# shellcheck disable=SC2016,SC2034 # the checks and stand-ins are code run later, not expanded here
# Tests for SSH from DECKARD's Settings (rootfs/usr/lib/deckard/ssh.sh) and with the keys
# on the SD card (ssh-keys.sh), with stand-in
# chpasswd, passwd and systemctl that record what they were given.
#
#   scripts/maschine-plus/ssh.test.sh      # prints "ok <case>" or "FAIL <case>" per case
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
ssh="$here/rootfs/usr/lib/deckard/ssh.sh"
keys="$here/rootfs/usr/lib/deckard/ssh-keys.sh"
failed=0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

card=/run/media/mmcblk0p1/DECKARD
no_passwords="$tmp/root/etc/default/ssh"
root_keys="$tmp/root/root/.ssh/authorized_keys"

setup() {
    rm -rf "${tmp:?}/home" "${tmp:?}/bin" "${tmp:?}/calls" "${tmp:?}/root"
    mkdir -p "$tmp/home" "$tmp/bin" "$tmp/root$card"
    : > "$tmp/calls"
    for tool in chpasswd passwd usermod systemctl; do
        printf '#!/usr/bin/env bash\necho "%s $* $(cat 2>/dev/null </dev/stdin | tr -d "\\n")" >> "$CALLS"\n' "$tool" > "$tmp/bin/$tool"
        chmod 755 "$tmp/bin/$tool"
    done
    # (SSH on from Settings when PASSWORD_SSH is set.)
    printf '[ "$1" != is-enabled ] || [ -n "${PASSWORD_SSH:-}" ]\n' >> "$tmp/bin/systemctl"
}

run() {
    CALLS="$tmp/calls" DECKARD_HOME="$tmp/home" DECKARD_ROOT="$tmp/root" PATH="$tmp/bin:$PATH" sh "$ssh" "$@" < /dev/null > "$tmp/out" 2>&1
}

run_keys() {
    CALLS="$tmp/calls" DECKARD_ROOT="$tmp/root" PATH="$tmp/bin:$PATH" sh "$keys" < /dev/null > "$tmp/out" 2>&1
}

check() {
    if eval "$2"; then echo "ok $1"; else echo "FAIL $1"; cat "$tmp/calls" "$tmp/out"; failed=1; fi
}

setup
printf 'Moog-1234' > "$tmp/home/ssh-password"
run on
check "on sets root's password and starts SSH for good" \
    'grep -qx "chpasswd  root:Moog-1234" "$tmp/calls" && grep -q "^systemctl enable --now sshd.socket" "$tmp/calls"'

setup
printf 'short' > "$tmp/home/ssh-password"
run on
check "a short password is refused" '[ "$(cat "$tmp/calls")" = "" ] && grep -q "8 characters" "$tmp/out"'

setup
run off
check "off stops SSH and locks root" \
    'grep -q "^systemctl disable --now sshd.socket" "$tmp/calls" && grep -q "^passwd -l root" "$tmp/calls"'

setup
run sideways
check "anything else is refused" '[ "$(cat "$tmp/calls")" = "" ] && grep -q usage "$tmp/out"'

setup
echo 'ssh-ed25519 A me' > "$tmp/root$card/authorized_keys"
run_keys
check "the card's keys log in, passwords don't" \
    'grep -q "A me" "$root_keys" && grep -q "^SSHD_OPTS=.*PasswordAuthentication=no" "$no_passwords" && grep -qF "usermod -p * root" "$tmp/calls" && grep -q "^systemctl start sshd.socket" "$tmp/calls"'

printf 'Moog-1234' > "$tmp/home/ssh-password"
run on
check "SSH on in Settings takes passwords again" '[ ! -e "$no_passwords" ] && grep -q "A me" "$root_keys"'

: > "$tmp/calls"
PASSWORD_SSH=1 run_keys
check "and still does after a restart with the card in" '! grep -q usermod "$tmp/calls" && [ ! -e "$no_passwords" ] && grep -q "A me" "$root_keys"'

rm "$tmp/root$card/authorized_keys"
: > "$tmp/calls"
run_keys
check "the keys taken off the card log in no more, and nothing starts SSH" \
    '[ ! -e "$root_keys" ] && ! grep -q "start sshd.socket" "$tmp/calls"'

setup
mkdir -p "$(dirname "$root_keys")"
echo 'ssh-ed25519 B by hand' > "$root_keys"
run_keys
check "keys put there by hand stay" 'grep -q "by hand" "$root_keys"'

exit "$failed"
