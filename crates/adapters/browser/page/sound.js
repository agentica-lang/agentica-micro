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
const SIGNS = {
  keydown: ({ key }) => key !== "Escape",
  pointerdown: ({ pointerType }) => pointerType === "mouse",
  pointerup: ({ pointerType }) => pointerType !== "mouse",
  touchend: () => true,
};

export function sounds() {
  let context;
  // Whether the browser lets it sound, as far as it is known.
  let open = false;
  let over = false;
  let loaded = 0;
  let played = 0;
  const clips = new Map();
  const streams = new Map();
  // The music, after it was found, and those asked for after it.
  let tracks = [];
  // One track is decoded at a time.
  let decoded = Promise.resolve();

  const resume = () => context?.resume().catch(() => {});

  // While it is suspended its time stands still, and all that sounds with it.
  function audio() {
    if (context) return context;
    context = new AudioContext();
    context.onstatechange = () => {
      if (!document.hidden) open = context.state === "running";
    };
    if (document.hidden) context.suspend();
    else if (open) resume();
    return context;
  }

  for (const [name, counts] of Object.entries(SIGNS)) {
    const signed = (event) => {
      if (over || !event.isTrusted || !counts(event)) return;
      open = true;
      resume();
    };
    addEventListener(name, signed, { capture: true });
  }
  document.addEventListener("visibilitychange", () => {
    if (over) return;
    if (document.hidden) context?.suspend();
    else resume();
  });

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
      const clip = await context.decodeAudioData(file).catch(() => {});
      if (!clip) return NOT_SOUND;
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
    if (!open || document.hidden) return played;
    const stream = played;
    const { from } = source(clips.get(clip), volume);
    from.playbackRate.value = rate;
    from.onended = () => streams.delete(stream);
    from.start();
    streams.set(stream, from);
    return stream;
  }

  function stop(stream) {
    streams.get(stream)?.stop();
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
      decoded = decoded.then(() => decode(track, file));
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
    stopMusic();
    context?.close().catch(() => {});
  }

  return {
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
