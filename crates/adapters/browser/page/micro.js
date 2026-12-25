// Loads `program.agcb` and runs it in slices, so the page stays alive.
// `src/page.rs` has the other side of these calls.

// `?slice=0` gives control back to the page after each turn.
const SLICE_MS = Number(new URLSearchParams(location.search).get("slice") ?? 8);
// A longer timer goes off at once.
const LONGEST_MS = 2 ** 31 - 1;
// The page keeps so many of the last characters, and less than twice as many.
const KEPT = 2 ** 20;

const output = document.getElementById("output");
const notice = document.getElementById("cut");
// One for each stream, as a character may come in two writes.
const readers = { 1: new TextDecoder(), 2: new TextDecoder() };
let written = "";
let kept = 0;
let micro;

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
}

const page = {
  now: () => performance.now(),
  wall: () => Date.now(),
  write(stream, text, length) {
    const bytes = new Uint8Array(micro.memory.buffer, text, length);
    written += readers[stream].decode(bytes, { stream: true });
    if (written.length > 2 * KEPT) cut();
  },
};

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
  micro.start();
}

// Timers in a row wait 4 ms or more, and messages do not.
const soon = new MessageChannel();
soon.port1.onmessage = step;

function step() {
  const wait = micro.turn(SLICE_MS);
  show();
  if (wait < 0) {
    output.dataset.exit = micro.exit_code();
    soon.port1.close();
  } else if (wait === 0) {
    soon.port2.postMessage(null);
  } else {
    setTimeout(step, Math.min(Math.ceil(wait), LONGEST_MS));
  }
}

// What the module wrote last says why it stopped.
function fail(error) {
  written += `${error}\n`;
  show();
  output.dataset.exit = "failed";
}

addEventListener("error", (event) => fail(event.message));
load().then(step).catch(fail);
