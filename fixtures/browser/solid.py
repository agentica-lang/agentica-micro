"""solid.py URL CHROME...: opens the page of `solid.agcb`, asks it for frames with
meshes, and looks at them (`solid.pixels`): also in a page that has other sides,
is hidden or held, or has lost its GPU."""

import base64
import os
import sys
import time
from collections.abc import Callable
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from devtools import Page  # noqa: E402
from pixels import wrong  # noqa: E402

url, *chrome = sys.argv[1:]
here = Path(__file__).parent
MESHES = (here / "solid.pixels").read_text()
SKY = "".join(f"{x} {y} 203040 no mesh\n" for x, y, *_ in map(str.split, MESHES.splitlines()))
HALF = "210 237 606060 the clear shape on the cube\n240 270 101820 and past it\n"
HALF += "225 250 00ff00 the shape on the clear one\n"
ALONE = "210 237 101820 the clear shape alone\n"
WHITE = "210 237 ffffff the shape alone\n"
# In a page with 400 pixels more across.
WIDE = "".join(f"{int(x) + 200} {rest}\n" for x, rest in
               (line.split(" ", 1) for line in MESHES.splitlines()))

# The buffers of the GPU that live, and the most of them at a time.
COUNT = """
globalThis.buffers = new Set();
globalThis.most = 0;
const gl = WebGL2RenderingContext.prototype;
const { createBuffer, deleteBuffer } = gl;
gl.createBuffer = function () {
  const made = createBuffer.call(this);
  buffers.add(made);
  most = Math.max(most, buffers.size);
  return made;
};
gl.deleteBuffer = function (gone) {
  buffers.delete(gone);
  deleteBuffer.call(this, gone);
};
"""
GPU = "document.querySelector('#view').getContext('webgl2')"

page = Page(chrome)
js = page.js


def screen(width: int, height: int, density: int = 1) -> None:
    page.ask("Emulation.setDeviceMetricsOverride", page.session,
             width=width, height=height, deviceScaleFactor=density, mobile=False)


def unlike(wanted: str) -> list[str]:
    picture = page.ask("Page.captureScreenshot", page.session)["data"]
    return wrong(base64.b64decode(picture), wanted)


def shows(what: str, *wanted: str) -> None:
    """Takes the picture again until it is right, as a frame may still come."""
    end = time.monotonic() + 15
    while bad := unlike("".join(wanted)):
        if time.monotonic() > end:
            raise SystemExit("\n".join([f"{what}:", *bad]))
        time.sleep(0.05)
    if error := js(f"{GPU}.getError() || document.querySelector('#output').dataset.exit"):
        raise SystemExit(f"{what}: the error {error}")
    print(f"{what}: as it should be")


def waits(what: str, test: str) -> None:
    end = time.monotonic() + 60
    while not js(test):
        if time.monotonic() > end:
            raise SystemExit(f"{what}: not in {js('document.body.innerText')!r}")
        time.sleep(0.02)


def asks(letter: str, *lines: str) -> None:
    """The program does what this letter is for, and prints these lines."""
    js("document.querySelector('#output').textContent = '', 0")
    js(f"dispatchEvent(new KeyboardEvent('keydown', {{ key: '{letter}' }})), 0")
    text = "document.querySelector('#output').textContent"
    waits(letter, f"{text}.includes('done {letter}')")
    said = str(js(text))
    for line in lines:
        if line not in said:
            raise SystemExit(f"{letter}: no {line!r} in {said!r}")


def loses_gpu(meanwhile: Callable[[], None]) -> None:
    """Another one comes after `meanwhile` and two refreshes."""
    js(f"globalThis.lose = {GPU}.getExtension('WEBGL_lose_context'), 0")
    for call, event in [("loseContext", "lost"), ("restoreContext", "restored")]:
        js(f"""new Promise((go) => {{
          const view = document.querySelector('#view');
          view.addEventListener('webglcontext{event}', () => setTimeout(go), {{ once: true }});
          buffers.clear();
          lose.{call}();
        }})""")
        if event == "lost":
            meanwhile()
            js("new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)))")


def picture_is_gone() -> None:
    end = time.monotonic() + 15
    while len(unlike(WIDE)) < len(WIDE.splitlines()):
        if time.monotonic() > end:
            raise SystemExit("the picture is there with no GPU")


screen(400, 300)
page.ask("Page.enable", page.session)
page.ask("Page.addScriptToEvaluateOnNewDocument", page.session, source=COUNT)
page.ask("Page.navigate", page.session, url=url)
waits("the start", "document.querySelector('#output')?.textContent.includes('asked false true true')")
# The output is over the picture.
js("document.querySelector('#output').style.opacity = 0, 0")

if "off false, parts task crashed: RUNTIME-HOST" not in str(js("document.body.innerText")):
    raise SystemExit("a mesh before it was asked for")

shows("no mesh yet", SKY, WHITE)
loses_gpu(lambda: asks("m"))
shows("the first meshes came with no GPU", MESHES, HALF)
page.hide()
page.show()
asks("f")
shows("hidden, seen, and a frame with no mesh", SKY, WHITE)
asks("m")
shows("meshes again", MESHES, HALF)

js("hold(true)")
screen(800, 300)
shows("held, in a wider page", WIDE)
loses_gpu(picture_is_gone)
shows("held, with another GPU", WIDE)
js("hold(false)")
screen(400, 300)
shows("let go", MESHES, HALF)

before = js("buffers.size")
js("most = 0, 0")
asks("n")
asks("m")
shows("after 300 meshes", MESHES, HALF)
after, most = js("buffers.size"), js("most")
if after != before or most > before + 8:
    raise SystemExit(f"{before} buffers of the GPU, then {most} and {after}")
print(f"buffers of the GPU: {before}, {most} at most, {after} after them")

asks("o", "off false false")
asks("m")
shows("meshes that are off", SKY, ALONE)
asks("i", "on true true")
asks("m")
shows("on again", MESHES, HALF)
refused = "task crashed: RUNTIME-HOST"
asks("l", "meshes 253 fit", f"meshes {refused}", "parts 4096 fit", f"parts {refused}")

# Painted twice before it is shown, by an event that makes the page paint. The
# small cube that hides the large one, from the bottom:
asks("m")
seen = js(f"""(() => {{
  const again = () => document.querySelector("#view").dispatchEvent(new Event("webglcontextrestored"));
  again();
  again();
  const pixel = new Uint8Array(4);
  const gl = {GPU};
  gl.readPixels(40, 149, 1, 1, gl.RGBA, gl.UNSIGNED_BYTE, pixel);
  return [...pixel].join(" ");
}})()""")
if seen != "192 0 0 255":
    raise SystemExit(f"painted twice: {seen}")

# The same program and the same pixels as where Vulkan draws them.
js("dispatchEvent(new KeyboardEvent('keydown', { key: 's' })), 0")
for side, *sides in [("", 402, 874), ("-side", 874, 402)]:
    screen(*sides, 3)
    shows(f"scene{side} as with Vulkan", (here / f"../ios/scene{side}.pixels").read_text())
page.close()
