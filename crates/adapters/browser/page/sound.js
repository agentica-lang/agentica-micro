// The clips and the music of `Sound`, with Web Audio. `src/sound.rs` has the
// other side.
import { asset, lengthOf } from "./pictures.js";

// The answers of `Ops::load`.
const NOT_THERE = -1;
const TOO_BIG = -2;
const FAILED = -3;
const TOO_LONG = -4;
const NOT_SOUND = -5;

// What the browser takes as a sign of the user: until the first one it lets
// nothing sound.
const NO_SIGNS = ["Escape", "Shift", "Control", "Alt", "AltGraph", "Meta", "CapsLock", "Fn"];
const SIGNS = {
  keydown: ({ key, repeat }) => !repeat && !NO_SIGNS.includes(key),
  pointerdown: ({ pointerType }) => pointerType === "mouse",
  pointerup: ({ pointerType }) => pointerType !== "mouse",
  touchend: () => true,
};

// The browser may refuse without a word, so after these milliseconds it did.
const ANSWER_MS = 1000;

// Runs what it is given one at a time, as a file is many times larger once it is
// decoded.
function inTurn() {
  let last = Promise.resolve();
  return (work) => {
    const done = last.then(work);
    last = done.catch(() => {});
    return done;
  };
}

export function sounds() {
  let context;
  // Whether the browser lets it sound, or was just asked to.
  let open = false;
  let asked;
  let over = false;
  let held = false;
  let loaded = 0;
  let played = 0;
  const clips = new Map();
  const streams = new Map();
  // The music, after it was found, and those asked for after it.
  let tracks = [];
  const clipTurn = inTurn();
  const musicTurn = inTurn();

  const quiet = () => held || document.hidden;

  // What was played for a sign that the browser did not answer.
  function dropWaiting() {
    for (const [stream, { waits }] of streams) if (waits) stop(stream);
  }

  function resume() {
    dropWaiting();
    context?.resume().catch(() => {});
    clearTimeout(asked);
    asked = setTimeout(() => {
      if (!context || quiet() || context.state === "running") return;
      open = false;
      dropWaiting();
    }, ANSWER_MS);
  }

  // While it is suspended its time stands still, and all that sounds with it.
  function audio() {
    if (context) return context;
    context = new AudioContext();
    context.onstatechange = () => {
      const running = context.state === "running";
      if (!quiet()) open = running;
      if (running) for (const playing of streams.values()) playing.waits = false;
    };
    if (quiet()) context.suspend();
    else if (open) resume();
    return context;
  }

  for (const [name, counts] of Object.entries(SIGNS)) {
    const signed = (event) => {
      if (over || !event.isTrusted || !counts(event)) return;
      open = true;
      if (!quiet()) resume();
    };
    addEventListener(name, signed, { capture: true });
  }
  function settle() {
    if (over) return;
    if (quiet()) context?.suspend();
    else resume();
  }
  document.addEventListener("visibilitychange", settle);

  function silence(on) {
    if (held === on) return;
    held = on;
    settle();
  }

  function source(buffer, volume) {
    const from = new AudioBufferSourceNode(context, { buffer });
    const gain = new GainNode(context, { gain: volume });
    from.connect(gain).connect(context.destination);
    return { from, gain: gain.gain };
  }

  async function load(name, most, mostMs) {
    try {
      audio();
      const answer = await asset(name);
      if (!answer) return NOT_THERE;
      if (lengthOf(answer) > most) {
        answer.body.cancel();
        return TOO_BIG;
      }
      const file = await answer.arrayBuffer();
      if (file.byteLength > most) return TOO_BIG;
      const decoded = clipTurn(() => !over && context.decodeAudioData(file));
      const clip = await decoded.catch(() => {});
      if (!clip || over) return NOT_SOUND;
      if (Math.round(clip.duration * 1000) > mostMs) return TOO_LONG;
      clips.set(++loaded, clip);
      return loaded;
    } catch {
      return FAILED;
    }
  }

  // A play that cannot sound now is over at once, or it would sound later,
  // together with the others.
  function play(clip, volume, rate) {
    played += 1;
    if (!open || quiet()) return played;
    const stream = played;
    const { from } = source(clips.get(clip), volume);
    from.playbackRate.value = rate;
    from.onended = () => streams.delete(stream);
    from.start();
    streams.set(stream, { from, waits: context.state !== "running" });
    return stream;
  }

  function stop(stream) {
    streams.get(stream)?.from.stop();
    streams.delete(stream);
  }

  function begin(track) {
    if (!track.buffer || track.paused || track.playing) return;
    const playing = source(track.buffer, track.volume);
    playing.from.loop = track.repeat;
    playing.from.onended = () => drop(track);
    playing.from.start(0, track.at);
    playing.since = context.currentTime - track.at;
    track.playing = playing;
  }

  function hold(track) {
    if (!track.playing) return;
    const { from, since } = track.playing;
    const passed = context.currentTime - since;
    track.at = track.repeat ? passed % track.buffer.duration : passed;
    from.onended = null;
    from.stop();
    track.playing = undefined;
  }

  function drop(track) {
    hold(track);
    track.gone?.abort();
    tracks = tracks.filter((other) => other !== track);
  }

  async function decode(track, file) {
    try {
      const bytes = await file();
      if (tracks.includes(track)) track.buffer = await context.decodeAudioData(bytes);
      if (tracks.includes(track)) begin(track);
    } catch (why) {
      if (!tracks.includes(track)) return;
      console.error(`music ${track.name}: ${why}`);
      drop(track);
    }
  }

  // Ends once the track is known to be there. Until then the one before it goes
  // on, and what is asked of the music is for both.
  async function playMusic(name, most, volume, repeat) {
    const track = { name, volume, repeat, paused: false, at: 0 };
    tracks.push(track);
    const refused = (why) => {
      drop(track);
      return why;
    };
    try {
      audio();
      const gone = new AbortController();
      const answer = await asset(name, gone.signal);
      if (!answer) return refused(NOT_THERE);
      const length = lengthOf(answer);
      let file = () => answer.arrayBuffer();
      if (length === undefined) {
        const bytes = await answer.arrayBuffer();
        if (bytes.byteLength > most) return refused(TOO_BIG);
        file = () => bytes;
      } else if (length > most) {
        gone.abort();
        return refused(TOO_BIG);
      }
      if (!tracks.includes(track)) {
        gone.abort();
        return 0;
      }
      track.gone = gone;
      for (const before of tracks.slice(0, tracks.indexOf(track))) drop(before);
      musicTurn(() => decode(track, file));
      return 0;
    } catch {
      return refused(FAILED);
    }
  }

  function musicVolume(volume) {
    for (const track of tracks) {
      track.volume = volume;
      if (track.playing) track.playing.gain.value = volume;
    }
  }

  function pauseMusic(paused) {
    for (const track of tracks) {
      track.paused = paused;
      if (paused) hold(track);
      else begin(track);
    }
  }

  function stopMusic() {
    for (const track of tracks) drop(track);
  }

  // The program is over, and so is all that sounds.
  function end() {
    over = true;
    clearTimeout(asked);
    stopMusic();
    clips.clear();
    streams.clear();
    context?.close().catch(() => {});
  }

  return {
    silence,
    load,
    play,
    stop,
    unload: (clip) => clips.delete(clip),
    playMusic,
    musicVolume,
    pauseMusic,
    stopMusic,
    end,
  };
}
