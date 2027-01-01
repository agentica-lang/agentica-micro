// A VM that another one started, in a Worker: `workers.js` starts it and hears
// what it sends. It has no screen.
import { KEPT, slices } from "./slices.js";
import { CRASHED, send } from "./workers.js";

// The page is the only other VM that it knows.
const PARENT = 0;
const NOTHING = new Uint8Array();

const readers = { 1: new TextDecoder(), 2: new TextDecoder() };
let micro;
let slice;
let written = "";
let cut = false;
// The texts that the page did not show yet: the program waits for it, or one
// that only prints would fill the memory.
let unshown = 0;
let over = false;

const bytes = (at, length) => new Uint8Array(micro.memory.buffer, at, length);

// A text goes out before what the program tells after it.
function flush() {
  if (!written) return;
  postMessage({ text: written, cut });
  unshown += 1;
  written = "";
  cut = false;
}

const page = {
  now: () => performance.now(),
  wall: () => Date.now(),
  write(stream, at, length) {
    written += readers[stream].decode(bytes(at, length), { stream: true });
    if (written.length <= 2 * KEPT) return;
    written = written.slice(-KEPT);
    cut = true;
  },
  cores: () => navigator.hardwareConcurrency,
  tell(_, told, first, firstLength, rest, restLength) {
    flush();
    send(self, told, bytes(first, firstLength), bytes(rest, restLength));
  },
};

function missing(name) {
  return () => {
    throw new Error(`${name} is not for a Worker`);
  };
}

function put(what) {
  const room = micro.room(what.length);
  bytes(room, what.length).set(what);
}

function start({ module, program, args, room, slice: length }) {
  const names = WebAssembly.Module.imports(module).map(({ name }) => name);
  const calls = Object.fromEntries(names.map((name) => [name, page[name] ?? missing(name)]));
  micro = new WebAssembly.Instance(module, { page: calls }).exports;
  slice = length;
  for (const arg of args) {
    put(arg);
    micro.argument_came();
  }
  put(program);
  micro.start_child(room);
  goOn();
}

function end() {
  over = true;
  flush();
  postMessage({ over });
}

// What the module wrote last says why it stopped.
function guarded(work) {
  return (...given) => {
    if (over) return;
    try {
      return work(...given);
    } catch (error) {
      written += `${error}\n`;
      flush();
      send(self, CRASHED, new TextEncoder().encode(`the other VM failed inside: ${error}`), NOTHING);
      end();
    }
  };
}

const { goOn } = slices(guarded(() => {
  if (unshown > 0) return;
  const wait = micro.turn(slice);
  flush();
  if (wait >= 0) return wait;
  end();
}));

onmessage = guarded(({ data }) => {
  if (data.module) {
    start(data);
  } else if (data.shown) {
    unshown -= 1;
    goOn();
  } else if (data.stop) {
    micro.stop();
    end();
  } else {
    put(data.bytes);
    if (micro.heard(PARENT, data.told)) goOn();
  }
});
