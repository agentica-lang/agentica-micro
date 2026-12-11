"""Writes sort.tsv beside this file: `List.sort_by` on lists of keys, each row
the kind of the keys, the keys and the order of the items after the sort.
Python's `sorted` is stable, as the merge sort of the C VM is, so a row is the
indexes sorted by key: integers as numbers, floats with `-0` equal to `0` and
every `NaN` after all the others, texts by their UTF-8 bytes (shorter first
when one is a prefix of the other). `python3 sort_peer.py` rewrites the
file."""
import math
import os
import struct

M64 = 2**64 - 1


class Rng:
    def __init__(self, seed):
        self.x = seed

    def next(self, n):
        self.x = (self.x * 6364136223846793005 + 1442695040888963407) & M64
        return (self.x >> 33) % n


def float_hex(x):
    return "%016x" % struct.unpack(">Q", struct.pack(">d", x))[0]


def sort_key(kind, k):
    if kind == "f":
        return (1, 0.0) if math.isnan(k) else (0, k)
    return k.encode() if kind == "s" else k


def show(kind, k):
    if kind == "i":
        return str(k)
    return float_hex(k) if kind == "f" else "s" + k.encode().hex()


INTS = [-2**63, -2**63 + 1, -5, -1, 0, 1, 2, 7, 2**62, 2**63 - 1]
FLOATS = [-math.inf, -1e300, -2.5, -0.0, 0.0, 1e-320, 0.5, 1.0, 2.5, 1e300, math.inf,
          math.nan, -math.nan, float("nan")]
TEXTS = ["", "a", "b", "ab", "abc", "B", "z", chr(0xE9), "e", chr(0x3042), chr(0x3042) + chr(0x3044),
         chr(0x1F600), chr(0xFFFD), "abd"]
POOLS = {"i": INTS, "f": FLOATS, "s": TEXTS}

rng = Rng(7)
rows = []
for n in [0, 1, 2, 3, 5, 8, 17, 32, 33, 64, 65, 100, 257]:
    for kind in "ifs":
        for spread in [2, 5, len(POOLS[kind])]:
            pool = POOLS[kind][:spread] if spread < len(POOLS[kind]) else POOLS[kind]
            keys = [pool[rng.next(len(pool))] for _ in range(n)]
            rows.append((kind, keys))
for kind in "ifs":
    ordered = sorted(POOLS[kind], key=lambda k: sort_key(kind, k))
    rows.append((kind, ordered))
    rows.append((kind, ordered[::-1]))
    rows.append((kind, ordered + ordered))
rows.append(("i", list(range(70))))
rows.append(("i", list(range(70, 0, -1))))
rows.append(("i", [3] * 40))

here = os.path.dirname(os.path.abspath(__file__))
lines = ["# kind (i, f or s), the keys (numbers, the 16 hex digits of the float, s and the hex of the UTF-8 bytes), then the order of the items"]
for kind, keys in rows:
    order = sorted(range(len(keys)), key=lambda i: sort_key(kind, keys[i]))
    lines.append("%s\t%s\t%s" % (kind, " ".join(show(kind, k) for k in keys), " ".join(map(str, order))))
open(os.path.join(here, "sort.tsv"), "w").write("\n".join(lines) + "\n")
