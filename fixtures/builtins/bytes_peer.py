"""Writes bytes.tsv beside this file: `Bytes.to_i`, `Bytes.index` and
`String.from_bytes` over a grid, computed with Python's integers, `bytes.find`
and the strict UTF-8 codec. One row per call: the entry, the bytes in hex, two
Int arguments (`-` when unused), then the result: `ok N`, `some N`, `none`,
`ok HEX` (the text), `E:KIND` (an error value) or `E:CODE@OFFSET` (a failure at
that span offset). `python3 bytes_peer.py` rewrites the file."""
import os

MIN, MAX = -2**63, 2**63 - 1
DIGITS = [b"", b"+", b"-", b"0", b"+0", b"-0", b"12", b"+12", b"-12", b"007",
          b" 12", b"12 ", b"1_2", b"0x1", b"1e3", b"+-1", b"--1", b"\xd9\xa1",
          b"9223372036854775807", b"9223372036854775808",
          b"-9223372036854775808", b"-9223372036854775809",
          b"+9223372036854775807", b"0000000000000000000000000009"]
WINDOW = b"x-42y"
WINDOW_INTS = [MIN, -1, 0, 1, 2, 4, 5, 6, MAX]
HAYSTACK = b"ab\x00ab\xff"
NEEDLES = [97, 98, 0, 255, 99, -1, 256, MIN, MAX]
FROMS = [MIN, -7, -6, -5, -1, 0, 1, 3, 5, 6, 7, MAX]
UTF8 = [b"", b"abc", b"\x00", b"\xc3\xa9", b"\xe2\x82\xac", b"\xf0\x9f\x98\x80",
        b"\xef\xbb\xbfa", b"\xc0\x80", b"\xc1\xbf", b"\xe0\x80\x80",
        b"\xed\xa0\x80", b"\xed\x9f\xbf", b"\xf4\x8f\xbf\xbf", b"\xf4\x90\x80\x80",
        b"\xe2\x82", b"a\xe2", b"\x80", b"\xbf", b"\xf5\x80\x80\x80", b"\xff",
        b"\xfe", b"a\xc3"]


def to_i(data):
    body = data[1:] if data[:1] in (b"+", b"-") else data
    if not body or not all(48 <= b <= 57 for b in body):
        return "E:number.parse"
    n = int(data)
    return "ok %d" % n if MIN <= n <= MAX else "E:number.range"


def to_i_range(data, start, length):
    if start < 0 or start > len(data) or length < 0 or length > len(data) - start:
        return "E:RUNTIME-INDEX-OUT-OF-RANGE@0"
    return to_i(data[start:start + length])


def index(data, byte, start):
    if start < 0:
        start += len(data)
    if not 0 <= byte <= 255 or start < 0 or start > len(data):
        return "none"
    at = data.find(bytes([byte]), start)
    return "none" if at < 0 else "some %d" % at


def from_bytes(data):
    try:
        return "ok " + data.decode("utf-8").encode("utf-8").hex()
    except UnicodeDecodeError:
        return "E:text.encoding"


rows = []
for data in DIGITS:
    rows.append(("to_i", data, 0, len(data), to_i_range(data, 0, len(data))))
for start in WINDOW_INTS:
    for length in WINDOW_INTS:
        rows.append(("to_i", WINDOW, start, length, to_i_range(WINDOW, start, length)))
for byte in NEEDLES:
    for start in FROMS:
        rows.append(("index", HAYSTACK, byte, start, index(HAYSTACK, byte, start)))
for data in UTF8:
    rows.append(("from_bytes", data, "-", "-", from_bytes(data)))
lines = ["# entry\tbytes (hex)\tfirst\tsecond\tresult"]
lines += ["\t".join([name, data.hex(), str(a), str(b), out]) for name, data, a, b, out in rows]
here = os.path.dirname(os.path.abspath(__file__))
open(os.path.join(here, "bytes.tsv"), "w").write("\n".join(lines) + "\n")
