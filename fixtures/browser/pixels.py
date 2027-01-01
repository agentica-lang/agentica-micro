"""pixels.py PICTURE.png PIXELS: fails if a pixel of a screenshot is not the one
of its line, `x y rrggbb what`. A color may be off by 2, and `light`
and `dark` stand for any that is or is not bright."""

import struct
import sys
import zlib
from pathlib import Path


def rows(png: bytes) -> tuple[list[bytes], int]:
    """The rows of a PNG of 8 bits, and the bytes of a pixel."""
    at, data, width, size = 8, b"", 0, 0
    while at < len(png):
        length, kind = struct.unpack_from(">I4s", png, at)
        body = png[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            width, _, bits, color = struct.unpack_from(">IIBB", body)
            size = {2: 3, 6: 4}[color]
            assert bits == 8
        if kind == b"IDAT":
            data += body
        at += 12 + length
    raw, wide = zlib.decompress(data), width * size
    done = [bytes(wide)]
    low = int.from_bytes(b"\x7f" * wide, "big")
    for start in range(0, len(raw), wide + 1):
        kind, row = raw[start], bytearray(raw[start + 1 : start + 1 + wide])
        above = done[-1]
        if kind == 2:
            # Most rows: all bytes at once, with no carry from one to the next.
            a, b = int.from_bytes(row, "big"), int.from_bytes(above, "big")
            added = ((a & low) + (b & low)) ^ ((a ^ b) & ~low)
            done.append(added.to_bytes(wide, "big"))
            continue
        for i in range(wide):
            left, corner = (row[i - size], above[i - size]) if i >= size else (0, 0)
            guess = left + above[i] - corner
            nearest = min((left, above[i], corner), key=lambda x: abs(guess - x))
            base = (0, left, above[i], (left + above[i]) // 2, nearest)[kind]
            row[i] = (row[i] + base) & 0xFF
        done.append(bytes(row))
    return done[1:], size


def main() -> None:
    picture, size = rows(Path(sys.argv[1]).read_bytes())
    wrong = 0
    for line in Path(sys.argv[2]).read_text().splitlines():
        x, y, color, *what = line.split(" ", 3)
        seen = picture[int(y)][int(x) * size :][:3]
        if color in ("light", "dark"):
            off = color != ("light" if min(seen) >= 128 else "dark")
        else:
            off = any(abs(a - b) > 2 for a, b in zip(seen, bytes.fromhex(color)))
        if off:
            print(f"{x} {y}: {seen.hex()}, not {color}", *what, file=sys.stderr)
            wrong += 1
    sys.exit(wrong > 0)


main()
