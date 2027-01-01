// The page is busy while the Worker that hears "go" tells all it has.
const post = Worker.prototype.postMessage;
Worker.prototype.postMessage = function (data, ...rest) {
  post.call(this, data, ...rest);
  if (data.told !== 0 || new TextDecoder().decode(data.bytes) !== "go") return;
  for (const end = performance.now() + 500; performance.now() < end; );
};
