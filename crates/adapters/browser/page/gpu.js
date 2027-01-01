// Chooses what draws: WebGPU where the browser has it, and WebGL2 where not.
// Both give the same object, whose calls are those of `Gpu` in `src/painter.rs`.

// `?gpu=webgl` or `?gpu=webgpu`, which takes one of software too.
const wanted = new URLSearchParams(location.search).get("gpu");
// WebGPU is given up after so many failures in a row. A device that is lost
// before it is so old is one.
const TRIES = 4;
const YOUNG_MS = 5000;
const LONGEST_WAIT_MS = 30000;

// It grows with each failure. A hidden page may get no GPU.
async function rest(failures) {
  const time = failures > 1 ? Math.min(250 * 2 ** failures, LONGEST_WAIT_MS) : 0;
  await new Promise((go) => setTimeout(go, time));
  if (!document.hidden) return;
  await new Promise((go) => document.addEventListener("visibilitychange", go, { once: true }));
}

async function webgl2(view, renew, wait) {
  const { webgl } = await import("./webgl.js");
  let made = webgl(view);
  if (wait && !made) console.warn("no GPU: asking again");
  // After two crashes of its GPU, Chromium gives none for two minutes.
  for (let failures = 1; wait && !made; failures++) {
    await rest(failures);
    made = webgl(view);
  }
  if (!made) throw new Error("this browser has no WebGL2, which Canvas needs");
  // A phone takes the GPU from a page that is not seen, and gives another one.
  view.addEventListener("webglcontextlost", (event) => event.preventDefault());
  view.addEventListener("webglcontextrestored", () => renew(webgl(view)));
  renew(made);
}

// Gives `renew` what draws from now on: the first one, and each one after the
// GPU was lost. A canvas that had WebGPU never has WebGL2, so `replace` gives
// another one then.
export async function choose(view, renew, replace) {
  if (wanted === "webgl" || !navigator.gpu) return webgl2(view, renew, false);
  let had = false;
  for (let failures = 0; failures < TRIES; ) {
    await rest(failures);
    let made;
    try {
      const { webgpu } = await import("./webgpu.js");
      made = await webgpu(view, wanted === "webgpu");
    } catch (error) {
      console.warn(`no WebGPU: ${error.message}`);
      if (!had) break;
      failures++;
      continue;
    }
    had = true;
    const since = performance.now();
    renew(made);
    const { reason, message } = await made.lost;
    console.warn(`the GPU is lost: ${reason}, ${message}`);
    // For later, when there may be no network.
    import("./webgl.js").catch(() => {});
    failures = performance.now() - since < YOUNG_MS ? failures + 1 : 1;
  }
  await webgl2(had ? replace() : view, renew, had);
  console.warn("WebGL2 draws");
}
