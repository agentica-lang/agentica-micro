"""Writes number_text.tsv beside this file: `String.to_int!`, `to_float!`,
`multiply` and `replace`, computed with Python's `int`, `float` (correctly
rounded) and `str`, after the grammar of the C VM checked with a regular
expression over ASCII only. A text is the hex of its UTF-8 bytes (`-` when
empty); an Int is decimal; a Float is its 16 hex digits of bits (`nan` for a
NaN); `E:number` is RUNTIME-INVALID-NUMBER, `E:overflow`
RUNTIME-INTEGER-OVERFLOW, `E:count` RUNTIME-INVALID-COUNT, each with `@` and the
offset of its span from the call (the C VM's, see `error_lines.rs`). The
grammar regular expressions are transcribed from C: Python is independent for
the values only. `python3 number_text_peer.py` rewrites the file."""
import math, os, re, struct

MIN, MAX = -2**63, 2**63 - 1
LIMIT = 256 * 1024 * 1024

def hx(s): return s.encode().hex() or "-"
def hexf(x): return "nan" if math.isnan(x) else "%016x" % struct.unpack("<Q", struct.pack("<d", x))[0]

def to_int(s):
    if not re.fullmatch(r"[+-]?[0-9]+", s, re.A): return "E:number@0"
    n = int(s)
    return str(n) if MIN <= n <= MAX else "E:overflow@0"

SPECIAL = {"+inf.0": math.inf, "-inf.0": -math.inf, "+nan.0": math.nan}

def to_float(s):
    if s in SPECIAL: return hexf(SPECIAL[s])
    if not re.fullmatch(r"[+-]?[0-9]+(\.[0-9]+)?([eE][+-]?[0-9]+)?", s, re.A): return "E:number@0"
    x = float(s)
    if x == 0 and re.fullmatch(r"[+-]?[0-9]+", s): x = 0.0
    return hexf(x)

def multiply(s, n):
    if n < 0: return "E:count@2"
    if n == 0 or not s: return "-"
    if n > LIMIT // len(s.encode()): return "E:count@2"
    size = len(s.encode()) * n
    return hx(s * n) if size <= 40 else "len:%d" % size

def res(s): return hx(s)

INTS = ["", "+", "-", "0", "-0", "+0", "007", "-007", "5", "+5", "-5", "9223372036854775807", "+9223372036854775807",
        "9223372036854775808", "-9223372036854775808", "-9223372036854775809", "99999999999999999999",
        "99999999999999999999x", "-99999999999999999999", "0" * 30 + "5", "1" * 40, " 1", "1 ", "\t1", "1\n", "1_000",
        "0x10", "1e3", "1.0", ".5", "--1", "+-1", "1+", "1-", "１２", "٣", "²", "12​",
        "é", "nan", "inf", "+inf.0"]
FLOATS = ["", "+", "-", "0", "-0", "+0", "0.0", "-0.0", "0e0", "-0e0", "1.5", "-1.5", "+1.5", "007.5", "1e3", "1E3",
          "1e+3", "1e-3", "1e0005", "00.5e1", "1.5e400", "1e400", "-1e400", "1e-400", "-1e-400", "4.9e-324",
          "2.4703282292062327e-324", "2.4703282292062328e-324", "2.2250738585072011e-308", "2.2250738585072014e-308",
          "1.7976931348623157e308", "1.7976931348623158e308", "1.7976931348623159e308", "9007199254740993",
          "9007199254740993.0", "9007199254740993.0000000001", "9007199254740992.99999999999", "0.1", "0.3",
          "123456789012345678901234567890", "1e23", "8.41e21", "5e-324", "1e22", "1e-22", "123456789e-30",
          "1" + "0" * 400, "0." + "0" * 400 + "1", "1." + "1" * 800, "1e99999999999999999999",
          "1e-99999999999999999999", "0e99999999999999999999", "-0e-99999999999999999999",
          ".5", "5.", "1.e5", ".e5", "1e", "1e+", "1e-", "e5", "1e5.5", "1.5.5", "1__0", "1_0.5", "1_000", " 1.5",
          "1.5 ", "\n1.5", "1,5", "１.５", "١.5", "nan", "NaN", "inf", "Infinity", "-inf", "+inf.0",
          "-inf.0", "+nan.0", "-nan.0", "+INF.0", "inf.0", "0x1p3", "0x10", "1f", "1d", "1.5e5x"]
TEXTS = ["", "a", "é€\U0001F600", "abc"]
COUNTS = [MIN, -1, 0, 1, 2, 3, 10, 1000, LIMIT + 1, MAX]
EDGES = [("a", LIMIT), ("abc", LIMIT // 3 + 1), ("\u00e9", LIMIT // 2 + 1)]
SOURCES = ["", "abc", "aaaa", "é€\U0001F600é", "abab"]
FROMS = ["", "a", "aa", "é", "ab", "x", "\U0001F600é", "abc"]
TOS = ["", "-", "éé", "\U0001F600\U0001F600"]

lines = ["# OP, then its text, then its argument, then the results"]
for s in INTS:
    integer = to_int(s)
    result = {
        "E:number@0": "number.parse",
        "E:overflow@0": "number.range",
    }.get(integer, integer)
    lines.append("\t".join(["to_int", hx(s), result, integer]))
for s in FLOATS: lines.append("\t".join(["to_float", hx(s), "-", to_float(s)]))
for s in TEXTS:
    for n in COUNTS:
        lines.append("\t".join(["multiply", hx(s), str(n), multiply(s, n)]))
for s, n in EDGES:
    lines.append("\t".join(["multiply", hx(s), str(n), multiply(s, n)]))
for s in SOURCES:
    for f in FROMS:
        lines.append("\t".join(["replace", hx(s), hx(f), *(hx(s.replace(f, t)) for t in TOS)]))
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "number_text.tsv"), "w", newline="\n") as out:
    out.write("\n".join(lines) + "\n")
