"""still.py URL EARLY CHROME...: opens the page of `still.agcb`, whose VMs all write
letters, and at EARLY that of `early.agcb`, hides the page and holds it (`hold-page.html`), and looks that no VM
writes meanwhile and that all go on after it."""

import os
import sys
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from devtools import Page  # noqa: E402

url, early, *chrome = sys.argv[1:]
page = Page(chrome)
js = page.js
# One for each kind of work of the children, and of the first VM.
ALL = "bsrfF"
# The clock of a child and that of the first VM, after a long stop.
LATE = "tT"


def shown() -> str:
    return str(js("document.querySelector('#output')?.textContent ?? ''"))


def still(what: str) -> None:
    """A slice that was running ends, and after it nothing is written."""
    end = time.monotonic() + 15
    last = shown()
    since = time.monotonic()
    while time.monotonic() - since < 1.2:
        if time.monotonic() > end:
            raise SystemExit(f"{what}: a VM goes on, with {last[-40:]!r}")
        time.sleep(0.05)
        if (now := shown()) != last:
            last, since = now, time.monotonic()
    print(f"{what}: still")


def writes(what: str, *wanted: str, since: int = 0) -> None:
    end = time.monotonic() + 20
    while missing := set(wanted) - set(shown()[since:].split("\n")):
        if time.monotonic() > end:
            raise SystemExit(f"{what}: no {missing} in {shown()[since:][-400:]!r}")
        time.sleep(0.02)
    print(f"{what}: {' '.join(wanted)}")


def goes_on(what: str, act: str | None, *wanted: str) -> None:
    before = len(shown())
    js(act) if act else page.show()
    writes(what, *wanted, since=before)


def finger(kind: str, *points: dict[str, int]) -> None:
    page.ask("Input.dispatchTouchEvent", page.session, type=f"touch{kind}", touchPoints=points)


def key(name: str) -> str:
    return f"dispatchEvent(new KeyboardEvent('keydown', {{ key: '{name}' }})), 0;"


def exits(code: str) -> None:
    look = f"document.querySelector('#output').dataset.exit === '{code}' ? go() : setTimeout(look, 5, go)"
    js(f"new Promise(function look(go) {{ {look} }})")


def opens(address: str) -> None:
    page.ask("Page.navigate", page.session, url="about:blank")
    page.ask("Page.navigate", page.session, url=address)
    js("new Promise(function look(go) { globalThis.hold ? go() : setTimeout(look, 5, go) })")


opens(f"{url}#held")
still("held from the start")
if text := shown():
    raise SystemExit(f"it started while it was held: {text}")
goes_on("let go", "hold(false)", *ALL)

page.hide()
still("hidden")
goes_on("seen again", None, *ALL, *LATE)

# What the user does meanwhile is for the page.
finger("Start", {"x": 20, "y": 20})
writes("a finger", "D")
js("hold(true)")
finger("End")
finger("Start", {"x": 30, "y": 30})
js(key("q"))
still("held")
page.hide()
page.show()
still("seen and still held")
page.hide()
js("hold(false)")
still("let go and still hidden")
goes_on("seen", None, *ALL, *LATE, "U-1.0")
finger("End")
goes_on("a key", key("z"), "Kz")
if (lines := shown().split("\n")).count("D") != 1 or "Kq" in lines:
    raise SystemExit("the program heard what came while it was held")

for _ in range(5):
    page.hide()
    page.show()
js("""(async () => {
  for (let turn = 0; turn < 300; turn += 1) {
    hold(turn % 2 === 0);
    if (turn % 3 === 0) await new Promise((go) => setTimeout(go));
  }
  hold(true);
})()""")
still("held after many times")
goes_on("let go after many times", "hold(false)", *ALL)

# The page holds as soon as the program has started one more.
js("""globalThis.Worker = class extends Worker {
  constructor(...what) {
    super(...what);
    queueMicrotask(() => hold(true));
  }
}, 0""")
js(key("c"))
still("held while a VM starts")
goes_on("it fails", "hold(false)", *ALL, "C link.crashed")

js(f"{key('e')} hold(true)")
still("held before its end")
if "the end" in shown():
    raise SystemExit("it ended while it was held")
js("hold(false)")
exits("5")
if "in place of" in (text := shown()):
    raise SystemExit(f"a message is lost: {text[-400:]}")

opens(url)
writes("another run", *ALL)
js("hold(true)")
js("dispatchEvent(new ErrorEvent('error', { message: 'broken' })), 0")
exits("failed")

# It draws nothing: it goes on in a hidden page, until its first frame.
opens(early)
writes("it draws nothing", "c", "F")
page.hide()
goes_on("and is hidden", "0", "c", "F")
js("hold(true)")
still("hidden and held")
goes_on("hidden and let go", "hold(false)", "c", "F")
js("Object.defineProperty(navigator, 'languages', { value: ['xx'] }), 0")
still("its first frame, hidden")
goes_on("its first frame, seen", None, "c", "F")
page.close()
