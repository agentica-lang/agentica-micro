// The page is busy while the Worker that hears "go" tells all it has.
const post = Worker.prototype.postMessage;
Worker.prototype.postMessage = function (data, ...rest) {
  // The text comes after its length, and the post takes the bytes away.
  const go = data.told === 0 && new TextDecoder().decode(data.bytes).endsWith("go");
  post.call(this, data, ...rest);
  if (!go) return;
  post.call(this, { busy: true });
  for (const end = performance.now() + 500; performance.now() < end; );
};
