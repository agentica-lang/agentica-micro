"""Writes text.tsv beside this file: `String.upcase`, `downcase`, `trim` and the
quoted (debug) form of a String, computed with Python's `str` and its
`unicodedata` (Unicode 15.1), which models them independently of this VM.

The C VM prints a character raw when it is graphic (a letter, mark, number,
punctuation, symbol or space separator) and escapes the rest; a joiner prints
raw right after a raw character that is not blank. It maps case with the
Unicode 17 tables, final sigma and the multi-character mappings included.
Python's data is older, so the bulk rows cover the code points that Python 15.1
assigns, minus the four that Unicode 16 changed (listed below with their
values); the characters added since are checked once against the pinned C
binary, code point by code point, when the pin moves.

A bulk row is a plane, and an FNV-1a digest of the output for every code point
of the plane, each followed by a separator: `\\n` (which resets everything), or
`a` (after which a joiner is raw). A text is the hex of its UTF-8 bytes (`-`
when empty). `python3 text_peer.py` rewrites the file."""
import os, unicodedata

CHANGED_IN_16 = {0x19B: 0xA7DC, 0x264: 0xA7CB, 0xA7D3: 0xA7D2, 0xA7D5: 0xA7D4}  # upcase

def hx(s): return s.encode().hex() or "-"

def fnv(data):
    h = 0xCBF29CE484222325
    for b in data: h = ((h ^ b) * 0x100000001B3) & (2**64 - 1)
    return "%016x" % h

def graphic(c): return unicodedata.category(c)[0] in "LMNPS" or unicodedata.category(c) == "Zs"

SHORT = {7: "\\a", 8: "\\b", 9: "\\t", 10: "\\n", 11: "\\v", 12: "\\f", 13: "\\r", 27: "\\e", 34: '\\"', 92: "\\\\"}

def quoted(s):
    out, join = ['"'], False
    for c in s:
        cp = ord(c)
        if cp in SHORT:
            out.append(SHORT[cp]); join = False
        elif graphic(c) or (join and (cp in (0x200C, 0x200D) or 0xE0020 <= cp <= 0xE007F)):
            out.append(c); join = unicodedata.category(c) != "Zs"
        else:
            out.append("\\u%04X" % cp if cp < 0x10000 else "\\U%08X" % cp); join = False
    out.append('"')
    return "".join(out)

def trim(s): return s.strip(" \t\n\x0c\r")

assigned = [cp for cp in range(0x110000)
            if not 0xD800 <= cp <= 0xDFFF and unicodedata.category(chr(cp)) != "Cn" and cp not in CHANGED_IN_16]
ranges = []
for cp in assigned:
    if ranges and ranges[-1][1] == cp - 1: ranges[-1][1] = cp
    else: ranges.append([cp, cp])

lines = ["# assigned " + " ".join("%x-%x" % tuple(r) for r in ranges),
         "# bulk: OP, plane, digest. A row: OP, text, result"]
for plane in range(17):
    cps = [cp for cp in assigned if cp >> 16 == plane]
    if not cps: continue
    for op, f, sep in [("upcase", str.upper, "\n"), ("downcase", str.lower, "\n"),
                       ("inspect", quoted, "\n"), ("inspect-after-a", quoted, "a")]:
        text = "".join(chr(cp) + sep for cp in cps)
        lines.append("\t".join([op, str(plane), fnv(f(text).encode())]))

UP = ["", "abc XYZ", "stra\U000000dfe", "\U00000149", "\U000001f0", "\U00000390", "\U0000fb03", "\U000001c5", "\U00001fb3", "\U000000ff", "\U00000131",
      "\U0000017f", "\U000000b5", "\U000000e9\U000000c0\U000000f1", "\U0001F600", "\U00001f80", "\U0000fb05"]
DOWN = ["", "ABC xyz", "\U00000130", "\U00001e9e", "\U00000391\U000003a3", "\U00000391\U000003a3\U00000391", "\U000003a3", "\U00000391\U000003a3.",
        "\U00000391\U000003a3 \U00000391", "\U00000391\U000003a3'\U00000391", "\U00000391\U000003a3\U00000301", "\U000003a3\U00000391", "\U00000391\U000003a3\U000003a3",
        "\U00000391\U000003a3\U0001F600", "\U00000391\U00000301\U000003a3", "1\U000003a3", "\U000001c5", "A\U00000130B"]
TRIM = ["", " ", " \t\n\x0c\r ", "  a b  ", "\r\nline\r\n", "\x0ba\x0b", "\U000000a0a\U000000a0", "\U00003000x\U00003000", "\U00002028a",
        " \U000000e9\U000020ac\U0001F600 "]
for op, f, texts in [("upcase", str.upper, UP), ("downcase", str.lower, DOWN), ("trim", trim, TRIM)]:
    for t in texts: lines.append("\t".join(["row-" + op, hx(t), hx(f(t))]))
for cp, up in CHANGED_IN_16.items(): lines.append("\t".join(["row-upcase", hx(chr(cp)), hx(chr(up))]))
for t in ["\u0085\U00002028\U00002029", "a\U0000200db", "\U0000200da", "\U000000a0\U0000200d", "\U0001F3F4\U000E0067\U000E007F", "\x7f\x00",
          "\U000000ad\U0000200d", "a\U000000ad\U0000200d", "a \U0000200d", "a\n\U0000200d", "\U000000ab\"\\\U000000bb", "\U0010FFFF\U0000ffff\U0000e000", "\U00000301e\U00000301"]:
    lines.append("\t".join(["row-inspect", hx(t), hx(quoted(t))]))
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "text.tsv"), "w", newline="\n") as out:
    out.write("\n".join(lines) + "\n")
