"""sound.py FILE LOG: finds the tones of each step of `sound.agc`, in their order,
in the signal that the output got: 32-bit floats, one channel. The log of the app
has its rate, and where the machine was too slow for the output: there a clip
leaves out what nobody heard, but the music does not."""

import math
import re
import sys
from array import array

name = sys.argv[1]
with open(sys.argv[2]) as file:
    log = file.read()
(rate,) = {int(hertz) for hertz in re.findall(r"^ios: the sound is in a file, (\d+) Hz$", log, re.M)}
signal = array("f")
with open(name, "rb") as file:
    signal.frombytes(file.read())
# All tones have whole waves in a tenth of a second, so none is heard as another.
part = rate // 10
TONES = [150, 200, 300, 350, 400, 500, 550, 600, 650, 700, 750, 800, 850, 1000, 1400, 2000]
waves = {
    hertz: [
        (math.cos(turn), math.sin(turn))
        for turn in (2 * math.pi * hertz * at / rate for at in range(part))
    ]
    for hertz in TONES
}


def tone(at: int, hertz: int) -> complex:
    wave = waves[hertz]
    real = sum(signal[at + n] * wave[n][0] for n in range(part))
    imaginary = sum(signal[at + n] * wave[n][1] for n in range(part))
    return complex(real, -imaginary) * 2 / part


heard = []
for at in range(0, len(signal) - part + 1, part):
    loud = {hertz: tone(at, hertz) for hertz in TONES}
    heard.append({hertz: level for hertz, level in loud.items() if abs(level) > 0.015})


# The clip may leave out what was right before too.
late = {
    (int(at) - before) // part
    for at in re.findall(r"^ios: the output was late at (\d+)$", log, re.M)
    for before in (0, rate // 100)
}
print("the output was late at", sorted(at / 10 for at in late), "s")


def near(tones: dict[int, complex], wanted: dict[int, float]) -> bool:
    return tones.keys() == wanted.keys() and all(
        abs(abs(tones[hertz]) - level) < 0.02 for hertz, level in wanted.items()
    )


def show(tones: dict[int, complex]) -> str:
    return " ".join(f"{hertz}:{abs(level):.2f}" for hertz, level in tones.items()) or "-"


place = 0


def find(what: str, wanted: dict[int, float], seconds: float, smooth: int = 0) -> None:
    """The next part of the signal that has these tones and no other, for so long.
    Between two steps half a second may have others. A wave that starts again too
    late or too soon is off by that part of a turn: that is for the music, also where
    the output was late."""
    global place
    start = place
    unsure = set() if smooth else late
    while start < len(heard) and not near(heard[start], wanted):
        start += 1
    end = start
    while end < len(heard) and (near(heard[end], wanted) or end in unsure):
        end += 1
    if start - place > 5 or end - start < seconds * 10:
        near_by = "\n".join(show(tones) for tones in heard[place : place + 60])
        raise SystemExit(f"{what}: not {wanted} for {seconds} s from {place / 10} s:\n{near_by}")
    print(f"{what}: {(end - start) / 10} s of {wanted}")
    place = end
    if smooth:
        turns = [level[smooth] for level in heard[start + 1 : end - 1]]
        off = max(abs(math.atan2((one / turns[0]).imag, (one / turns[0]).real)) for one in turns)
        gap = 1000 * off / (2 * math.pi * smooth)
        print(f"{smooth} Hz over its end: a gap of {gap:.3f} ms at most")
        if gap > 0.1:
            raise SystemExit(f"{smooth} Hz has a gap of {gap} ms")


while place < len(heard) and not heard[place]:
    place += 1
find("an OGG at half its rate", {150: 0.125, 350: 0.125}, 0.8)
find("its end", {}, 0.2)
eight = {500 + 50 * n: 0.05 for n in range(8)}
find("eight clips", eight, 0.6)
nine = {hertz: level for hertz, level in eight.items() if hertz != 500} | {2000: 0.05}
find("and one more", nine, 0.6)
del nine[2000]
find("the last one stopped", nine, 0.6)
find("the clip is dropped", {}, 0.6)
find("OGG", {300: 0.25}, 4, smooth=300)
find("MP3", {400: 0.24}, 4, smooth=400)
find("louder", {400: 0.48}, 0.6)
find("held", {}, 0.6)
find("not held", {400: 0.48}, 0.6)
find("a file that is no sound", {}, 0.6)
find("once", {1400: 0.25}, 0.3)
find("its end", {}, 0.6)

if not all(1000 in tones for tones in heard[-37:-2]):
    raise SystemExit("the clip does not go on after the app was hidden")

# From here on each tone lasts a second, and after it comes the next one: the
# music goes on from its place, also after an interruption and after the app was
# hidden.
ORDER = [200, 350, 600]
runs: list[list[int]] = []
for tones in heard[place:]:
    loudest = max(tones, key=lambda hertz: abs(tones[hertz]), default=0)
    if runs and runs[-1][0] == loudest:
        runs[-1][1] += 1
    else:
        runs.append([loudest, 1])
print("steps:", " ".join(f"{hertz}:{count / 10}" for hertz, count in runs))
# A part may have the end of one tone and the start of the next.
runs = [run for run in runs if run[0] in ORDER or run[1] > 1]
for at, (hertz, count) in enumerate(runs):
    if hertz != ORDER[at % 3]:
        raise SystemExit(f"step {at} is {hertz} Hz")
    if 0 < at < len(runs) - 1 and not 9 <= count <= 11:
        raise SystemExit(f"step {at}, {hertz} Hz, lasts {count / 10} s")
if len(runs) < 7:
    raise SystemExit(f"{len(runs)} steps")
