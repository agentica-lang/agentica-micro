// The VMs that the program starts with `Link`, each in a Worker that runs
// `child.js`. `src/workers.rs` has the other side of these calls.

// Its place in `Told::ALL`.
export const CRASHED = 5;

// Sends what a VM told, in one piece that is not copied again.
export function send(port, told, first, rest) {
  const bytes = new Uint8Array(first.length + rest.length);
  bytes.set(first);
  bytes.set(rest, first.length);
  port.postMessage({ told, bytes }, [bytes.buffer]);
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
      worker.onmessage = ({ data }) => {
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
        const text = `the Worker failed: ${event.message ?? "child.js did not load"}`;
        print(`${text}\n`);
        hear(peer, CRASHED, new TextEncoder().encode(text));
        end(peer);
      };
      worker.postMessage({ ...start, args: given, room });
      running.set(peer, worker);
      return true;
    },
    tell(peer, ...news) {
      if (running.has(peer)) send(running.get(peer), ...news);
    },
    // Asks them all to end, and waits until they did.
    stop() {
      for (const worker of running.values()) worker.postMessage({ stop: true });
      return new Promise((done) => {
        stopped = done;
        if (running.size === 0) done();
      });
    },
  };
}
