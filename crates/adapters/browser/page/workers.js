// The VMs that the program starts with `Link`, each in a Worker that runs
// `child.js`. `src/workers.rs` has the other side of these calls.

// Its `Told::number`.
const CRASHED = 5;
// A Worker that was asked to end did so after these milliseconds, or is lost.
const STOP_MS = 10000;
const NOTHING = new Uint8Array();

// Sends what a VM told, in one piece that is not copied again.
export function send(port, told, first, rest) {
  const bytes = new Uint8Array(first.length + rest.length);
  bytes.set(first);
  bytes.set(rest, first.length);
  port.postMessage({ told, bytes }, [bytes.buffer]);
}

// Tells it for a VM that cannot any more.
export function crash(port, why) {
  send(port, CRASHED, new TextEncoder().encode(`the other VM failed inside: ${why}`), NOTHING);
}

// `start` is what each Worker needs to run the program, `hear` and `gone` tell
// the first VM, `print` takes the output of the others, and `fail` an error here.
export function workers(start, { hear, gone, print, fail }) {
  const running = new Map();
  let args = [];
  let stopped = () => {};

  function end(peer) {
    // What it sent came before its end.
    running.get(peer).terminate();
    running.delete(peer);
    gone(peer);
    if (running.size === 0) stopped();
  }

  return {
    argument: (bytes) => args.push(bytes.slice()),
    spawn(peer, room) {
      const given = args;
      args = [];
      let worker;
      try {
        worker = new Worker(new URL("child.js", import.meta.url), { type: "module" });
      } catch {
        return false;
      }
      running.set(peer, worker);
      // Events of a Worker that was ended may still come.
      const ended = () => running.get(peer) !== worker;
      const lose = (why) => {
        if (ended()) return;
        const text = `the Worker failed: ${why}`;
        print(`${text}\n`);
        hear(peer, CRASHED, new TextEncoder().encode(text));
        end(peer);
      };
      // Browsers give locks and these names to HTTPS and localhost alone.
      const lock = navigator.locks && crypto.randomUUID();
      worker.onmessage = ({ data }) => {
        if (ended()) return;
        if ("told" in data) {
          hear(peer, data.told, data.bytes);
        } else if ("text" in data) {
          print(data.text, data.cut);
          worker.postMessage({ shown: true });
        } else if ("kept" in data) {
          navigator.locks.request(lock, () => lose("the browser ended it")).catch(fail);
        } else {
          end(peer);
        }
      };
      // `child.js` tells its own failures: this one did not load.
      worker.onerror = (event) => {
        event.preventDefault();
        lose(event.message ?? "child.js did not load");
      };
      worker.postMessage({ ...start, args: given, room, lock });
      return true;
    },
    tell(peer, ...news) {
      if (running.has(peer)) send(running.get(peer), ...news);
    },
    hold(still) {
      for (const worker of running.values()) worker.postMessage({ still });
    },
    // Asks them all to end, and waits until they did. `why` is for a first VM
    // that could not tell its end.
    stop(why) {
      for (const worker of running.values()) {
        if (why) crash(worker, why);
        worker.postMessage({ stop: true });
      }
      return new Promise((done) => {
        stopped = done;
        if (running.size === 0) done();
        setTimeout(() => [...running.keys()].forEach(end), STOP_MS);
      });
    },
  };
}
