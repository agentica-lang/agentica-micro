// For `sound.py`: what goes to the speakers also goes to `tap`. A file takes `slow`
// milliseconds more to decode, and the audio `late` more to go on.
globalThis.slow = 0;
globalThis.late = 0;
globalThis.refused = false;
globalThis.logged = [];
const tell = console.error;
console.error = (...what) => logged.push(what.join(" ")) && tell(...what);

let tap;
let audio;
const { connect } = AudioNode.prototype;
AudioNode.prototype.connect = function (to, ...how) {
  if (to instanceof AudioDestinationNode) {
    tap ??= new AnalyserNode(to.context, { fftSize: 32768 });
    connect.call(this, tap);
  }
  return connect.call(this, to, ...how);
};
const { resume } = AudioContext.prototype;
AudioContext.prototype.resume = function () {
  if (late) return new Promise((go) => setTimeout(go, late)).then(() => resume.call(this));
  return refused ? new Promise(() => {}) : resume.call(this);
};
// The browser says nothing when it is asked to let it sound. Chrome would start
// a context that was not suspended at the next clip.
globalThis.refuse = async () => {
  refused = true;
  await audio.suspend();
};
globalThis.goOn = () => {
  refused = false;
  resume.call(audio);
};
const { decodeAudioData } = BaseAudioContext.prototype;
BaseAudioContext.prototype.decodeAudioData = async function (...file) {
  audio = this;
  const buffer = await decodeAudioData.apply(this, file);
  await new Promise((go) => setTimeout(go, slow));
  return buffer;
};

// The last samples, or none when the time of the audio stands still.
function samples() {
  if (tap?.context.state !== "running") return new Float32Array();
  const all = new Float32Array(tap.fftSize);
  tap.getFloatTimeDomainData(all);
  return all;
}

// How loud a tone is in them, as its cosine and its sine.
function tone(all, hertz, shape = () => 1) {
  const turn = (2 * Math.PI * hertz) / tap.context.sampleRate;
  let [cosine, sine, sum] = [0, 0, 0];
  for (const [at, level] of all.entries()) {
    const weight = shape(at / all.length);
    cosine += weight * level * Math.cos(turn * at);
    sine += weight * level * Math.sin(turn * at);
    sum += weight;
  }
  return [(2 * cosine) / sum, (2 * sine) / sum];
}

const TONES = [150, 200, 300, 400, 500, 550, 600, 650, 700, 750, 800, 850, 1400, 1500, 2000];

// The tones of the last 0.2 s and the volume of each: those of the files have
// half of the full one.
globalThis.heard = () => {
  const last = samples().slice(-(tap?.context.sampleRate / 5));
  const found = {};
  if (last.length === 0) return found;
  const bell = (at) => 1 - Math.cos(2 * Math.PI * at);
  for (const hertz of TONES) {
    const volume = 2 * Math.hypot(...tone(last, hertz, bell));
    if (volume > 0.02) found[hertz] = volume;
  }
  return found;
};

// How far the last 0.7 s are from one tone that never stops, where 1 is the
// volume of the tone.
globalThis.roughness = (hertz) => {
  const all = samples();
  const turn = (2 * Math.PI * hertz) / tap.context.sampleRate;
  const whole = all.slice(0, Math.floor((all.length * turn) / (2 * Math.PI)) * ((2 * Math.PI) / turn));
  const [cosine, sine] = tone(whole, hertz);
  const off = (level, at) =>
    Math.abs(level - cosine * Math.cos(turn * at) - sine * Math.sin(turn * at));
  return whole.map(off).reduce((a, b) => Math.max(a, b)) / Math.hypot(cosine, sine);
};
