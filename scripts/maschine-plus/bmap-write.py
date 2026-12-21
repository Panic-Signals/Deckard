#!/usr/bin/env python3
"""Write a disk image to a drive: only the parts its bmap maps, each checked against the
bmap's checksum. The rest of the image is empty space the filesystems don't use, so it
isn't written (as bmaptool does): the DECKARD Maschine+ image is 13.5 GB with about
2.6 GB of data.

    bzcat image.wic.bz2 | bmap-write.py image.wic.bmap /dev/rdiskN

The image comes uncompressed on standard input. It fails if a part doesn't match its
checksum (the image isn't the bmap's) or the image ends early.
"""

import hashlib
import os
import sys
import time
import xml.etree.ElementTree as ET

CHUNK = 16 << 20


def ranges(path):
    """The image's size, the checksum's kind, and its mapped (start, end, checksum) in
    bytes, in order."""
    root = ET.parse(path).getroot()
    size = int(root.findtext("ImageSize").strip())
    block = int(root.findtext("BlockSize").strip())
    kind = (root.findtext("ChecksumType") or "sha1").strip()
    out = []
    for r in root.iter("Range"):
        first, _, last = r.text.strip().partition("-")
        start, end = int(first) * block, (int(last or first) + 1) * block
        out.append((start, min(end, size), r.get("chksum") or r.get("sha1")))
    return size, kind, sorted(out)


def read(src, n):
    data = src.read(n)
    if len(data) != n:
        raise SystemExit("the image ends early: is the download or the .bz2 whole?")
    return data


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    size, kind, mapped = ranges(sys.argv[1])
    total = sum(end - start for start, end, _ in mapped)
    src = sys.stdin.buffer
    drive = os.open(sys.argv[2], os.O_WRONLY)
    pos = written = 0
    began = shown = time.monotonic()
    for start, end, want in mapped:
        while pos < start:
            pos += len(read(src, min(CHUNK, start - pos)))
        h = hashlib.new(kind)
        while pos < end:
            data = read(src, min(CHUNK, end - pos))
            h.update(data)
            os.pwrite(drive, data, pos)
            pos += len(data)
            written += len(data)
            now = time.monotonic()
            if now - shown >= 1:
                shown = now
                rate = written / (now - began) / 1e6
                print(f"\r{written / 1e9:5.2f} of {total / 1e9:.2f} GB written, {rate:.0f} MB/s ", end="", file=sys.stderr, flush=True)
        if want and h.hexdigest() != want:
            raise SystemExit(f"\nbytes {start}-{end} don't match the bmap: is it this image's bmap?")
    # The rest is empty space: read to the end, so a short image is told.
    while pos < size:
        pos += len(read(src, min(CHUNK, size - pos)))
    os.close(drive)
    took = time.monotonic() - began
    print(f"\r{written / 1e9:.2f} GB written (of a {size / 1e9:.1f} GB image) in {took:.0f} s", file=sys.stderr)


if __name__ == "__main__":
    main()
