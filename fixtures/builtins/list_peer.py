"""Writes list.tsv beside this file: `List.*` of the profile that call no
block, computed with Python lists and arbitrary precision integers. The list of
length n holds 0 .. n-1. A list is its debug form, or `n=LEN first=F last=L
sum=S` past 70 items; a failure is `E:index` or `E:count`.
`python3 list_peer.py` rewrites the file."""
import os

MIN, MAX = -2**63, 2**63 - 1
LENS = [0, 1, 2, 3, 32, 33, 65]
GRID = [MIN, -1, 0, 1, 2, 3, 32, 33, 66, MAX]
COUNTS = [MIN, -1, 0, 1, 2, 33, 2**20 - 1, 2**20, 2**20 + 1, MAX]
LIMIT = 2**20
ITEM = 99


def text(items):
    if len(items) <= 70:
        return "[" + ", ".join(map(str, items)) + "]"
    return "n=%d first=%d last=%d sum=%d" % (len(items), items[0], items[-1], sum(items))


def base(n):
    return list(range(n))


def at(n, i):
    return str(i) if 0 <= i < n else "E:index"


def set_(n, i):
    xs = base(n)
    if not 0 <= i < n:
        return "E:index"
    xs[i] = ITEM
    return text(xs)


def take(n, k):
    return "E:count" if k < 0 else text(base(n)[:k])


def drop(n, k):
    return "E:count" if k < 0 else text(base(n)[k:])


def repeat(k):
    return "E:count" if k < 0 or k > LIMIT else text([7] * k)


lines = ["# lens " + " ".join(map(str, LENS)) + "; grid " + " ".join(map(str, GRID))
         + "; counts " + " ".join(map(str, COUNTS)),
         "# List.OP length, then the result for each value of its column; items are 0 .. n-1, set and append use 99, repeat uses 7"]
for n in LENS:
    lines.append("size\t%d\t%d" % (n, n))
    lines.append("reverse\t%d\t%s" % (n, text(base(n)[::-1])))
    lines.append("append\t%d\t%s" % (n, text(base(n) + [ITEM])))
    lines.append("concat\t%d\t%s" % (n, "\t".join(text(base(n) + base(m)) for m in LENS)))
    for name, f in (("at", at), ("set", set_), ("take", take), ("drop", drop)):
        lines.append("%s\t%d\t%s" % (name, n, "\t".join(f(n, g) for g in GRID)))
lines.append("repeat\t-\t" + "\t".join(repeat(k) for k in COUNTS))
here = os.path.dirname(os.path.abspath(__file__))
open(os.path.join(here, "list.tsv"), "w").write("\n".join(lines) + "\n")

