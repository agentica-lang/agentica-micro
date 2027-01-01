"""input.py URL CHROME...: opens the page of `input.agcb` and gives it input
through the browser. Each step has the lines that the program prints for it."""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from devtools import Page  # noqa: E402

url, *chrome = sys.argv[1:]
page = Page(chrome)
ask, js, session = page.ask, page.js, page.session


def touch(kind: str, *points: tuple[int, int, int]) -> None:
    fingers = [{"id": id, "x": x, "y": y} for id, x, y in points]
    ask("Input.dispatchTouchEvent", session, type=f"touch{kind}", touchPoints=fingers)


def mouse(
    kind: str, x: int, y: int, button: str = "left", held: int = 0, **more: object
) -> None:
    """`held` are the buttons that are down after it: 1 the left, 2 the right."""
    ask("Input.dispatchMouseEvent", session, type=f"mouse{kind}", x=x, y=y,
        button=button, buttons=held, clickCount=1, **more)


def pen(kind: str, x: int, button: str, held: int, force: float) -> None:
    mouse(kind, x, 60, button, held, pointerType="pen", force=force)


def key(name: str, text: str = "", **more: object) -> None:
    ask("Input.dispatchKeyEvent", session, type="keyDown", key=name, text=text, **more)
    ask("Input.dispatchKeyEvent", session, type="keyUp", key=name)


def screen(width: int, height: int, density: int) -> None:
    ask("Emulation.setDeviceMetricsOverride", session,
        width=width, height=height, deviceScaleFactor=density, mobile=True)


def mac() -> None:
    ask("Emulation.setUserAgentOverride", session, userAgent="check", platform="MacIntel")


def event(name: str) -> None:
    """A key made in the page: for one that types two characters, and for a page
    that is hidden, which DevTools cannot press."""
    js(f"dispatchEvent(new KeyboardEvent('keydown', {{ key: '{name}' }})), 0")


def behind() -> None:
    """The input that comes while the page is hidden waits until it is seen."""
    shown = "document.querySelector('#output').textContent"
    page.hide()
    before = js(shown)
    event("b")
    js("new Promise((go) => setTimeout(go, 100))")
    if js(shown) != before:
        raise SystemExit("the program went on in a hidden page")
    page.show()


def paste() -> None:
    js("navigator.clipboard.writeText('one\\ntwo')")
    key("v", modifiers=2, commands=["paste"])


def start() -> None:
    ask("Browser.grantPermissions", permissions=["clipboardReadWrite", "clipboardSanitizedWrite"])
    screen(300, 200, 2)
    ask("Page.navigate", session, url=url)


STEPS = [
    (start, "size 300.0 200.0"),
    # Two fingers: the first one is lifted, and its number is of the next one.
    (lambda: touch("Start", (5, 10, 20)), "Down 0 10.0 20.0"),
    (lambda: touch("Start", (5, 10, 20), (6, 100, 50)), "Down 1 100.0 50.0"),
    (lambda: touch("End", (5, 10, 20)), "Up 0 10.0 20.0"),
    (lambda: touch("Move", (6, 110, 150)), "Move 1 110.0 150.0"),
    (lambda: touch("Start", (6, 110, 150), (7, 30, 40)), "Down 0 30.0 40.0"),
    # The system takes them.
    (lambda: touch("Cancel"), "Up 1 -1.0 -1.0\nUp 0 -1.0 -1.0"),
    # A long drag does not scroll, also from over the output, and leaves the canvas.
    (lambda: touch("Start", (8, 150, 190)), "Down 0 150.0 190.0"),
    (lambda: touch("Move", (8, 150, 20)), "Move 0 150.0 20.0"),
    (lambda: touch("Move", (8, 150, -30)), "Move 0 150.0 -30.0"),
    # The screen is turned under the finger, and has other pixels.
    (lambda: screen(200, 300, 3), "Resize 200.0 300.0"),
    (lambda: touch("Move", (8, 150, 250)), "Move 0 150.0 250.0"),
    (lambda: touch("End"), "Up 0 150.0 250.0"),
    # A mouse is a finger while its first button is down.
    (lambda: mouse("Moved", 40, 40, "none"), ""),
    (lambda: mouse("Pressed", 40, 40, "right", 2), ""),
    (lambda: mouse("Released", 40, 40, "right"), ""),
    (lambda: mouse("Pressed", 50, 60, held=1), "Down 0 50.0 60.0"),
    (lambda: mouse("Moved", 250, 60, held=1), "Move 0 250.0 60.0"),
    (lambda: mouse("Released", 250, 60), "Up 0 250.0 60.0"),
    # The same with the right one down, and with the right one down meanwhile.
    (lambda: mouse("Pressed", 40, 40, "right", 2), ""),
    (lambda: mouse("Pressed", 50, 60, held=3), "Down 0 50.0 60.0"),
    (lambda: mouse("Moved", 250, 60, held=3), "Move 0 250.0 60.0"),
    (lambda: mouse("Released", 250, 60, held=2), "Up 0 250.0 60.0"),
    (lambda: mouse("Released", 250, 60, "right"), ""),
    (lambda: mouse("Pressed", 50, 60, held=1), "Down 0 50.0 60.0"),
    (lambda: mouse("Pressed", 50, 60, "right", 3), "Move 0 50.0 60.0"),
    (lambda: mouse("Released", 50, 60, held=2), "Up 0 50.0 60.0"),
    (lambda: mouse("Released", 50, 60, "right"), ""),
    # A pen is a finger while it touches, also with its button down.
    (lambda: pen("Pressed", 50, "right", 2, 0.5), "Down 0 50.0 60.0"),
    (lambda: pen("Moved", 80, "right", 2, 0.5), "Move 0 80.0 60.0"),
    (lambda: pen("Released", 80, "right", 0, 0), "Up 0 80.0 60.0"),
    (lambda: pen("Pressed", 50, "right", 2, 0), ""),
    (lambda: pen("Moved", 80, "right", 2, 0), ""),
    (lambda: pen("Pressed", 80, "left", 3, 0.5), "Down 0 80.0 60.0"),
    (lambda: pen("Released", 80, "left", 2, 0), "Up 0 80.0 60.0"),
    (lambda: pen("Released", 80, "right", 0, 0), ""),
    # Another tab comes in front.
    (lambda: touch("Start", (9, 20, 30)), "Down 0 20.0 30.0"),
    (behind, "Up 0 -1.0 -1.0\nText b"),
    (lambda: key("a", "a"), "Text a"),
    (lambda: key("a", modifiers=2), ""),
    (lambda: key("Shift"), ""),
    (lambda: key("é", "é"), "Text é"),
    (lambda: event("لا"), "Text لا"),
    (lambda: key("2", modifiers=1), ""),
    (mac, ""),
    (lambda: key("@", "@", modifiers=1), "Text @"),
    (paste, "Text one two"),
    (lambda: key("Backspace"), "Backspace"),
    (lambda: key("Enter", "\r"), "Enter"),
    # A key that is held is one Back.
    (lambda: key("Escape"), "Back"),
    (lambda: key("Escape", autoRepeat=True), ""),
    (lambda: key("Escape"), "Back"),
]

# The text once it is as long as `want`, or what there is after 20 seconds.
READ = """new Promise(function look(go, _, end = Date.now() + 20000) {
  const text = document.querySelector("#output")?.textContent ?? "";
  if (text.length >= WANT || Date.now() > end) go(text);
  else setTimeout(look, 5, go, _, end);
})"""

want = ""
for number, (act, lines) in enumerate(STEPS):
    act()
    want += lines and f"{lines}\n"
    text = js(READ.replace("WANT", str(len(want))))
    if text != want:
        raise SystemExit(f"step {number}: wanted\n{want}and got\n{text}")
end = js("[document.querySelector('#output').dataset.exit, scrollY, visualViewport.scale].join()")
if end != "0,0,1":
    raise SystemExit(f"exit, scroll and zoom: {end}")
page.close()
