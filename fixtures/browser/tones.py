"""tones.py FOLDER: writes the sounds of the checks that need not be in the
repository: tones of one volume, and files that are no sound or too long."""

import math
import sys
import wave
from array import array
from pathlib import Path

CLIP = 1 << 20
MUSIC = 8 << 20
folder = Path(sys.argv[1])


def tone(name: str, rate: int, *parts: tuple[int, float], channels: int = 1) -> None:
    """Each part is a tone of so many Hz for so many seconds."""
    samples = array("h")
    for hertz, seconds in parts:
        for at in range(round(seconds * rate)):
            level = round(16384 * math.sin(2 * math.pi * hertz * at / rate))
            samples.extend([level] * channels)
    with wave.open(str(folder / name), "wb") as file:
        file.setparams((channels, 2, rate, 0, "NONE", ""))
        file.writeframes(samples.tobytes())


# As many bytes as a clip may have, with the 44 before its samples.
tone("limit.wav", 27000, (1000, (CLIP - 44) / 4 / 27000), channels=2)
assert (folder / "limit.wav").stat().st_size == CLIP
tone("long.wav", 8000, (1000, 10.001))
tone("theme.wav", 48000, (1400, 0.5))
tone("steps.wav", 48000, (210, 1), (370, 1), (610, 1))
tone("two.wav", 8000, (200, 6), (700, 5))
(folder / "over.wav").write_bytes(bytes(CLIP + 1))
(folder / "over.ogg").write_bytes(bytes(MUSIC + 1))
(folder / "empty.wav").write_bytes(b"")
(folder / "broken.wav").write_bytes((folder / "two.wav").read_bytes()[:40])
