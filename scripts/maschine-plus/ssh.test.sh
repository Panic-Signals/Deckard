#!/usr/bin/env bash
# shellcheck disable=SC2016 # the checks and stand-ins are code run later, not expanded here
# Tests for SSH from DECKARD's Settings (rootfs/usr/lib/deckard/ssh.sh), with stand-in
# chpasswd, passwd and systemctl that record what they were given.
#
#   scripts/maschine-plus/ssh.test.sh      # prints "ok <case>" or "FAIL <case>" per case
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
ssh="$here/rootfs/usr/lib/deckard/ssh.sh"
failed=0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

setup() {
    rm -rf "${tmp:?}/home" "${tmp:?}/bin" "${tmp:?}/calls"
    mkdir -p "$tmp/home" "$tmp/bin"
    : > "$tmp/calls"
    for tool in chpasswd passwd systemctl; do
        printf '#!/usr/bin/env bash\necho "%s $* $(cat 2>/dev/null </dev/stdin | tr -d "\\n")" >> "$CALLS"\n' "$tool" > "$tmp/bin/$tool"
        chmod 755 "$tmp/bin/$tool"
    done
}

run() {
    CALLS="$tmp/calls" DECKARD_HOME="$tmp/home" PATH="$tmp/bin:$PATH" sh "$ssh" "$@" < /dev/null > "$tmp/out" 2>&1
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

exit "$failed"
