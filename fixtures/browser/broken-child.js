// A message goes out, and then the Worker fails with no call of its own around.
const post = self.postMessage.bind(self);
self.postMessage = (data, ...rest) => {
  post(data, ...rest);
  if (data.told === 0) queueMicrotask(() => { throw new Error("outside"); });
};
