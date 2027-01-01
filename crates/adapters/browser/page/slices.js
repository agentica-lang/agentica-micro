// A program runs in slices, so that its thread hears of the rest between them:
// the page, and each Worker of `Link`.

// A longer timer goes off at once.
const LONGEST_MS = 2 ** 31 - 1;
// So many of the last characters of an output are kept, and less than twice as
// many.
export const KEPT = 2 ** 20;

// `step` gives in how many milliseconds to go on, and nothing to wait for
// `goOn`.
export function slices(step) {
  // Timers in a row wait 4 ms or more, and messages do not.
  const soon = new MessageChannel();
  let posted = false;
  let timer;
  function goOn() {
    if (!posted) soon.port2.postMessage(null);
    posted = true;
  }
  function run() {
    clearTimeout(timer);
    const wait = step();
    if (wait === 0) goOn();
    else if (wait > 0) timer = setTimeout(run, Math.min(Math.ceil(wait), LONGEST_MS));
  }
  soon.port1.onmessage = () => {
    posted = false;
    run();
  };
  return { goOn, run };
}
