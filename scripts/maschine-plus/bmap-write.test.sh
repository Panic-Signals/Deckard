#!/usr/bin/env bash
# shellcheck disable=SC2016,SC2329,SC2034 # the checks are code that check() runs with eval
# Tests for bmap-write.py: each case makes a small image and its bmap, and writes it to a
# file standing in for the drive, filled with 0xAA beforehand.
#
#   scripts/maschine-plus/bmap-write.test.sh  # prints "ok <case>" or "FAIL <case>" per case
set -uo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
write="$here/bmap-write.py"
failed=0
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

# An image of 8 blocks of 4096 bytes: block n filled with byte n+1, blocks 2-4 and 6-7
# empty (zero); a drive of 10 blocks of 0xAA.
setup() {
    python3 - "$tmp" <<'PY'
import sys
d = sys.argv[1]
img = bytearray(8 * 4096)
for n in (0, 1, 5):
    img[n * 4096:(n + 1) * 4096] = bytes([n + 1]) * 4096
open(f"{d}/image", "wb").write(img)
open(f"{d}/drive", "wb").write(b"\xaa" * 10 * 4096)
PY
}

# bmap FILE [RANGE...]: a bmap of the image mapping the ranges ("0-1", "5"), each with
# its sha256 (or a wrong one, for "bad:5").
bmap() {
    python3 - "$tmp" "$@" <<'PY'
import hashlib, sys
d, out, *ranges = sys.argv[1:]
img = open(f"{d}/image", "rb").read()
rows = []
for r in ranges:
    bad = r.startswith("bad:")
    r = r.removeprefix("bad:")
    a, _, b = r.partition("-")
    first, last = int(a), int(b or a)
    h = hashlib.sha256(img[first * 4096:(last + 1) * 4096]).hexdigest()
    rows.append(f'        <Range chksum="{"0" * 64 if bad else h}"> {r} </Range>')
open(f"{d}/{out}", "w").write(f"""<?xml version="1.0" ?>
<bmap version="2.0">
    <ImageSize> {len(img)} </ImageSize>
    <BlockSize> 4096 </BlockSize>
    <BlocksCount> 8 </BlocksCount>
    <MappedBlocksCount> 3 </MappedBlocksCount>
    <ChecksumType> sha256 </ChecksumType>
    <BlockMap>
{chr(10).join(rows)}
    </BlockMap>
</bmap>
""")
PY
}

run() {
    python3 "$write" "$tmp/$1" "$tmp/drive" < "${2:-$tmp/image}" > "$tmp/out" 2>&1
}

block() {
    python3 -c 'import sys; d = open(sys.argv[1], "rb").read(); n = int(sys.argv[2]); print(d[n * 4096:(n + 1) * 4096][:1].hex(), len(set(d[n * 4096:(n + 1) * 4096])))' "$tmp/drive" "$1"
}

check() {
    if eval "$2"; then
        echo "ok $1"
    else
        echo "FAIL $1"
        sed 's/^/    /' "$tmp/out"
        failed=1
    fi
}

setup
bmap good.bmap 0-1 5
run good.bmap
status=$?
check "mapped blocks are written" '[ $status = 0 ] && [ "$(block 0)" = "01 1" ] && [ "$(block 1)" = "02 1" ] && [ "$(block 5)" = "06 1" ]'
check "unmapped blocks are left alone" '[ "$(block 2)" = "aa 1" ] && [ "$(block 7)" = "aa 1" ] && [ "$(block 9)" = "aa 1" ]'

setup
bmap bad.bmap 0-1 bad:5
run bad.bmap
check "a range that doesn't match its checksum stops it" '[ $? != 0 ] && grep -q "match" "$tmp/out"'

setup
bmap good.bmap 0-1 5
head -c $((3 * 4096)) "$tmp/image" > "$tmp/short"
run good.bmap "$tmp/short"
check "an image cut short stops it" '[ $? != 0 ] && grep -qi "short\|ends" "$tmp/out"'

exit "$failed"
