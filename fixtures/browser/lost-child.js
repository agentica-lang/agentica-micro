// A Worker that is gone once it has its lock and hears a message, or after its
// last words, or when it is asked to end. One has no lock, as in a page with no
// HTTPS.
const hear = onmessage;
const post = self.postMessage.bind(self);
let work;
const kept = new Promise((go) => {
  self.postMessage = (data, ...rest) => {
    post(data, ...rest);
    if (data.kept) go();
    if (data.text?.includes("last words")) close();
  };
});
onmessage = (event) => {
  const { args, told, stop } = event.data;
  if (args) work = new TextDecoder().decode(args[0]);
  if (args && work === "no lock") delete event.data.lock;
  if (stop) close();
  else if (told === 0) kept.then(() => (work === "burst" ? hear(event) : close()));
  else hear(event);
};
