// Loads `program.agcb` and runs it in slices, so the page stays alive.
// `src/page.rs` has the other side of these calls.
import { choose } from "./gpu.js";
import { listenKeys, listenTouches } from "./input.js";
import { MESH_RUN_WORDS, QUAD_BYTES, RUN_WORDS, VIEW_FLOATS } from "./layout.js";
import { measureText, textPixels } from "./texts.js";
import { clipboardSet, language, openUrl, shareText, vibrate } from "./phone.js";
import { pictures } from "./pictures.js";
import { KEPT, slices } from "./slices.js";
import { sounds } from "./sound.js";
import { storage } from "./store.js";
import { workers } from "./workers.js";

// `?slice=0` gives control back to the page after each turn.
const SLICE_MS = Number(new URLSearchParams(location.search).get("slice") ?? 8);

let view = document.getElementById("view");
const output = document.getElementById("output");
const notice = document.getElementById("cut");
// One for each stream, as a character may come in two writes.
const readers = { 1: new TextDecoder(), 2: new TextDecoder() };
let written = "";
let kept = 0;
let micro;
let gpu;
let choosing = false;
let others;
let started = false;
let over = false;
// The page asked for it with `hold`.
let held = false;
// No VM of the program gets a turn.
let still = false;
let failed = false;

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

const bytes = (at, length) => new Uint8Array(micro.memory.buffer, at, length);
// A mark at the start of a text is of the program.
const text = (at, length) => new TextDecoder("utf-8", { ignoreBOM: true }).decode(bytes(at, length));
const { goOn, run } = slices(step);
const album = pictures(goOn);
const sound = sounds();

const page = {
  now: () => performance.now(),
  wall: () => Date.now(),
  write(stream, at, length) {
    written += readers[stream].decode(bytes(at, length), { stream: true });
    if (written.length > 2 * KEPT) cut();
  },
  warn: (at, length) => console.warn(text(at, length)),
  keep: (texture, width, height) => gpu.keep(texture, width, height),
  copy(texture, x, y, width, height, pixels) {
    gpu.copy(texture, x, y, width, height, bytes(pixels, 4 * width * height));
  },
  forget: (texture) => gpu.forget(texture),
  clear: (red, green, blue) => gpu.clear(red, green, blue),
  draw(quads, quadCount, runs, runCount) {
    const words = new Uint32Array(micro.memory.buffer, runs, RUN_WORDS * runCount);
    gpu.draw(bytes(quads, QUAD_BYTES * quadCount), words);
  },
  keep_mesh: (mesh, at, length, start) => gpu.scene().keep(mesh, bytes(at, length), start),
  forget_mesh: (mesh) => gpu.scene().forget(mesh),
  draw_meshes(view, parts, length, runs, runCount) {
    const { buffer } = micro.memory;
    const seen = new Float32Array(buffer, view, VIEW_FLOATS);
    const words = new Uint32Array(buffer, runs, MESH_RUN_WORDS * runCount);
    gpu.scene().draw(seen, bytes(parts, length), words);
  },
  measure_text(at, length, size, color, out) {
    const { sides, advance } = measureText(text(at, length), size, color);
    new Int32Array(micro.memory.buffer, out, 4).set(sides);
    return advance;
  },
  text_pixels: (out, count) => textPixels(bytes(out, 4 * count)),
  picture_ready: (at, length) => album.ready(text(at, length)),
  picture_forget: (at, length) => album.forget(text(at, length)),
  picture_bounds: (at, length) => album.bounds(text(at, length)),
  picture_pixels: (at, length, out, count) =>
    album.pixels(text(at, length), bytes(out, 4 * count)),
  store(number, op, name, nameLength, value, length, most) {
    const told = storage(op, bytes(name, nameLength).slice(), bytes(value, length).slice(), most);
    told.then((answer) => answered(number, answer)).catch(fail);
  },
  open_url: (at, length) => openUrl(text(at, length)),
  share_text: (at, length) => shareText(text(at, length)),
  clipboard_set: (at, length) => clipboardSet(text(at, length)),
  language(out, length) {
    const tag = new TextEncoder().encode(language());
    if (tag.length > length) return -1;
    bytes(out, tag.length).set(tag);
    return tag.length;
  },
  vibrate,
  load_clip: (number, at, length, ...limits) =>
    sounded(number, sound.load(text(at, length), ...limits)),
  play_music: (number, at, length, ...how) =>
    sounded(number, sound.playMusic(text(at, length), ...how)),
  play_clip: sound.play,
  stop_clip: sound.stop,
  unload_clip: sound.unload,
  music_volume: sound.musicVolume,
  pause_music: sound.pauseMusic,
  stop_music: sound.stopMusic,
  cores: () => navigator.hardwareConcurrency,
  argument: (at, length) => others.argument(bytes(at, length)),
  spawn: (peer, room) => others.spawn(peer, room),
  tell(peer, told, first, firstLength, rest, restLength) {
    others.tell(peer, told, bytes(first, firstLength), bytes(rest, restLength));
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

function put(what) {
  const room = micro.room(what.length);
  bytes(room, what.length).set(what);
}

async function load() {
  const { module, instance } = await WebAssembly.instantiateStreaming(get("micro.wasm"), { page });
  micro = instance.exports;
  const program = new Uint8Array(await (await get("program.agcb")).arrayBuffer());
  others = workers({ module, program, slice: SLICE_MS }, {
    hear(peer, told, bytes) {
      if (over) return;
      put(bytes);
      if (micro.heard(peer, told)) goOn();
    },
    gone: (peer) => over || micro.gone(peer),
    print(text, cut) {
      written += text;
      if (cut) notice.hidden = false;
      show();
    },
    fail,
  });
  put(program);
  // The refresh that `watch` asks for takes the first step.
  micro.start(...(await watch()));
  started = true;
  settle();
}

function answered(number, { found, bytes }) {
  if (over) return;
  put(bytes);
  micro.store_answered(number, found);
  goOn();
}

function sounded(number, told) {
  const answer = (found) => {
    if (over) return;
    micro.sound_answered(number, found);
    goOn();
  };
  told.then(answer).catch(fail);
}

let refreshing;

function ask() {
  refreshing ??= requestAnimationFrame(refresh);
}

// A program that draws stands still while its page is not seen, as on Android,
// and any program while the page holds it. The VMs of `Link` do it together.
function settle() {
  if (!started || over) return;
  const draws = gpu || micro.frame_waits();
  const now = held || (document.hidden && Boolean(draws));
  if (still === now) return;
  still = now;
  others.hold(still);
  if (still) micro.hide();
  else goOn();
}

// For the page around the program: `true` holds all of it, its sound too, and
// `false` lets it go on. It may come before the program is there.
export function hold(on) {
  held = Boolean(on);
  sound.silence(held);
  settle();
}

function step() {
  if (over || still) return;
  const wait = micro.turn(SLICE_MS);
  show();
  if (micro.frame_waits()) ask();
  if (wait >= 0) {
    settle();
    return wait;
  }
  over = true;
  sound.end();
  others.stop().then(() => (output.dataset.exit ??= micro.exit_code()));
}

// The frame that is painted lets the program go on. It is painted again when
// nothing is new, also once the program is over.
function refresh() {
  refreshing = undefined;
  if (!choosing && micro.frame_waits()) {
    choosing = true;
    document.body.classList.add("drawn");
    listenTouches(view, micro, goOn, deaf);
    listenKeys(micro, put, goOn, deaf);
    choose(view, renew, replace).catch(fail);
  }
  if (gpu) micro.paint();
  run();
}

const deaf = () => over || held;

// Another GPU has nothing of the last one.
function renew(made) {
  gpu = made;
  micro.start_again();
  micro.paint();
  ask();
}

// Another canvas takes the place of `view`, and no finger is down on it.
function replace() {
  const last = view;
  view = last.cloneNode();
  last.replaceWith(view);
  micro.hide();
  listenTouches(view, micro, goOn, deaf);
  watch();
  return view;
}

document.addEventListener("visibilitychange", settle);

// What the module wrote last says why it stopped.
async function fail(error) {
  if (failed) return;
  failed = true;
  over = true;
  sound.end();
  written += `${error}\n`;
  show();
  await others?.stop(error);
  output.dataset.exit = "failed";
}

addEventListener("error", (event) => fail(event.message));
load().catch(fail);
