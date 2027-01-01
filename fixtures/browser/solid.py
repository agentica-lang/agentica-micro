"""solid.py URL CHROME...: opens the page of `solid.agcb`, asks it for frames with
meshes, and looks at them (`solid.pixels`): also in a page that has other sides,
is hidden or held, or has lost its GPU. With `?gpu=webgpu` in the URL, WebGPU
draws it, and then the picture of `scene.agcb` beside it."""

import os
import sys
import time
from collections.abc import Callable
from pathlib import Path

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from devtools import Page  # noqa: E402

url, *chrome = sys.argv[1:]
WEBGPU = url.endswith("?gpu=webgpu")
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
"""
COUNT += """
globalThis.errors = [];
globalThis.devices = 0;
globalThis.asked = 0;
const { requestAdapter } = GPU.prototype;
GPU.prototype.requestAdapter = function (...how) {
  asked++;
  return requestAdapter.apply(this, how);
};
// The page gives WebGPU up when devices are lost one soon after another.
globalThis.later = 0;
const { now } = performance;
performance.now = () => now.call(performance) + later;
const { requestDevice } = GPUAdapter.prototype;
GPUAdapter.prototype.requestDevice = async function (...how) {
  await globalThis.gate;
  const made = await requestDevice.apply(this, how);
  made.addEventListener("uncapturederror", ({ error }) => errors.push(error.message));
  globalThis.device = made;
  devices++;
  return made;
};
globalThis.refused = 0;
const { getContext } = HTMLCanvasElement.prototype;
HTMLCanvasElement.prototype.getContext = function (...how) {
  const made = getContext.apply(this, how);
  refused += how[0] === "webgl2" && !made;
  return made;
};
const { createBuffer } = GPUDevice.prototype;
GPUDevice.prototype.createBuffer = function (how) {
  const made = createBuffer.call(this, how);
  buffers.add(made);
  most = Math.max(most, buffers.size);
  return made;
};
const { destroy } = GPUBuffer.prototype;
GPUBuffer.prototype.destroy = function () {
  buffers.delete(this);
  destroy.call(this);
};
""" if WEBGPU else """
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
ERROR = "device.queue.onSubmittedWorkDone().then(() => errors.join())" if WEBGPU else f"{GPU}.getError()"

page = Page(chrome)
js, screen, waits = page.js, page.screen, page.waits


def shows(what: str, *wanted: str) -> None:
    page.shows(what, "".join(wanted))
    if error := js(ERROR) or js("document.querySelector('#output').dataset.exit"):
        raise SystemExit(f"{what}: the error {error}")
    print(f"{what}: as it should be")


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


def destroys() -> None:
    js("device.destroy(), 0")


def crashes() -> None:
    page.ask("Browser.crashGpuProcess")


def loses_gpu(meanwhile: Callable[[], None], lose: Callable[[], None] = destroys) -> None:
    """Another one comes after `meanwhile`, and two refreshes with WebGL2."""
    if WEBGPU:
        js("""globalThis.gate = new Promise((open) => { globalThis.open = open; });
          later += 6000;
          globalThis.gone = device.lost.then(() => { buffers.clear(); return devices; });
          0""")
        lose()
        before = js("gone")
        meanwhile()
        js("open()")
        waits("another device", f"devices > {before}")
        return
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
    while len(page.unlike(WIDE)) < len(WIDE.splitlines()):
        if time.monotonic() > end:
            raise SystemExit("the picture is there with no GPU")


def widens(width: int, picture: str) -> None:
    """Chrome keeps the last picture of a lost WebGPU and stretches it, so only
    another GPU gives this one in a page of other sides."""
    screen(width, 300)
    waits("other sides", f"document.querySelector('#view').width === {width}")
    js("new Promise((go) => requestAnimationFrame(() => requestAnimationFrame(go)))")
    if not page.unlike(picture):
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
if WEBGPU:
    before, asked = js("devices"), js("asked")
    page.hide()
    js("later += 6000, device.destroy(), buffers.clear(), new Promise((go) => setTimeout(go, 100))")
    if js("asked") != asked:
        raise SystemExit("a hidden page asked for another GPU")
    js("globalThis.gate = new Promise((open) => { globalThis.open = open; }), 0")
    page.show()
    widens(500, SKY + WHITE)
    js("open()")
    waits("another device", f"devices > {before}")
    shows("lost while it was hidden", SKY, WHITE)
    screen(400, 300)
asks("m")
shows("meshes again", MESHES, HALF)

js("hold(true)")
screen(800, 300)
shows("held, in a wider page", WIDE)
if WEBGPU:
    loses_gpu(lambda: widens(400, MESHES + HALF))
    shows("held, with another GPU", MESHES, HALF)
else:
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
seen = "192 0 0 255" if WEBGPU else js(f"""(() => {{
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

if WEBGPU:
    screen(300, 200)
    page.ask("Page.navigate", page.session, url=url.replace("/solid/", "/scene/"))
    waits("the end", "document.querySelector('#output')?.dataset.exit === '1'")
    js("document.querySelector('#output').style.opacity = 0, 0")
    shapes = (here / "scene.pixels").read_text()
    screen(400, 300)
    for what in ["the shapes, in a larger page", "the shapes, with another GPU"]:
        if what.endswith("GPU"):
            loses_gpu(lambda: widens(500, shapes))
        page.shows(what, shapes)
        error = js(ERROR) or js("document.querySelector('#output').dataset.exit")
        if error != "1":
            raise SystemExit(f"{what}: the error {error}")
        print(f"{what}: as it should be")

    # The GPU process of Chrome crashes. After the second time it gives the page no
    # GPU for two minutes, and the program goes on.
    screen(400, 300)
    page.ask("Page.navigate", page.session, url=url)
    waits("the start", "document.querySelector('#output')?.textContent.includes('asked')")
    js("document.querySelector('#output').style.opacity = 0, 0")
    shows("before a crash", SKY, WHITE)
    loses_gpu(lambda: widens(500, SKY + WHITE), crashes)
    shows("after a crash", SKY, WHITE)
    for _ in range(2):
        crashes()
        js("device.lost.then(() => 0)")
    waits("no GPU of any kind", "refused > 1")
    asks("m")
    asks("f")
    if error := js("document.querySelector('#output').dataset.exit"):
        raise SystemExit(f"after three crashes: the error {error}")
    print("after three crashes: the program goes on")
page.close()
