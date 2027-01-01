// What `Store` keeps, in the IndexedDB of the browser, and the files of
// `assets`. `src/store.rs` has the other side.
import { asset } from "./pictures.js";

// The numbers of `Op`.
const [GET, SET, DELETE, READ, WRITE, ASSET] = [0, 1, 2, 3, 4, 5];

const NOT_THERE = -1;
const TOO_BIG = -2;
const FAILED = -3;

// The site may have other programs, each in a folder of its own.
const PLACE = `agentica-micro ${new URL(".", location).pathname}`;
const KEYS = "keys";
const FILES = "files";

// Opened for each call, as the user may clear the storage meanwhile.
function open() {
  return new Promise((done, fail) => {
    const asked = indexedDB.open(PLACE, 1);
    asked.onupgradeneeded = () => {
      asked.result.createObjectStore(KEYS);
      asked.result.createObjectStore(FILES);
    };
    asked.onsuccess = () => done(asked.result);
    asked.onerror = () => fail(asked.error);
  });
}

const CALLS = {
  [GET]: [KEYS, "readonly", (space, name) => space.get(name)],
  [SET]: [KEYS, "readwrite", (space, name, value) => space.put(value, name)],
  [DELETE]: [KEYS, "readwrite", (space, name) => space.delete(name)],
  [READ]: [FILES, "readonly", (space, name) => space.get(name)],
  [WRITE]: [FILES, "readwrite", (space, name, value) => space.put(value, name)],
};

// Ends once a write is on the disk, whole. The name is in bytes, as a key that
// the browser does not change.
async function ask(op, name, value) {
  const [space, mode, call] = CALLS[op];
  const database = await open();
  try {
    return await new Promise((done, fail) => {
      const change = database.transaction(space, mode, { durability: "strict" });
      const asked = call(change.objectStore(space), name, value);
      change.oncomplete = () => done(asked.result);
      change.onabort = () => fail(change.error);
    });
  } finally {
    database.close();
  }
}

async function find(op, name, value, most) {
  if (op !== ASSET) return ask(op, name, value);
  const answer = await asset(new TextDecoder("utf-8", { ignoreBOM: true }).decode(name));
  if (!answer) return;
  // The length of a packed file is not that of its bytes.
  const { headers } = answer;
  if (!headers.has("content-encoding") && headers.get("content-length") > most) {
    answer.body.cancel();
    throw TOO_BIG;
  }
  return new Uint8Array(await answer.arrayBuffer());
}

// What the call found, `most` bytes at most, and how many, or why it has none.
export async function storage(op, name, value, most) {
  const nothing = (found) => ({ found, bytes: new Uint8Array() });
  try {
    const bytes = await find(op, name, value, most);
    if (op === SET || op === WRITE) return nothing(0);
    if (!bytes) return nothing(NOT_THERE);
    return bytes.length > most ? nothing(TOO_BIG) : { found: bytes.length, bytes };
  } catch (why) {
    return nothing(why === TOO_BIG ? TOO_BIG : FAILED);
  }
}
