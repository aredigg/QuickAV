#!/usr/bin/env python3
"""Replace the iTunes metadata (moov/udta/meta/ilst) of an MP4 test fixture.

Usage: tag.py FILE SPEC.json

ffmpeg cannot write everything ViDL writes (freeform `----` tags, whole-number `tves`/`tvsn`
values, `keyw`, `rtng`), so the fixture script lets ffmpeg create the media and this tool
writes the tags, the same way ViDL's mutagen step does.

SPEC.json is a list of tags, each one of:
  ["©nam", "text", "Title"]          UTF-8 text (data type 1)
  ["tves", "int", 268, 4]                 signed big-endian integer, width in bytes (type 21)
  ["trkn", "pair", 3, 12]                 number/total pair (type 0)
  ["gnre", "u16", 18]                     unsigned 16-bit value (type 0)
  ["covr", "png", "path/to/cover.png"]    image file (type 14; "jpeg" gives type 13)
  ["----", "freeform", "VIDEO_URL", "https://..."]

Only files whose `moov` comes after the media data are accepted: growing `moov` then moves
no media, so chunk offsets stay valid. Standard library only; run with `python3 -I`.
"""

import json
import struct
import sys


def box(kind: bytes, body: bytes) -> bytes:
    """Return a box with a 32-bit size header."""
    return struct.pack(">I", len(body) + 8) + kind + body


def data_atom(type_code: int, value: bytes) -> bytes:
    """Return a `data` atom: type indicator, empty locale, value."""
    return box(b"data", struct.pack(">II", type_code, 0) + value)


def encode_tag(spec: list) -> bytes:
    """Encode one SPEC entry as an ilst item."""
    key = spec[0].encode("latin-1")
    kind = spec[1]
    if kind == "text":
        return box(key, data_atom(1, spec[2].encode("utf-8")))
    if kind == "int":
        return box(key, data_atom(21, spec[2].to_bytes(spec[3], "big", signed=True)))
    if kind == "pair":
        return box(key, data_atom(0, struct.pack(">HHHH", 0, spec[2], spec[3], 0)))
    if kind == "u16":
        return box(key, data_atom(0, struct.pack(">H", spec[2])))
    if kind in ("png", "jpeg"):
        with open(spec[2], "rb") as image:
            return box(key, data_atom(14 if kind == "png" else 13, image.read()))
    if kind == "freeform":
        mean = box(b"mean", b"\0\0\0\0" + b"com.apple.iTunes")
        name = box(b"name", b"\0\0\0\0" + spec[2].encode("utf-8"))
        return box(b"----", mean + name + data_atom(1, spec[3].encode("utf-8")))
    raise ValueError(f"unknown tag kind {kind!r}")


def children(data: bytes, start: int, end: int):
    """Yield (offset, size, kind) for each box between start and end."""
    offset = start
    while offset + 8 <= end:
        size, kind = struct.unpack(">I4s", data[offset : offset + 8])
        if size == 1:
            size = struct.unpack(">Q", data[offset + 8 : offset + 16])[0]
        elif size == 0:
            size = end - offset
        yield offset, size, kind
        offset += size


def find(data: bytes, start: int, end: int, kind: bytes):
    """Return (offset, size) of the first child box of the given kind, or None."""
    for offset, size, found in children(data, start, end):
        if found == kind:
            return offset, size
    return None


def main() -> None:
    """Rewrite the ilst of the file named on the command line."""
    path, spec_path = sys.argv[1], sys.argv[2]
    with open(path, "rb") as handle:
        data = bytearray(handle.read())
    with open(spec_path, encoding="utf-8") as handle:
        tags = json.load(handle)

    moov = find(data, 0, len(data), b"moov")
    mdat = find(data, 0, len(data), b"mdat")
    if moov is None:
        sys.exit("no moov box")
    if mdat is not None and mdat[0] > moov[0]:
        sys.exit("moov must come after mdat (do not use +faststart)")

    # Path of boxes from moov down to ilst; meta is a full box (4 extra header bytes).
    path_boxes = [moov]
    udta = find(data, moov[0] + 8, moov[0] + moov[1], b"udta")
    meta = udta and find(data, udta[0] + 8, udta[0] + udta[1], b"meta")
    ilst = meta and find(data, meta[0] + 12, meta[0] + meta[1], b"ilst")
    if not ilst:
        sys.exit("no moov/udta/meta/ilst; give ffmpeg at least one -metadata value")
    path_boxes += [udta, meta]

    new_ilst = box(b"ilst", b"".join(encode_tag(tag) for tag in tags))
    delta = len(new_ilst) - ilst[1]
    data[ilst[0] : ilst[0] + ilst[1]] = new_ilst
    for offset, size in path_boxes:
        data[offset : offset + 4] = struct.pack(">I", size + delta)

    with open(path, "wb") as handle:
        handle.write(data)


if __name__ == "__main__":
    main()
