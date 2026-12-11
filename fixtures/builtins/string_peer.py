"""Writes string.tsv beside this file: `String.length`, `bytesize`, `at`,
`slice`, `reverse`, `compare`, `code`, `from_code`, `contains?`,
`starts_with?`, `ends_with?`, `split` and `join` over texts of 1, 2, 3 and 4 UTF-8 bytes per
character, computed with Python's `str`, which counts and orders code points.
A text is the hex of its UTF-8 bytes (`-` when empty); a List of texts is
their hex joined by `,` in brackets; an Int is decimal; a
Bool is `true` or `false`; `E:range` is RUNTIME-INDEX-OUT-OF-RANGE and
`E:char` RUNTIME-INVALID-CHARACTER. `python3 string_peer.py` rewrites the
file."""
import os

MIN, MAX = -2**63, 2**63 - 1

def hx(s): return s.encode().hex() or "-"

TEXTS = ["", "a", "é", "€", "\U0001F600", "aé€\U0001F600", "\U0001F600€éa",
         "～", "ab", "abc", "e\u0301"]
INDEXES = [MIN, -1, 0, 1, 2, 3, 4, 5, MAX]
CODES = [MIN, -1, 0, 65, 0xE9, 0x7FF, 0x800, 0x20AC, 0xD7FF, 0xD800, 0xDFFF, 0xE000, 0xFFFF, 0x10000,
         0x1F600, 0x10FFFF, 0x110000, MAX]

def at(s, i): return hx(s[i]) if 0 <= i < len(s) else "E:range"

def slice_(s, start, length):
    if start < 0 or length < 0 or start > len(s) or length > len(s) - start: return "E:range"
    return hx(s[start:start + length])

def code(s): return str(ord(s)) if len(s) == 1 else "E:char"

def from_code(n):
    if n < 0 or n > 0x10FFFF or 0xD800 <= n <= 0xDFFF: return "E:char"
    return hx(chr(n))

def compare(a, b): return str((a > b) - (a < b))

def lst(items): return "[" + ",".join(hx(i) for i in items) + "]"

def split(s, sep): return lst(list(s) if sep == "" else s.split(sep))

LISTS = [[], [""], ["a"], ["a", "b"], ["\u00e9", "", "\u20ac", "\U0001F600"], ["", ""]]

def row(*fields): return "\t".join(fields)

b = lambda v: "true" if v else "false"
lines = ["# texts " + " ".join(hx(t) for t in TEXTS),
         "# indexes " + " ".join(map(str, INDEXES)),
         "# codes " + " ".join(map(str, CODES)),
         "# OP, its arguments before the last place, then a result for each text, each index or each code "
         "in the last place"]
for name, f in [("length", lambda s: str(len(s))), ("bytesize", lambda s: str(len(s.encode()))),
                ("reverse", lambda s: hx(s[::-1])), ("code", code)]:
    lines.append(row(name, "-", "-", *(f(t) for t in TEXTS)))
lines.append(row("from_code", "-", "-", *(from_code(n) for n in CODES)))
for name, f in [("compare", compare), ("contains?", lambda a, b_: b(b_ in a)),
                ("starts_with?", lambda a, b_: b(a.startswith(b_))), ("ends_with?", lambda a, b_: b(a.endswith(b_)))]:
    for first in TEXTS:
        lines.append(row(name, hx(first), "-", *(f(first, second) for second in TEXTS)))
for first in TEXTS:
    lines.append(row("split", hx(first), "-", *(split(first, sep) for sep in TEXTS)))
REPEATS = [("a,,b", ","), (",a,", ","), ("aaa", "aa"), ("\u00e9\u00e9\u00e9", "\u00e9"), ("x\U0001F600\U0001F600y", "\U0001F600")]
for text, sep in REPEATS:
    lines.append(row("splitx", hx(text), hx(sep), split(text, sep)))
for items in LISTS:
    lines.append(row("join", lst(items), "-", *(hx(sep.join(items)) for sep in TEXTS)))
for first in TEXTS:
    lines.append(row("at", hx(first), "-", *(at(first, i) for i in INDEXES)))
    for start in INDEXES:
        lines.append(row("slice", hx(first), str(start), *(slice_(first, start, n) for n in INDEXES)))
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "string.tsv"), "w", newline="\n") as out:
    out.write("\n".join(lines) + "\n")
