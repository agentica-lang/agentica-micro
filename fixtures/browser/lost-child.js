// A Worker that is gone once it has its lock and hears a message, or when it is
// asked to end. One has no lock, as in a page with no HTTPS.
const hear = onmessage;
const post = self.postMessage.bind(self);
const kept = new Promise((go) => {
  self.postMessage = (data, ...rest) => {
    post(data, ...rest);
    if (data.kept) go();
  };
});
onmessage = (event) => {
  const { args, told, stop } = event.data;
  if (args && new TextDecoder().decode(args[0]) === "no lock") delete event.data.lock;
  if (stop) close();
  else if (told === 0) kept.then(() => close());
  else hear(event);
};
