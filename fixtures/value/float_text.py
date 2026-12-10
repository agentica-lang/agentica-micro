"""Writes float-text.tsv beside this file: the cases of the C test of the pin
(`python3 float_text.py TAG_CHECKOUT/vm/tests/float_text_test.c`), then fixed
cases and random ones (seed 8). Rows 1-40 are the C VM; the rest come from a
port of the reference formatter of that test (the exact digits, then the first
length 1 to 17 that reads back), which the C test proves equal to the VM. The
port is checked against the 40 C cases first."""
import math, os, random, re, struct, sys
from decimal import Decimal

def to_bits(x): return struct.unpack('<Q', struct.pack('<d', x))[0]
def from_bits(b): return struct.unpack('<d', struct.pack('<Q', b))[0]

def reference(x):
    if math.isnan(x): return "+nan.0"
    if math.isinf(x): return "+inf.0" if x > 0 else "-inf.0"
    out = ""
    if math.copysign(1, x) < 0:
        out = "-"; x = -x
    if x == 0: return out + "0.0"
    exact = "%.767e" % x
    mant, e = exact.split("e"); e = int(e)
    alld = mant.replace(".", "")
    found = None
    for precision in range(1, 18):
        for attempt in (0, 1):
            digits = list(alld[:precision]); de = e
            if (alld[precision] >= '5') != (attempt == 1):
                k = precision
                while k > 0 and digits[k-1] == '9':
                    digits[k-1] = '0'; k -= 1
                if k == 0:
                    digits[0] = '1'; de += 1
                else:
                    digits[k-1] = str(int(digits[k-1]) + 1)
            text = digits[0] + "." + "".join(digits[1:]) + "e" + str(de)
            if float(text) == x:
                found = (digits, de); break
        if found: break
    digits, e = found
    n = len(digits)
    while n > 1 and digits[n-1] == '0': n -= 1
    d = "".join(digits[:n])
    ed = len(str(abs(e)))
    positional = n + 1 if n > e + 1 else e + 3
    scientific = n + (1 if n > 1 else 0) + 2 + ed
    if e < -4 or (e >= 0 and positional > 16 and positional > scientific):
        return out + d[0] + ("." + d[1:] if n > 1 else "") + "e" + ("-" if e < 0 else "+") + str(abs(e))
    if e < 0:
        return out + "0." + "0" * (-1 - e) + d
    whole = e + 1
    if n > whole:
        return out + d[:whole] + "." + d[whole:]
    return out + d + "0" * (whole - n) + ".0"

cases = []
src = open(sys.argv[1]).read()
for bits, text in re.findall(r'\{0x([0-9a-fA-F]+)ULL, "([^"]*)"\}', src):
    cases.append((int(bits, 16), text))
for bits, text in cases:
    assert reference(from_bits(bits)) == text, (hex(bits), text, reference(from_bits(bits)))
rng = random.Random(8)
extra = []
while len(extra) < 60:                       # any bit pattern
    b = rng.getrandbits(64)
    if not math.isnan(from_bits(b)) and not math.isinf(from_bits(b)): extra.append(b)
while len(extra) < 120:                      # short decimals at every magnitude
    digits = rng.randint(1, 17)
    x = float("%de%d" % (rng.randrange(10**(digits-1), 10**digits), rng.randint(-330, 300)))
    if not math.isinf(x): extra.append(to_bits(x))
for k in range(1, 40):                       # powers of two and neighbours
    extra.append(to_bits(2.0 ** rng.randint(-1074, 1023)))
for bits in (0x3e60000000000000, 0x4310000000000001):   # exact ties
    extra.append(bits)
for text in ['1e12','1e13','1.5e13','1e14','1.2e14','123456789012345.0','1234567890123456.0','1e15','1.5e15','1e-4','1.5e-4','1.5e-5','0.5','100.0']:
    extra.append(to_bits(float(text)))
for bits in extra:
    cases.append((bits, reference(from_bits(bits))))
seen = set(); lines = []
for bits, text in cases:
    if bits in seen: continue
    seen.add(bits); lines.append("%016x\t%s" % (bits, text))
open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "float-text.tsv"), "w").write(
    "# bits (hex) and text. Rows 1-40: C VM of the pin (vm/tests/float_text_test.c); the rest: port of the C reference, which the C test proves equal to the VM\n"
    + "\n".join(lines) + "\n")
print(len(lines))
