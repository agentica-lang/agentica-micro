// Loads `program.agcb` and runs it in slices, so the page stays alive.
// `src/page.rs` has the other side of these calls.
import { webgl } from "./webgl.js";

// `?slice=0` gives control back to the page after each turn.
const SLICE_MS = Number(new URLSearchParams(location.search).get("slice") ?? 8);
// A longer timer goes off at once.
const LONGEST_MS = 2 ** 31 - 1;
// The page keeps so many of the last characters, and less than twice as many.
const KEPT = 2 ** 20;

const view = document.getElementById("view");
const output = document.getElementById("output");
const notice = document.getElementById("cut");
// One for each stream, as a character may come in two writes.
const readers = { 1: new TextDecoder(), 2: new TextDecoder() };
let written = "";
let kept = 0;
let micro;
let gpu;

function cut() {
  written = written.slice(-KEPT);
  notice.hidden = false;
}

function show() {
  if (!written) return;
  if (written.length > KEPT) cut();
  output.append(written);
  kept += written.length;
  written = "";
  while (kept - output.firstChild.length >= KEPT) {
    kept -= output.firstChild.length;
    output.firstChild.remove();
    notice.hidden = false;
  }
  output.scrollTop = output.scrollHeight;
}

const page = {
  now: () => performance.now(),
  wall: () => Date.now(),
  write(stream, text, length) {
    const bytes = new Uint8Array(micro.memory.buffer, text, length);
    written += readers[stream].decode(bytes, { stream: true });
    if (written.length > 2 * KEPT) cut();
  },
  warn(text, length) {
    const bytes = new Uint8Array(micro.memory.buffer, text, length);
    console.warn(new TextDecoder().decode(bytes));
  },
  keep(texture, width, height, pixels) {
    const bytes = new Uint8Array(micro.memory.buffer, pixels, 4 * width * height);
    gpu.keep(texture, width, height, bytes);
  },
  forget: (texture) => gpu.forget(texture),
  draw(red, green, blue, quads, quadCount, runs, runCount) {
    const { draw, QUAD_BYTES, RUN_WORDS } = gpu;
    const bytes = new Uint8Array(micro.memory.buffer, quads, QUAD_BYTES * quadCount);
    const words = new Uint32Array(micro.memory.buffer, runs, RUN_WORDS * runCount);
    draw(red, green, blue, bytes, words);
  },
};

// The canvas has the pixels that the screen has for it: `exact`, where the
// browser tells them. An emulated screen tells those of the real one.
let exact;

function measure() {
  const density = devicePixelRatio;
  const box = view.getBoundingClientRect();
  const pixels = (told, side) =>
    Math.abs(told - side * density) < 1 ? told : Math.round(side * density);
  view.width = pixels(exact?.inlineSize, box.width);
  view.height = pixels(exact?.blockSize, box.height);
  return [view.width / density, view.height / density, density];
}

// Gives the first sides, to start with, and tells the program each change after
// them. New sides leave the canvas black, so it is painted at once. The program
// goes on at the next refresh: what it prints may change the sides again, which
// is an error in here.
function watch() {
  return new Promise((first) => {
    const changed = ([entry]) => {
      exact = entry.devicePixelContentBoxSize?.[0];
      const sides = measure();
      first(sides);
      micro.resize(...sides);
      if (gpu) micro.paint();
      ask();
    };
    // A zoom changes the one, and another screen may change only the other.
    new ResizeObserver(changed).observe(view);
    try {
      new ResizeObserver(changed).observe(view, { box: "device-pixel-content-box" });
    } catch {
      // This browser has no such box.
    }
  });
}

async function get(name) {
  const answer = await fetch(name, { cache: "no-cache" });
  if (!answer.ok) throw new Error(`${name}: ${answer.status} ${answer.statusText}`);
  return answer;
}

async function load() {
  const module = await WebAssembly.instantiateStreaming(get("micro.wasm"), { page });
  micro = module.instance.exports;
  const program = new Uint8Array(await (await get("program.agcb")).arrayBuffer());
  const room = micro.room(program.length);
  new Uint8Array(micro.memory.buffer, room, program.length).set(program);
  // The refresh that `watch` asks for takes the first step.
  micro.start(...(await watch()));
}

// Timers in a row wait 4 ms or more, and messages do not.
const soon = new MessageChannel();
soon.port1.onmessage = () => {
  posted = false;
  step();
};
let posted = false;
let timer;
let refreshing;

function ask() {
  refreshing ??= requestAnimationFrame(refresh);
}

function step() {
  if ("exit" in output.dataset) return;
  clearTimeout(timer);
  const wait = micro.turn(SLICE_MS);
  show();
  if (micro.frame_waits()) ask();
  if (wait < 0) {
    output.dataset.exit = micro.exit_code();
  } else if (wait === 0) {
    if (!posted) soon.port2.postMessage(null);
    posted = true;
  } else {
    timer = setTimeout(step, Math.min(Math.ceil(wait), LONGEST_MS));
  }
}

// The frame that is painted lets the program go on. It is painted again when
// nothing is new, also once the program is over.
function refresh() {
  refreshing = undefined;
  if (!gpu && micro.frame_waits()) {
    gpu = webgl(view);
    document.body.classList.add("drawn");
  }
  micro.paint();
  step();
}

// What the module wrote last says why it stopped.
function fail(error) {
  if (output.dataset.exit === "failed") return;
  written += `${error}\n`;
  show();
  output.dataset.exit = "failed";
}

addEventListener("error", (event) => fail(event.message));
load().catch(fail);
