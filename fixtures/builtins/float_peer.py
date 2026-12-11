"""Writes float.tsv beside this file: `Float.*` and `Math.sqrt` over a grid of
doubles (NaN, the infinities, -0.0, the subnormals, 0.49999999999999994, 2^52
and 2^63 included), computed with Python's exact integers and fractions, and
`math.sqrt`, which IEEE 754 rounds correctly. A float result is its 16 hex
digits of bits, `nan` for any NaN; an Int result is decimal; `E:number` is
RUNTIME-INVALID-NUMBER, `E:overflow` RUNTIME-INTEGER-OVERFLOW, `E:range`
RUNTIME-INVALID-RANGE. `python3 float_peer.py` rewrites the file."""
import math, os, random, struct
from fractions import Fraction

MIN, MAX = -2**63, 2**63 - 1
INF, NAN = math.inf, math.nan

def bits(x): return struct.unpack('<Q', struct.pack('<d', x))[0]
def from_bits(b): return struct.unpack('<d', struct.pack('<Q', b))[0]
def hexf(x): return "nan" if math.isnan(x) else "%016x" % bits(x)

GRID = [-INF, -2.0**63, -2.5, -1.5, -0.5, -0.0, 0.0, 5e-324, 0.49999999999999994, 0.5, 1.5, 2.5,
        4503599627370497.0, 2.0**63, 1e300, INF, NAN]
INTS = [MIN, -2**53 - 1, -1, 0, 1, 2**53 + 1, 2**62 + 1, MAX]
BOUNDS = [-1.5, -0.0, 0.0, 2.5, NAN]

def to_int(x):
    if math.isnan(x) or math.isinf(x): return "E:number"
    n = int(x)
    return str(n) if MIN <= n <= MAX else "E:overflow"

def floor(x): return to_int(float(math.floor(x))) if math.isfinite(x) else to_int(x)
def ceil(x): return to_int(float(math.ceil(x))) if math.isfinite(x) else to_int(x)

def rnd(x):
    if not math.isfinite(x): return to_int(x)
    f = Fraction(x)
    n = math.floor(abs(f) + Fraction(1, 2))
    n = -n if f < 0 else n
    return str(n) if MIN <= n <= MAX else "E:overflow"

def sqrt(x):
    if math.isnan(x): return "nan"
    if x < 0: return "E:number"
    return hexf(math.sqrt(x))

def clamp(x, low, high):
    if math.isnan(low) or math.isnan(high) or low > high: return "E:range"
    if x < low: return hexf(low)
    if x > high: return hexf(high)
    return hexf(x)

lines = ["# grid " + " ".join(hexf(x) for x in GRID),
         "# ints " + " ".join(map(str, INTS)),
         "# OP, then its arguments before the last place, then a result for each grid value in the last place"]
for name, f in [("to_int!", to_int), ("floor", floor), ("ceil", ceil), ("round", rnd), ("sqrt", sqrt),
                ("abs", lambda x: hexf(abs(x)))]:
    lines.append("%s\t-\t-\t%s" % (name, "\t".join(f(x) for x in GRID)))
lines.append("from_int\t-\t-\t" + "\t".join(hexf(float(n)) for n in INTS))
for low in BOUNDS:
    for high in BOUNDS:
        lines.append("clamp\t%s\t%s\t%s" % (hexf(low), hexf(high), "\t".join(clamp(x, low, high) for x in GRID)))
rng = random.Random(9)
sample = [rng.getrandbits(63) for _ in range(40)]
sample = [b for b in sample if not math.isnan(from_bits(b)) and not math.isinf(from_bits(b))]
sample += [bits(2.0), bits(1.0), bits(5e-324), bits(2.2250738585072014e-308), bits(1.7976931348623157e308)]
# the root of the double below 4 rounds up to 2 (the mantissa carries)
# the root of the double below 4 is just under the halfway point below 2, so it rounds down (no carry)
sample += [bits(math.nextafter(4.0, 0.0))]
# the exact root is just above a halfway point of the doubles, with an even and an odd lower neighbour
sample += [0x3ad610687fde5dae, 0x16879676a3059e02, 0x210ba672dc1bbb58, 0x4d7731da23784584]
for b in sample:
    lines.append("sqrt_of\t%016x\t-\t%s" % (b, hexf(math.sqrt(from_bits(b)))))
here = os.path.dirname(os.path.abspath(__file__))
open(os.path.join(here, "float.tsv"), "w").write("\n".join(lines) + "\n")

math_rows = []
positive = [5e-324, 1e-300, 0.1, 0.5, 0.9, 1.0, 1.1, 2.0, 3.0, 10.0, 100.0]
wide = [1e20, 1e100, 1e300, from_bits(0x7FEFFFFFFFFFFFFF)]
for name, fn, inputs in [
    ("exp", math.exp, positive + [-x for x in positive] + [-745.0, -710.0, 709.0]),
    ("log", math.log, positive + wide),
    ("log10", math.log10, positive + wide),
    ("sin", math.sin, positive + wide + [-x for x in positive + wide]),
    ("cos", math.cos, positive + wide + [-x for x in positive + wide]),
]:
    math_rows.extend(f"{name}\t{hexf(x)}\t{hexf(fn(x))}" for x in inputs)
with open(os.path.join(here, "math-peer.tsv"), "w", encoding="ascii") as output:
    output.write("\n".join(math_rows) + "\n")
