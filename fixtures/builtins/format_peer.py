"""Writes format.tsv beside this file: `Format.int`, `Format.float` and
`Format.text`, computed with Python's `int`, `str`, `%` on floats (correctly
rounded from the exact binary value, as C's `%.*f`) and `len`. The padding and
the limits (width 0 to 1000, precision 0 to 50, flags 0 to 7: left, zero, hex)
are the rules of `vm/strings.c` written again: Python is independent for the
digits and the rounding only.

A text is the hex of its UTF-8 bytes (`-` when empty); a Float is its 16 hex
digits of bits; `E:count@N` is RUNTIME-INVALID-COUNT at the span N after the
call. A grid row (`grid`) is one input with every precision, width and flag of its
lists,
and the result is the FNV-1a of every output, each followed by `\\n`; an
`ex` row is one call with its result. `python3 format_peer.py` rewrites the
file."""
import math, os, struct

MIN, MAX = -2**63, 2**63 - 1
WIDTHS = [0, 1, 2, 5, 9, 20, 21, 1000]
FLAGS = range(8)

def hx(s): return s.encode().hex() or "-"
def hexf(x): return "%016x" % struct.unpack("<Q", struct.pack("<d", x))[0]
def unf(h): return struct.unpack("<d", struct.pack("<Q", int(h, 16)))[0]

def fnv(data):
    h = 0xCBF29CE484222325
    for b in data: h = ((h ^ b) * 0x100000001B3) & (2**64 - 1)
    return "%016x" % h

def pad(text, width, flags, sign):
    n = max(0, width - len(text))
    if flags & 1: return text + " " * n
    if flags & 2: return text[:sign] + "0" * n + text[sign:]
    return " " * n + text

def bad(n, at, lo, hi): return None if lo <= n <= hi else "E:count@%d" % at

def fmt_int(n, width, flags):
    e = bad(width, 2, 0, 1000) or bad(flags, 3, 0, 7)
    if e: return e
    sign = "-" if n < 0 else ""
    return hx(pad(sign + (format(abs(n), "x") if flags & 4 else str(abs(n))), width, flags, len(sign)))

def fmt_float(x, precision, width, flags):
    e = bad(precision, 2, 0, 50) or bad(width, 3, 0, 1000) or bad(flags, 4, 0, 7)
    if e: return e
    if math.isnan(x): text, flags = "NaN", flags & ~2
    elif math.isinf(x): text, flags = ("Inf" if x > 0 else "-Inf"), flags & ~2
    else: text = "%.*f" % (precision, x)
    return hx(pad(text, width, flags, 1 if text.startswith("-") else 0))

def fmt_text(s, width, flags):
    e = bad(width, 2, 0, 1000) or bad(flags, 3, 0, 7)
    if e: return e
    return hx(s if width <= len(s) else pad(s, width, flags & 1, 0))

INTS = [MIN, MIN + 1, -1000, -255, -10, -1, 0, 1, 9, 10, 42, 255, 48879, 10**18, MAX]
FLOATS = [0.0, -0.0, 0.5, 1.5, 2.5, 3.5, 0.125, 0.375, 2.675, 1.005, -0.5, -0.001, 1e-7, 123456.789, 0.1, 1 / 3,
          2 / 3, 9.5, 0.95, 99.95, 1e15, 1e22, 123456789.123456789, 5e-324, 2.2250738585072014e-308,
          1.7976931348623157e308, -1.7976931348623157e308, math.inf, -math.inf, math.nan]
PRECISIONS = [0, 1, 2, 3, 6, 17, 50]
TEXTS = ["", "a", "ab", "héllo", "日本", "toolong", "é", "\U0001F600\U0001F600", "x" * 40]

def grid(rows, op, first, results):
    out = []
    for r in results: out.append(r + "\n")
    rows.append("\t".join(["grid", op, first, fnv("".join(out).encode())]))

lines = ["# grid, OP, input, FNV-1a of the outputs for every width and flag; ex, OP, arguments, result",
         "# widths " + " ".join(map(str, WIDTHS)), "# precisions " + " ".join(map(str, PRECISIONS))]
for n in INTS:
    grid(lines, "int", str(n), [fmt_int(n, w, f) for w in WIDTHS for f in FLAGS])
for x in FLOATS:
    grid(lines, "float", hexf(x), [fmt_float(x, p, w, f) for p in PRECISIONS for w in WIDTHS for f in FLAGS])
for s in TEXTS:
    grid(lines, "text", hx(s), [fmt_text(s, w, f) for w in WIDTHS for f in FLAGS])
EX_INT = [(42, 5, 0), (-42, 5, 0), (-42, 6, 2), (255, 6, 4), (-255, 8, 6), (7, 0, 0), (-5, 4, 1), (MIN, 0, 4),
          (MAX, 21, 0), (5, -1, 0), (5, 1001, 0), (5, 0, 8), (5, 0, -1), (5, 1001, 8), (5, -1, -1), (MIN, 1000, 0)]
EX_FLOAT = [(2.5, 0, 0, 0), (0.125, 2, 8, 2), (-0.0, 1, 0, 0), (-1.5, 3, 9, 2), (math.inf, 2, 8, 2), (math.nan, 0, 6, 1),
            (1e22, 0, 0, 0), (0.1, 50, 0, 0), (1.0, -1, 0, 0), (1.0, 51, 0, 0), (1.0, 0, -1, 0), (1.0, 0, 1001, 0),
            (1.0, 0, 0, -1), (1.0, 0, 0, 8), (1.0, 51, 1001, 8), (1.0, 0, 1001, 8)]
EX_TEXT = [("héllo", 8, 0), ("héllo", 8, 1), ("héllo", 8, 3), ("héllo", 5, 0), ("héllo", 2, 0),
           ("", 3, 0), ("a", -1, 0), ("a", 1001, 0), ("a", 0, -1), ("a", 0, 8), ("a", 1001, 8)]
for a in EX_INT: lines.append("\t".join(["ex", "int", *map(str, a), fmt_int(*a)]))
for x, *a in EX_FLOAT: lines.append("\t".join(["ex", "float", hexf(x), *map(str, a), fmt_float(x, *a)]))
for s, *a in EX_TEXT: lines.append("\t".join(["ex", "text", hx(s), *map(str, a), fmt_text(s, *a)]))
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "format.tsv"), "w", newline="\n") as out:
    out.write("\n".join(lines) + "\n")
