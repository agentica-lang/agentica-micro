"""Writes list.tsv and range.tsv beside this file: `List.*` of the profile
that call no block, and `Range.*` except `each`, `first` and `last`,
computed with Python lists and arbitrary precision integers. The list of
length n holds 0 .. n-1. A list is its debug form, or `n=LEN first=F last=L
sum=S` past 70 items; a failure is `E:index`, `E:count` or `E:overflow`.
`python3 list_peer.py` rewrites the files."""
import os

MIN, MAX = -2**63, 2**63 - 1
LENS = [0, 1, 2, 3, 32, 33, 65]
GRID = [MIN, -1, 0, 1, 2, 3, 32, 33, 66, MAX]
COUNTS = [MIN, -1, 0, 1, 2, 33, 2**20 - 1, 2**20, 2**20 + 1, MAX]
ENDS = [MIN, -1, 0, 2**20, MAX]
PROBES = [MIN, -1, 0, 1, 2, 4, 5, MAX]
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


def bounds(a, b, exclusive):
    last = b - 1 if exclusive else b
    return (a, last) if a <= last else None


def size(a, b, exclusive):
    r = bounds(a, b, exclusive)
    n = 0 if r is None else r[1] - r[0] + 1
    return "E:overflow" if n > MAX else str(n)


def to_a(a, b, exclusive):
    r = bounds(a, b, exclusive)
    n = 0 if r is None else r[1] - r[0] + 1
    return "E:count" if n > LIMIT else text(list(range(a, a + n)))


def include(a, b, exclusive, x):
    r = bounds(a, b, exclusive)
    return str(r is not None and r[0] <= x <= r[1]).lower()


lines = ["# probes " + " ".join(map(str, PROBES)),
         "# Range.OP start end kind (.. or ...), then the result; include? has one for each probe"]
for a in ENDS:
    for b in ENDS:
        for kind, exclusive in (("..", False), ("...", True)):
            head = "%d\t%d\t%s" % (a, b, kind)
            lines.append("size\t%s\t%s" % (head, size(a, b, exclusive)))
            lines.append("to_a\t%s\t%s" % (head, to_a(a, b, exclusive)))
            lines.append("include?\t%s\t%s" % (head, "\t".join(include(a, b, exclusive, x) for x in PROBES)))
open(os.path.join(here, "range.tsv"), "w").write("\n".join(lines) + "\n")
