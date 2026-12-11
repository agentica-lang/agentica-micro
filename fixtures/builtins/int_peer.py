"""Writes int.tsv beside this file: `Int.*` over a grid of values, computed
with Python's arbitrary precision integers, which is a model that does not
share the wrapping or checked arithmetic of the VM. One row per operation and
first argument (and per `low`, `high` for `clamp`), with a result for each
value of the grid in the second place; `E:overflow`, `E:count` and `E:range`
are the errors. `python3 int_peer.py` rewrites the file."""
import math, os

MIN, MAX = -2**63, 2**63 - 1
GRID = [MIN, -1, 0, 1, 63, 64, MAX]

def wrap(n):
    n %= 2**64
    return n - 2**64 if n >= 2**63 else n

def fit(n):
    return str(n) if MIN <= n <= MAX else "E:overflow"

def pow_(a, b):
    if b < 0: return "E:count"
    if a in (0, 1): return str(a if b else 1)
    if a == -1: return str(1 if b % 2 == 0 else -1)
    return "E:overflow" if b >= 64 else fit(a ** b)

def shift(kind, a, b):
    if b < 0: return "E:count"
    b = min(b, 64)
    if kind == "left": return str(wrap(a << b))
    if kind == "right": return str(a >> b)
    return str(wrap((a % 2**64) >> b))

BINARY = {
    "pow": pow_,
    "gcd": lambda a, b: fit(math.gcd(a, b)),
    "bit_and": lambda a, b: str(a & b),
    "bit_or": lambda a, b: str(a | b),
    "bit_xor": lambda a, b: str(a ^ b),
    "shift_left": lambda a, b: shift("left", a, b),
    "shift_right": lambda a, b: shift("right", a, b),
    "shift_right_unsigned": lambda a, b: shift("unsigned", a, b),
}

def clamp(a, low, high):
    return "E:range" if low > high else str(min(max(a, low), high))

lines = ["# grid " + " ".join(map(str, GRID)),
         "# Int.OP first [second [third]], then the result for each grid value in the last place"]
lines.append("abs\t-\t-\t" + "\t".join(fit(abs(a)) for a in GRID))
lines.append("bit_not\t-\t-\t" + "\t".join(str(~a) for a in GRID))
for name, f in BINARY.items():
    for a in GRID:
        lines.append("%s\t%d\t-\t%s" % (name, a, "\t".join(f(a, b) for b in GRID)))
for low in GRID:
    for high in GRID:
        lines.append("clamp\t%d\t%d\t%s" % (low, high, "\t".join(clamp(a, low, high) for a in GRID)))
here = os.path.dirname(os.path.abspath(__file__))
open(os.path.join(here, "int.tsv"), "w").write("\n".join(lines) + "\n")
