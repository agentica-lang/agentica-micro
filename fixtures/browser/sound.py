"""sound.py URL START CHROME...: opens the page of `sound.agcb`, which prints
START, gives it touches and keys, and listens to the signal that goes to the
speakers (`sound-page.js`)."""

import math
import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from devtools import Page  # noqa: E402

url, start, *chrome = sys.argv[1:]
page = Page(chrome)
ask, session = page.ask, page.session
want = ""


def js(code: str) -> object:
    """It is no sign of the user for the browser."""
    return page.js(code, gesture=False)


def near(heard: dict[str, float], wanted: dict[int, float]) -> bool:
    return heard.keys() == {str(hertz) for hertz in wanted} and all(
        abs(heard[str(hertz)] - volume) < 0.04 for hertz, volume in wanted.items()
    )


def hears(
    what: str, wanted: dict[int, float], stays: bool = True, never: int = 0
) -> None:
    """Waits for these tones, by their Hz, each with its volume, and no other.
    The one of `never` is not heard meanwhile."""
    end = time.monotonic() + 15
    while not near(heard := js("heard()"), wanted):
        if str(never) in heard:
            raise SystemExit(f"{what}: heard {heard}")
        if time.monotonic() > end:
            raise SystemExit(f"{what}: wanted {wanted} and heard {heard}")
        time.sleep(0.02)
    if stays:
        time.sleep(0.3)
        if not near(heard := js("heard()"), wanted):
            raise SystemExit(f"{what}: wanted {wanted} and then heard {heard}")
    print(f"{what}: {wanted}")


def waits(condition: str) -> None:
    js(f"new Promise(function look(go) {{ {condition} ? go() : setTimeout(look, 5, go) }})")


def prints(text: str) -> None:
    global want
    want += text
    end = time.monotonic() + 20
    while (shown := js("document.querySelector('#output')?.textContent")) != want:
        if time.monotonic() > end:
            raise SystemExit(f"wanted\n{want}\nand got\n{shown}")
        time.sleep(0.01)


def press(key: str, done: bool = True) -> None:
    ask("Input.dispatchKeyEvent", session, type="keyDown", key=key, text=key)
    ask("Input.dispatchKeyEvent", session, type="keyUp", key=key)
    if done:
        prints(f"{key}\n")


def made(key: str) -> None:
    """A key that the page makes is no sign of the user."""
    js(f"dispatchEvent(new KeyboardEvent('keydown', {{ key: '{key}' }})), 0")
    prints(f"{key}\n")


def finger(kind: str, *points: dict[str, int]) -> None:
    ask("Input.dispatchTouchEvent", session, type=f"touch{kind}", touchPoints=points)


def smooth(hertz: int) -> None:
    """Listens for longer than the track, so its end is there. A wave that
    starts again too late or too soon is off by that part of a turn."""
    time.sleep(0.5)
    off = 0
    for _ in range(5):
        time.sleep(0.5)
        off = max(off, js(f"roughness({hertz})"))
    gap = 1000 * off / (2 * math.pi * hertz)
    print(f"{hertz} Hz over its end: a gap of {gap:.3f} ms at most")
    if gap > 0.1:
        raise SystemExit(f"{hertz} Hz has a gap of {gap} ms")


def opens() -> None:
    global want
    want = open(start, encoding="utf-8").read()
    ask("Page.navigate", session, url=url)
    prints("")
    # The page hears keys from its first picture on.
    waits("document.body.classList.contains('drawn')")


opens()

# The clips and the music of before the first touch.
time.sleep(0.5)
hears("before a touch", {})
made("h")
made("r")
finger("Start", {"x": 20, "y": 20})
made("8")
hears("a finger that is down", {})
# The program plays a clip as it hears of the touch.
press_9 = "dispatchEvent(new KeyboardEvent('keydown', { key: '9' }))"
js(f"addEventListener('pointerup', () => {press_9}, {{ once: true }})")
finger("End")
prints("9\n")
hears("the clip of the touch, and the music from its start", {200: 0.5, 2000: 0.1})
press("x")
press("h")
hears("held", {})
press("r")
hears("where it was held", {200: 0.5}, stays=False)
hears("its second tone", {700: 0.5})
press("h")
press("r")
hears("held and not from its start", {700: 0.5}, never=200)
hears("it ended", {})

# Each format, and its end.
press("o")
hears("OGG", {300: 0.5})
smooth(300)
press("m")
hears("MP3", {400: 0.5})
smooth(400)
press("w")
hears("WAV", {1400: 0.5})
smooth(1400)
press("v")
hears("louder", {1400: 1.0})

# 0.5 to 0.85 times 1000 Hz, and one more, of 2.0, takes the place of the first.
eight = {500 + 50 * n: 0.1 for n in range(8)}
press("8")
hears("eight clips", eight | {1400: 1.0})
press("9")
nine = {hertz: volume for hertz, volume in eight.items() if hertz != 500} | {2000: 0.1}
hears("and one more", nine | {1400: 1.0})
press("x")
del nine[2000]
hears("the last one stopped", nine | {1400: 1.0})
page.hide()
hears("hidden", {})
# The browser takes its time.
js("late = 1300")
page.show()
hears("seen again", nine | {1400: 1.0})
js("late = 0")
js("hold(true)")
finger("Start", {"x": 20, "y": 20})
finger("End")
hears("held by the page, also with a touch", {})
page.hide()
page.show()
hears("seen and still held", {})
js("hold(false)")
hears("let go", nine | {1400: 1.0})
press("d")
hears("the clip is dropped", {1400: 1.0})

# What comes while a track is decoded.
js("slow = 400")
press("q")
hears("the last of two", {400: 0.5})
press("o")
press("s")
time.sleep(0.5)
hears("stopped while it was decoded", {})
press("o")
press("h")
time.sleep(0.5)
hears("held while it was decoded", {})
press("r")
hears("and then not", {300: 0.5})
press("m")
page.hide()
time.sleep(0.5)
hears("hidden while it was decoded", {})
page.show()
hears("and seen", {400: 0.5})
press("b")
hears("a file that is no sound", {})
waits("logged.length")
if "sounds/broken.wav" not in str(js("logged")):
    raise SystemExit(f"the console has {js('logged')}")
js("slow = 0")
press("f", done=False)
hears("clips of MP3 and OGG", {150: 0.5, 200: 0.5}, stays=False)
prints("f\n")

press("o")
hears("the music", {300: 0.5})
press("e", done=False)
hears("the program is over", {})
if (code := js("document.querySelector('#output').dataset.exit")) != "1":
    raise SystemExit(f"exit {code}")

# The browser says nothing to the first sign of the user. Then it hears the next
# one, or goes on by itself.
opens()
js("refuse()")
press("8")
js("refused = false")
press("9")
hears("only the clip of the second sign", {200: 0.5, 2000: 0.1})
press("v")
hears("and it goes on after a third", {200: 1.0, 2000: 0.1})
opens()
js("refuse()")
press("8")
time.sleep(1.5)
made("9")
js("goOn()")
hears("no clip of a sign that was refused, nor after it", {200: 0.5}, never=2000)
page.close()
