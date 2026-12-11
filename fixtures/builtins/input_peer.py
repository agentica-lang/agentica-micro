"""Writes input.tsv beside this file: what `IO.gets!` returns until the end of
input, what `IO.read` returns, and what `IO.read` returns after one `IO.gets!`,
for inputs with every line ending (`\\n`, `\\r`, `\\r\\n`), with no ending on the
last line, and with invalid UTF-8, computed with Python's `bytes.splitlines`
(which splits on those three endings only) and `bytes.decode(errors="replace")`
(one U+FFFD for each maximal invalid sequence, as `agc_utf8_decode`). A text is
the hex of its UTF-8 bytes (`-` when empty, `_` for an empty line in a list of
lines, which are joined by `,`); an input is the hex of its bytes. `python3
input_peer.py` rewrites the file."""
import os

INPUTS = [b"", b"a", b"a\n", b"a\nb", b"a\nb\n", b"\n", b"\n\n", b"\r", b"\r\n", b"\r\r\n", b"\n\r", b"a\r\nb",
          b"a\rb", b"a\r\n\r\nb", b"a\r", b"a\r\r", b"a\r\n", b"  a  \n b", b"a\x00b\n", b"\xc3\xa9\xe2\x82\xac\xf0\x9f\x98\x80\n",
          b"\xff", b"a\xffb\n", b"\xc3", b"\xc3\x28", b"\xe2\x82", b"\xe2\x82\n\xe2\x82", b"\xf0\x9f\x98",
          b"\xf0\x9f\x98\x80\xf0\x9f", b"\xed\xa0\x80", b"\xc0\x80", b"\xf4\x90\x80\x80", b"\x80\x80\n\x80",
          b"\xe2\x82\r\xac", b"x" * 4100 + b"\nabc", b"x" * 4100 + b"\nabc\r",
          b"x" * 4100 + b"\n" + b"y" * 4200 + b"\r\n" + b"z" * 4100]

def hx(b): return b.hex() or "-"
def text(b): return hx(b.decode("utf-8", errors="replace").encode())

lines = ["# OP: input, the lines of IO.gets!, IO.read, IO.read after one IO.gets!"]
for data in INPUTS:
    parts = data.splitlines(keepends=True)
    got = ",".join(("_" if not p else text(p)) for p in data.splitlines()) or "-"
    rest = text(b"".join(parts[1:]))
    lines.append("\t".join(["input", hx(data), got, text(data), rest]))
with open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "input.tsv"), "w", newline="\n") as out:
    out.write("\n".join(lines) + "\n")
