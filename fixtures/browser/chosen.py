"""chosen.py URL CHROME...: opens the page of `solid.agcb` where the browser has a
WebGPU of each kind, and looks at what draws and at which files came for it."""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from devtools import Page  # noqa: E402

url, *chrome = sys.argv[1:]
PICTURE = "210 237 ffffff the shape\n5 5 203040 no shape\n"
ASKS = "GPU.prototype.requestAdapter = async function"
NEVER = "new Promise(() => {})"
# The only adapter here is one of software.
FAST = """
Object.defineProperty(GPUAdapterInfo.prototype, "isFallbackAdapter", { value: false });
const given = GPUAdapter.prototype.requestDevice;
GPUAdapter.prototype.requestDevice = async function (...how) {
  globalThis.first ??= document.querySelector("#view");
  return (globalThis.device = await given.apply(this, how));
};
"""
LATE = """
const asked = GPUAdapter.prototype.requestDevice;
GPUAdapter.prototype.requestDevice = async function (...how) {
  await new Promise((go) => { globalThis.answer = go; });
  return asked.apply(this, how);
};
"""
BOTH = ["webgl", "webgpu"]
DEAD = """
const alive = GPUAdapter.prototype.requestDevice;
GPUAdapter.prototype.requestDevice = async function (...how) {
  const made = await alive.apply(this, how);
  made.destroy();
  return made;
};
"""
# Of a driver that does not bear what the page draws.
WEAK = """
const { submit } = GPUQueue.prototype;
GPUQueue.prototype.submit = function (work) {
  submit.call(this, work);
  device.destroy();
};
"""
CASES = [
    ("a GPU", "", FAST, "webgpu", ["webgpu"]),
    ("one of software", "", "", "webgl", BOTH),
    ("WebGL2 is asked for", "?gpu=webgl", FAST, "webgl", ["webgl"]),
    ("no WebGPU", "", "delete Navigator.prototype.gpu;", "webgl", ["webgl"]),
    ("no adapter", "", f"{ASKS} () {{ return null; }};", "webgl", BOTH),
    ("no device", "", FAST + """GPUAdapter.prototype.requestDevice = async () => {
        throw new TypeError("no such limit");
      };""", "webgl", BOTH),
    ("no pipeline", "", FAST + """GPUDevice.prototype.createRenderPipelineAsync = async () => {
        throw new Error("not for this GPU");
      };""", "webgl", BOTH),
    ("a device that is lost when it comes", "", FAST + DEAD, "webgl", BOTH),
    ("a device that is lost at each frame", "", FAST + WEAK, "webgl", BOTH),
    ("no answer", "", f"{ASKS} () {{ return {NEVER}; }};", "webgl", BOTH),
    ("a late answer", "", FAST + LATE, "webgl", BOTH),
]

page = Page(chrome)
js = page.js
page.screen(400, 300)
page.ask("Page.enable", page.session)


def touch(kind: str, *points: dict[str, int]) -> None:
    page.ask("Input.dispatchTouchEvent", page.session, type=f"touch{kind}", touchPoints=points)


def opens(query: str, script: str) -> None:
    added = page.ask("Page.addScriptToEvaluateOnNewDocument", page.session, source=script)
    page.ask("Page.navigate", page.session, url="about:blank")
    page.ask("Page.navigate", page.session, url=url + query)
    page.waits("the start", "document.querySelector('#output')?.textContent.length")
    js("document.querySelector('#output').style.opacity = 0, 0")
    page.ask("Page.removeScriptToEvaluateOnNewDocument", page.session, **added)


def draws(what: str, wanted: str, files: list[str]) -> None:
    page.shows(what, PICTURE)
    # A canvas with one kind of context gives no other.
    kind = js("document.querySelector('#view').getContext('webgpu') ? 'webgpu' : 'webgl'")
    came = js("""performance.getEntriesByType("resource")
      .map(({ name }) => name.match(/(webgl|webgpu)\\.js$/)?.[1]).filter(Boolean).sort()""")
    if [kind, came] != [wanted, files]:
        raise SystemExit(f"{what}: {kind} draws, with {came}")
    print(f"{what}: {kind}")


def gives_back(what: str) -> None:
    js("device.lost.then(() => { globalThis.back = true; }), 0")
    page.waits(f"{what} is given back", "globalThis.back")


for what, query, script, wanted, files in CASES:
    opens(query, script)
    if what == "a device that is lost at each frame":
        page.waits("another canvas", "globalThis.first && !first.isConnected")
    draws(what, wanted, files)
    if what == "no pipeline":
        gives_back("the device with no pipeline")
    if what == "a device that is lost when it comes" and not js("first.isConnected"):
        raise SystemExit(f"{what}: it had the canvas")

# The device that came too late is given back.
js("answer(), 0")
page.waits("the late device", "Boolean(globalThis.device)")
gives_back("the late device")

# The GPU is lost and there is no other one: a new canvas comes, which hears each
# touch and key once. The finger on the last one is up.
url = url.replace("/solid/", "/input/")
opens("", FAST)
page.shows("before it is lost", "5 5 203040 the sky\n")
touch("Start", {"x": 10, "y": 20})
page.waits("a finger", "document.querySelector('#output').textContent.includes('Down')")
js(f"globalThis.old = document.querySelector('#view'); {ASKS} () {{ return null; }}; device.destroy(), 0")
page.waits("another canvas", "!old.isConnected")
page.shows("lost for good", "5 5 203040 the sky\n")
if js("!document.querySelector('#view').getContext('webgl2') || document.querySelectorAll('canvas').length > 1"):
    raise SystemExit("WebGL2 does not draw")
touch("End")
touch("Start", {"x": 30, "y": 40})
touch("End")
page.waits("the finger is up", "document.querySelector('#output').textContent.includes('Up 0 30')")
page.screen(500, 300)
page.shows("in a wider page", "5 5 203040 the sky\n495 295 203040 and its other end\n")
for _ in range(2):
    js("dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' })), 0")
page.waits("the end", "document.querySelector('#output').dataset.exit === '0'")
said = str(js("document.querySelector('#output').textContent")).split("\n")
wanted = ["size 400.0 300.0", "Down 0 10.0 20.0", "Up 0 -1.0 -1.0", "Down 0 30.0 40.0",
          "Up 0 30.0 40.0", "Resize 500.0 300.0", "Back", "Back", ""]
if said != wanted:
    raise SystemExit(f"after another canvas: {said}")
print("lost for good: webgl")
page.close()
