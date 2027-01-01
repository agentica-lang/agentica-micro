"""light.py PICTURE.bmp LIGHT: fails if a pixel is not as bright as its line says,
`x y light what` or `x y dark what`. What iOS shows over an app has no fixed
colors."""

import struct
import sys
from pathlib import Path

data = Path(sys.argv[1]).read_bytes()
(start,) = struct.unpack_from("<I", data, 10)
width, height, _, bits = struct.unpack_from("<iiHH", data, 18)
stride = (width * bits + 31) // 32 * 4
wrong = 0
for line in Path(sys.argv[2]).read_text().splitlines():
    x, y, want, what = line.split(" ", 3)
    row = height - 1 - int(y) if height > 0 else int(y)
    at = start + row * stride + int(x) * bits // 8
    seen = "light" if min(data[at : at + 3]) >= 128 else "dark"
    if seen != want:
        print(f"{x} {y}: {seen}, not {want} {what}", file=sys.stderr)
        wrong += 1
sys.exit(wrong > 0)
