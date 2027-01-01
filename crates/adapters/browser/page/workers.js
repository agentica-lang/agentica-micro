// The VMs that the program starts with `Link`, each in a Worker that runs
// `child.js`. `src/workers.rs` has the other side of these calls.

// Its `Told::number`.
const CRASHED = 5;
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
// the first VM, and `print` takes the output of the others.
export function workers(start, { hear, gone, print }) {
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
      worker.onmessage = ({ data }) => {
        if (ended()) return;
        if ("told" in data) {
          hear(peer, data.told, data.bytes);
        } else if ("text" in data) {
          print(data.text, data.cut);
          worker.postMessage({ shown: true });
        } else {
          end(peer);
        }
      };
      // `child.js` tells its own failures: this one did not load.
      worker.onerror = (event) => {
        event.preventDefault();
        if (ended()) return;
        const text = `the Worker failed: ${event.message ?? "child.js did not load"}`;
        print(`${text}\n`);
        hear(peer, CRASHED, new TextEncoder().encode(text));
        end(peer);
      };
      worker.postMessage({ ...start, args: given, room });
      return true;
    },
    tell(peer, ...news) {
      if (running.has(peer)) send(running.get(peer), ...news);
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
      });
    },
  };
}
