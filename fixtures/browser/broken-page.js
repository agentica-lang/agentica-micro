// The first message of the page does not go out, and one of the Worker was on
// its way.
const post = Worker.prototype.postMessage;
Worker.prototype.postMessage = function (data, ...rest) {
  if (data.told !== 0) return post.call(this, data, ...rest);
  setTimeout(() => this.onmessage({ data: { told: 0, bytes: new Uint8Array(1) } }));
  throw new Error("no message");
};
