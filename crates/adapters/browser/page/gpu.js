// Chooses what draws: WebGPU where the browser has it, and WebGL2 where not.
// Both give the same object, whose calls are those of `Gpu` in `src/painter.rs`.

// `?gpu=webgl` or `?gpu=webgpu`, which takes one of software too.
const wanted = new URLSearchParams(location.search).get("gpu");

const seen = () =>
  new Promise((go) => {
    if (document.hidden) document.addEventListener("visibilitychange", go, { once: true });
    else go();
  });

async function webgl2(view, renew) {
  const { webgl } = await import("./webgl.js");
  // A phone takes the GPU from a page that is not seen, and gives another one.
  view.addEventListener("webglcontextlost", (event) => event.preventDefault());
  view.addEventListener("webglcontextrestored", () => renew(webgl(view)));
  renew(webgl(view));
}

// Gives `renew` what draws from now on: the first one, and each one after the
// GPU was lost. A canvas that had WebGPU never has WebGL2, so `replace` gives
// another one then.
export async function choose(view, renew, replace) {
  if (wanted === "webgl" || !navigator.gpu) return webgl2(view, renew);
  let canvas = () => view;
  for (;;) {
    let made;
    try {
      const { webgpu } = await import("./webgpu.js");
      made = await webgpu(view, wanted === "webgpu");
    } catch (error) {
      console.warn(`WebGL2 draws, as WebGPU does not: ${error.message}`);
      return webgl2(canvas(), renew);
    }
    renew(made);
    canvas = replace;
    await made.lost;
    // A hidden page may get none.
    await seen();
  }
}
