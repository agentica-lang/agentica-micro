// A Worker that fails more than once, and can tell nothing of it.
self.postMessage = () => {
  throw new Error("mute");
};
for (const _ of [1, 2, 3]) {
  queueMicrotask(() => {
    throw new Error("early");
  });
}
