// The module fails when it hears of a crash.
const load = WebAssembly.instantiateStreaming;
WebAssembly.instantiateStreaming = async (...what) => {
  const { module, instance } = await load(...what);
  const heard = (peer, told) => {
    if (told === CRASHED) throw new Error("deaf");
    return instance.exports.heard(peer, told);
  };
  return { module, instance: { exports: { ...instance.exports, heard } } };
};
