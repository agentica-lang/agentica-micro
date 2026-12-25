// Loads `program.agcb` and runs it in slices, so the page stays alive.
// `src/page.rs` has the other side of these calls.

const SLICE_MS = 8;
// A longer timer goes off at once.
const LONGEST_MS = 2 ** 31 - 1;

const output = document.getElementById("output");
// One for each stream, as a character may come in two writes.
const readers = { 1: new TextDecoder(), 2: new TextDecoder() };
let written = "";
let micro;

function show() {
  if (written) output.append(written);
  written = "";
}

const page = {
  now: () => performance.now(),
  wall: () => Date.now(),
  write(stream, text, length) {
    const bytes = new Uint8Array(micro.memory.buffer, text, length);
    written += readers[stream].decode(bytes, { stream: true });
  },
};

async function get(name) {
  const answer = await fetch(name);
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
  show();
  output.append(`${error}\n`);
}

addEventListener("error", (event) => fail(event.message));
load().then(step, fail);
