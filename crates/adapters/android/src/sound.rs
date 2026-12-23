//! The `Sound` host module (`boards/android/sound.agc`): short clips
//! loaded from bundled assets and played through the `Ops` bridge
//! that `Sound.java` answers with a `SoundPool`. Every call is
//! charged to the limits of `boards/android/sound.agc` before the
//! bridge is touched, so past a limit nothing is loaded or played.
//! Music goes to `Music.java`, which owns the one track there is.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use micro_hosted::heap;
use micro_ports::{HostCall, HostFunction, HostRegistry, HostReturn, HostType, HostValue};

/// The longest loaded asset name, in UTF-8 bytes.
pub const MAX_NAME: usize = 256;
/// The longest asset a clip may be loaded from, in bytes. The pool
/// side charges it; here it only names the shared limit.
#[cfg_attr(not(test), allow(dead_code))]
pub const MAX_BYTES: usize = 1024 * 1024;
/// The longest clip, in milliseconds, charged on the pool side.
#[cfg_attr(not(test), allow(dead_code))]
pub const MAX_MS: i64 = 10_000;
/// How many clips may be loaded at a time.
pub const MAX_CLIPS: usize = 16;
/// How many streams the pool sounds at once (`Sound.java` builds it
/// so), and how many plays are tracked here. A successful play past
/// the cap stops the oldest tracked stream to make room — short
/// plays that ended on their own free a place in the pool but not
/// in this record, so the record stays bounded however often a clip
/// is played. If the pool hands the new play the evicted stream's
/// id, that id is not stopped.
pub const MAX_STREAMS: usize = 8;

/// The name of the `Clip` resource, as in `boards/android/sound.agc`.
pub const CLIP_RESOURCE: &str = "Clip";

/// The bridge to Java. `load` gives the pool's sound id (above 0), or
/// -1 when there is no asset under `name`, -2 past the byte cap, -4
/// past the duration cap, -5 when the asset is not a playable sound
/// and -3 for any other failure. `play` gives the pool's stream id
/// (above 0), or 0 when the play did not start.
pub trait Ops {
    fn load(&self, name: &str) -> i32;
    fn play(&self, sound_id: i32, volume: f32, rate: f32) -> i32;
    fn stop(&self, stream_id: i32);
    fn unload(&self, sound_id: i32);
    /// Asks for the track and returns: 0, or -1, -2 or -3 as `load`.
    fn play_music(&self, name: &str, volume: f32, repeat: bool) -> i32;
    fn music_volume(&self, volume: f32);
    fn pause_music(&self, paused: bool);
    fn stop_music(&self);
    /// Releases the pool itself and the music, once the program is over.
    fn release(&self);
}

const ARGUMENTS: &str = "unexpected arguments";
const BAD_NAME: &str = "a name is 1 to 256 bytes";
const BAD_PATH: &str = "a name is a relative path: no empty, \".\" or \"..\" part and no backslash";
const TOO_MANY_CLIPS: &str = "at most 16 clips may be loaded at a time";
const NOT_THERE: &str = "there is no bundled asset under that name";
const TOO_BIG: &str = "a clip is at most 1 MiB";
const MUSIC_TOO_BIG: &str = "a music track is at most 8 MiB";
const TOO_LONG: &str = "a clip is at most 10 seconds";
const NOT_SOUND: &str = "that asset is not a sound the phone can play";
const FAILED: &str = "the sound could not do that";
const NO_SOUND: &str = "only the first VM has sound";
const BAD_VOLUME: &str = "volume is 0.0 to 1.0";
const BAD_RATE: &str = "rate is 0.5 to 2.0";
const NO_STREAM: &str = "the clip did not start playing";

type Call = Result<HostCall, &'static str>;

#[derive(Default)]
struct State {
    /// The clips the program holds, by the id it sees them under:
    /// the pool's sound id for each.
    clips: BTreeMap<u32, i32>,
    /// The newest `MAX_STREAMS` plays, oldest first: the stream id
    /// and the clip it plays.
    streams: VecDeque<(i32, u32)>,
    next_clip: u32,
}

/// A bundled asset path: relative, and inside the assets, as in
/// `Store`. A part is at most 255 bytes, the most a filesystem name
/// can hold.
pub(crate) fn path(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > MAX_NAME || name.contains('\0') {
        return Err(BAD_NAME);
    }
    if name.starts_with('/')
        || name.contains('\\')
        || name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.len() > 255)
    {
        return Err(BAD_PATH);
    }
    Ok(())
}

fn done(value: HostValue) -> Call {
    Ok(HostCall::Done(value))
}

pub struct Sound<'a> {
    ops: &'a dyn Ops,
    state: RefCell<State>,
}

impl<'a> Sound<'a> {
    pub fn new(ops: &'a dyn Ops) -> Self {
        Self {
            ops,
            state: RefCell::default(),
        }
    }

    fn load(&self, args: &[HostValue]) -> Call {
        let [HostValue::String(name)] = args else {
            return Err(ARGUMENTS);
        };
        path(name)?;
        let mut state = self.state.borrow_mut();
        if state.clips.len() >= MAX_CLIPS {
            return Err(TOO_MANY_CLIPS);
        }
        let sound_id = heap::host_io(|| self.ops.load(name));
        match sound_id {
            found if found > 0 => {}
            -1 => return Err(NOT_THERE),
            -2 => return Err(TOO_BIG),
            -4 => return Err(TOO_LONG),
            -5 => return Err(NOT_SOUND),
            _ => return Err(FAILED),
        }
        while state.clips.contains_key(&state.next_clip) {
            state.next_clip = state.next_clip.wrapping_add(1);
        }
        let id = state.next_clip;
        state.next_clip = id.wrapping_add(1);
        state.clips.insert(id, sound_id);
        done(HostValue::Resource(id.into()))
    }

    fn play(&self, args: &[HostValue]) -> Call {
        let [
            HostValue::Resource(clip),
            HostValue::Float(volume),
            HostValue::Float(rate),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        if !(0.0..=1.0).contains(volume) {
            return Err(BAD_VOLUME);
        }
        if !(0.5..=2.0).contains(rate) {
            return Err(BAD_RATE);
        }
        let mut state = self.state.borrow_mut();
        let Some(sound_id) = u32::try_from(*clip)
            .ok()
            .and_then(|id| state.clips.get(&id).copied())
        else {
            return Err(ARGUMENTS);
        };
        let stream_id = heap::host_io(|| self.ops.play(sound_id, *volume as f32, *rate as f32));
        if stream_id <= 0 {
            return Err(NO_STREAM);
        }
        let id = *clip as u32;
        state.streams.push_back((stream_id, id));
        while state.streams.len() > MAX_STREAMS {
            let Some((oldest, _)) = state.streams.pop_front() else {
                break;
            };
            if oldest != stream_id {
                heap::host_io(|| self.ops.stop(oldest));
            }
        }
        done(HostValue::Int(stream_id.into()))
    }

    fn stop(&self, args: &[HostValue]) -> Call {
        let [HostValue::Int(stream)] = args else {
            return Err(ARGUMENTS);
        };
        if *stream <= 0 {
            return Err(ARGUMENTS);
        }
        let stream_id = i32::try_from(*stream).map_err(|_| ARGUMENTS)?;
        heap::host_io(|| self.ops.stop(stream_id));
        self.state
            .borrow_mut()
            .streams
            .retain(|(id, _)| *id != stream_id);
        done(HostValue::Void)
    }

    fn play_music(&self, args: &[HostValue]) -> Call {
        let [
            HostValue::String(name),
            HostValue::Float(volume),
            HostValue::Bool(repeat),
        ] = args
        else {
            return Err(ARGUMENTS);
        };
        path(name)?;
        if !(0.0..=1.0).contains(volume) {
            return Err(BAD_VOLUME);
        }
        match heap::host_io(|| self.ops.play_music(name, *volume as f32, *repeat)) {
            0 => done(HostValue::Void),
            -1 => Err(NOT_THERE),
            -2 => Err(MUSIC_TOO_BIG),
            _ => Err(FAILED),
        }
    }

    fn music_volume(&self, args: &[HostValue]) -> Call {
        let [HostValue::Float(volume)] = args else {
            return Err(ARGUMENTS);
        };
        if !(0.0..=1.0).contains(volume) {
            return Err(BAD_VOLUME);
        }
        heap::host_io(|| self.ops.music_volume(*volume as f32));
        done(HostValue::Void)
    }

    fn pause_music(&self, args: &[HostValue], paused: bool) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        heap::host_io(|| self.ops.pause_music(paused));
        done(HostValue::Void)
    }

    fn stop_music(&self, args: &[HostValue]) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        heap::host_io(|| self.ops.stop_music());
        done(HostValue::Void)
    }

    /// Forgets a clip the program has dropped: the plays of it stop
    /// and its sound is unloaded.
    pub fn release(&self, id: u64) {
        let Ok(id) = u32::try_from(id) else {
            return;
        };
        let mut state = self.state.borrow_mut();
        let Some(sound_id) = state.clips.remove(&id) else {
            return;
        };
        let streams: Vec<i32> = state
            .streams
            .iter()
            .filter(|(_, clip)| *clip == id)
            .map(|(stream, _)| *stream)
            .collect();
        state.streams.retain(|(_, clip)| *clip != id);
        for stream_id in streams {
            heap::host_io(|| self.ops.stop(stream_id));
        }
        heap::host_io(|| self.ops.unload(sound_id));
    }

    /// Runs `body` with the registry of the module; the VM that uses
    /// it lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        with_registry(self, body)
    }
}

/// A drop, so that the sound also ends when the VM panics.
impl Drop for Sound<'_> {
    fn drop(&mut self) {
        let clips: Vec<u64> = self
            .state
            .borrow()
            .clips
            .keys()
            .map(|id| (*id).into())
            .collect();
        for id in clips {
            self.release(id);
        }
        heap::host_io(|| self.ops.release());
    }
}

fn with_registry<R>(sound: &Sound<'_>, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    let load = |args: Vec<HostValue>| sound.load(&args);
    let play = |args: Vec<HostValue>| sound.play(&args);
    let stop = |args: Vec<HostValue>| sound.stop(&args);
    let play_music = |args: Vec<HostValue>| sound.play_music(&args);
    let music_volume = |args: Vec<HostValue>| sound.music_volume(&args);
    let pause_music = |args: Vec<HostValue>| sound.pause_music(&args, true);
    let resume_music = |args: Vec<HostValue>| sound.pause_music(&args, false);
    let stop_music = |args: Vec<HostValue>| sound.stop_music(&args);
    let calls: [&dyn Fn(Vec<HostValue>) -> Call; 8] = [
        &load,
        &play,
        &stop,
        &play_music,
        &music_volume,
        &pause_music,
        &resume_music,
        &stop_music,
    ];
    let function = |key, params, returns, call| HostFunction {
        key,
        params,
        returns,
        call,
    };
    let functions = [
        function(
            "Sound.load",
            &[HostType::String],
            HostReturn::Value(HostType::Resource(CLIP_RESOURCE)),
            calls[0],
        ),
        function(
            "Sound.play",
            &[
                HostType::Resource(CLIP_RESOURCE),
                HostType::Float,
                HostType::Float,
            ],
            HostReturn::Value(HostType::Int),
            calls[1],
        ),
        function(
            "Sound.stop",
            &[HostType::Int],
            HostReturn::Value(HostType::Void),
            calls[2],
        ),
        function(
            "Sound.play_music",
            &[HostType::String, HostType::Float, HostType::Bool],
            HostReturn::Value(HostType::Void),
            calls[3],
        ),
        function(
            "Sound.music_volume",
            &[HostType::Float],
            HostReturn::Value(HostType::Void),
            calls[4],
        ),
        function(
            "Sound.pause_music",
            &[],
            HostReturn::Value(HostType::Void),
            calls[5],
        ),
        function(
            "Sound.resume_music",
            &[],
            HostReturn::Value(HostType::Void),
            calls[6],
        ),
        function(
            "Sound.stop_music",
            &[],
            HostReturn::Value(HostType::Void),
            calls[7],
        ),
    ];
    body(HostRegistry::new(&functions))
}

/// Runs `body` with a `Sound` registry whose calls all fail, for
/// child VMs.
pub fn without_sound<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    let fail = |_: Vec<HostValue>| Err(NO_SOUND);
    let handler: &dyn Fn(Vec<HostValue>) -> Call = &fail;
    let function = |key, params, returns| HostFunction {
        key,
        params,
        returns,
        call: handler,
    };
    let functions = [
        function(
            "Sound.load",
            &[HostType::String],
            HostReturn::Value(HostType::Resource(CLIP_RESOURCE)),
        ),
        function(
            "Sound.play",
            &[
                HostType::Resource(CLIP_RESOURCE),
                HostType::Float,
                HostType::Float,
            ],
            HostReturn::Value(HostType::Int),
        ),
        function(
            "Sound.stop",
            &[HostType::Int],
            HostReturn::Value(HostType::Void),
        ),
        function(
            "Sound.play_music",
            &[HostType::String, HostType::Float, HostType::Bool],
            HostReturn::Value(HostType::Void),
        ),
        function(
            "Sound.music_volume",
            &[HostType::Float],
            HostReturn::Value(HostType::Void),
        ),
        function("Sound.pause_music", &[], HostReturn::Value(HostType::Void)),
        function("Sound.resume_music", &[], HostReturn::Value(HostType::Void)),
        function("Sound.stop_music", &[], HostReturn::Value(HostType::Void)),
    ];
    body(HostRegistry::new(&functions))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::surface::{Surface, Taken};

    #[derive(Clone, Debug, PartialEq)]
    enum Music {
        Play(String, f32, bool),
        Volume(f32),
        Pause(bool),
        Stop,
    }

    type Recorded = (Vec<(i32, u32, u32)>, Vec<i32>, Vec<i32>, bool);

    /// The bridge in memory: the assets of the fixture, and a record
    /// of every play, stop, unload and release.
    struct Fake {
        state: Mutex<FakeState>,
        /// Whether `stop_music` panics.
        panics: bool,
    }

    #[derive(Default)]
    struct FakeState {
        next_sound: i32,
        next_stream: i32,
        plays: Vec<(i32, u32, u32)>,
        stops: Vec<i32>,
        unloads: Vec<i32>,
        music: Vec<Music>,
        released: bool,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                state: Mutex::new(FakeState::default()),
                panics: false,
            }
        }

        fn music(&self) -> Vec<Music> {
            self.state.lock().unwrap().music.clone()
        }

        fn note(&self, music: Music) {
            self.state.lock().unwrap().music.push(music);
        }

        fn snapshot(&self) -> Recorded {
            let state = self.state.lock().unwrap();
            (
                state.plays.clone(),
                state.stops.clone(),
                state.unloads.clone(),
                state.released,
            )
        }
    }

    impl Ops for Fake {
        fn load(&self, name: &str) -> i32 {
            let mut state = self.state.lock().unwrap();
            match name {
                "silent.wav" => 900,
                "beep.wav" => {
                    state.next_sound += 1;
                    state.next_sound
                }
                "big.wav" => -2,
                "long.wav" => -4,
                "bad.wav" => -5,
                _ => -1,
            }
        }

        fn play(&self, sound_id: i32, volume: f32, rate: f32) -> i32 {
            let mut state = self.state.lock().unwrap();
            state
                .plays
                .push((sound_id, volume.to_bits(), rate.to_bits()));
            // The silent clip's plays never start, as with a pool
            // that has no free stream.
            if sound_id == 900 {
                return 0;
            }
            state.next_stream += 1;
            state.next_stream
        }

        fn stop(&self, stream_id: i32) {
            self.state.lock().unwrap().stops.push(stream_id);
        }

        fn unload(&self, sound_id: i32) {
            self.state.lock().unwrap().unloads.push(sound_id);
        }

        fn play_music(&self, name: &str, volume: f32, repeat: bool) -> i32 {
            match name {
                "theme.ogg" => {
                    self.note(Music::Play(name.into(), volume, repeat));
                    0
                }
                "big.ogg" => -2,
                "broken.ogg" => -3,
                _ => -1,
            }
        }

        fn music_volume(&self, volume: f32) {
            self.note(Music::Volume(volume));
        }

        fn pause_music(&self, paused: bool) {
            self.note(Music::Pause(paused));
        }

        fn stop_music(&self) {
            self.note(Music::Stop);
            assert!(!self.panics, "the bridge panics");
        }

        fn release(&self) {
            self.state.lock().unwrap().released = true;
        }
    }

    fn clip(id: u64) -> HostValue {
        HostValue::Resource(id)
    }

    fn play_args(id: u64, volume: f64, rate: f64) -> Vec<HostValue> {
        vec![clip(id), HostValue::Float(volume), HostValue::Float(rate)]
    }

    /// Runs `body` with the registry over `fake`, a caller by key,
    /// and the `Sound` itself for the drops a registry call cannot see.
    fn offered(body: impl FnOnce(&Sound<'_>, &Fake, &dyn Fn(&str, Vec<HostValue>) -> Call)) {
        let fake = Fake::new();
        let sound = Sound::new(&fake);
        sound.with_functions(|registry| {
            let call = |key: &str, args: Vec<HostValue>| {
                let function = registry
                    .functions()
                    .iter()
                    .find(|function| function.key == key)
                    .unwrap();
                (function.call)(args)
            };
            body(&sound, &fake, &call);
        });
    }

    #[test]
    fn the_caps_are_the_ones_sound_agc_names() {
        assert_eq!(
            (MAX_NAME, MAX_BYTES, MAX_MS, MAX_CLIPS, MAX_STREAMS),
            (256, 1024 * 1024, 10_000, 16, 8)
        );
    }

    #[test]
    fn loads_plays_and_stops() {
        offered(|sound, fake, call| {
            let loaded = call("Sound.load", vec![HostValue::String("beep.wav".into())]);
            assert_eq!(loaded, Ok(HostCall::Done(clip(0))));
            // Two plays of the one clip sound together.
            assert_eq!(
                call("Sound.play", play_args(0, 0.5, 1.0)),
                Ok(HostCall::Done(HostValue::Int(1)))
            );
            assert_eq!(
                call("Sound.play", play_args(0, 1.0, 2.0)),
                Ok(HostCall::Done(HostValue::Int(2)))
            );
            assert_eq!(
                call("Sound.stop", vec![HostValue::Int(1)]),
                Ok(HostCall::Done(HostValue::Void))
            );
            let (plays, stops, unloads, released) = fake.snapshot();
            assert_eq!(
                plays,
                [
                    (1, 0.5_f32.to_bits(), 1.0_f32.to_bits()),
                    (1, 1.0_f32.to_bits(), 2.0_f32.to_bits()),
                ]
            );
            assert_eq!(stops, [1]);
            assert_eq!(unloads, Vec::<i32>::new());
            assert!(!released);
            // Dropping the clip stops its other play and unloads it.
            sound.release(0);
            let (_, stops, unloads, _) = fake.snapshot();
            assert_eq!(stops, [1, 2]);
            assert_eq!(unloads, [1]);
            assert_eq!(call("Sound.play", play_args(0, 0.5, 1.0)), Err(ARGUMENTS));
        });
    }

    #[test]
    fn refusals_load_and_play_nothing() {
        offered(|_, fake, call| {
            for (name, want) in [
                ("missing.wav", NOT_THERE),
                ("big.wav", TOO_BIG),
                ("long.wav", TOO_LONG),
                ("bad.wav", NOT_SOUND),
            ] {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String(name.into())]),
                    Err(want),
                    "{name:?}"
                );
            }
            for name in [
                ".",
                "./a.wav",
                "a/./b.wav",
                "../up.wav",
                "/rooted.wav",
                "a//b.wav",
                "a\\b.wav",
                "trailing/",
            ] {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String(name.into())]),
                    Err(BAD_PATH),
                    "{name:?}"
                );
            }
            assert_eq!(
                call("Sound.load", vec![HostValue::String(String::new())]),
                Err(BAD_NAME)
            );
            assert_eq!(
                call(
                    "Sound.load",
                    vec![HostValue::String("n".repeat(MAX_NAME + 1))]
                ),
                Err(BAD_NAME)
            );
            assert_eq!(call("Sound.load", vec![]), Err(ARGUMENTS));
            // The silent clip loads, but its play never starts.
            assert_eq!(
                call("Sound.load", vec![HostValue::String("silent.wav".into())]),
                Ok(HostCall::Done(clip(0)))
            );
            assert_eq!(call("Sound.play", play_args(0, 0.5, 1.0)), Err(NO_STREAM));
            assert_eq!(call("Sound.play", play_args(9, 0.5, 1.0)), Err(ARGUMENTS));
            for volume in [-0.5, 1.5, f64::NAN] {
                assert_eq!(
                    call("Sound.play", play_args(0, volume, 1.0)),
                    Err(BAD_VOLUME),
                    "{volume:?}"
                );
            }
            for rate in [0.25, 2.5, f64::NAN] {
                assert_eq!(
                    call("Sound.play", play_args(0, 0.5, rate)),
                    Err(BAD_RATE),
                    "{rate:?}"
                );
            }
            assert_eq!(call("Sound.stop", vec![HostValue::Int(0)]), Err(ARGUMENTS));
            assert_eq!(call("Sound.stop", vec![HostValue::Int(-1)]), Err(ARGUMENTS));
            let (plays, stops, unloads, _) = fake.snapshot();
            assert_eq!(plays.len(), 1);
            assert_eq!(stops, Vec::<i32>::new());
            assert_eq!(unloads, Vec::<i32>::new());
        });
    }

    #[test]
    fn the_sixteenth_clip_loads_and_the_seventeenth_does_not() {
        offered(|_, _, call| {
            for want in 0..MAX_CLIPS as u64 {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                    Ok(HostCall::Done(clip(want)))
                );
            }
            assert_eq!(
                call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                Err(TOO_MANY_CLIPS)
            );
        });
    }

    #[test]
    fn only_the_newest_streams_are_tracked() {
        offered(|sound, fake, call| {
            assert_eq!(
                call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                Ok(HostCall::Done(clip(0)))
            );
            // Twelve plays of the one clip, none stopped: the
            // tracked set stays at the pool's eight newest streams.
            for stream in 1..=12_i64 {
                assert_eq!(
                    call("Sound.play", play_args(0, 0.5, 1.0)),
                    Ok(HostCall::Done(HostValue::Int(stream)))
                );
            }
            // Each play past the cap stopped the oldest tracked
            // stream (1 to 4) to make room.
            let (_, stops, _, _) = fake.snapshot();
            assert_eq!(stops, [1, 2, 3, 4]);
            sound.release(0);
            let (plays, stops, unloads, _) = fake.snapshot();
            assert_eq!(plays.len(), 12);
            // Dropping the clip then stops only the tracked newest
            // eight: each stream was stopped exactly once.
            assert_eq!(stops, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]);
            assert_eq!(unloads, [1]);
        });
    }

    #[test]
    fn a_long_stream_is_stopped_when_short_plays_evict_it() {
        offered(|sound, fake, call| {
            for id in [0_u64, 1] {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                    Ok(HostCall::Done(clip(id)))
                );
            }
            // One long play of the first clip, then eight short
            // plays of the second. The short ones end between the
            // calls, with no stop from the program: they free their
            // places in the pool but not in the tracked record.
            assert_eq!(
                call("Sound.play", play_args(0, 1.0, 1.0)),
                Ok(HostCall::Done(HostValue::Int(1)))
            );
            for stream in 2..=9_i64 {
                assert_eq!(
                    call("Sound.play", play_args(1, 0.5, 1.0)),
                    Ok(HostCall::Done(HostValue::Int(stream)))
                );
            }
            // The eighth short play is the ninth tracked stream:
            // making room for it stopped the long one, once.
            let (_, stops, unloads, _) = fake.snapshot();
            assert_eq!(stops, [1]);
            assert_eq!(unloads, Vec::<i32>::new());
            // Dropping the short clip stops its eight tracked
            // plays; dropping the long clip stops nothing more.
            sound.release(1);
            sound.release(0);
            let (_, stops, unloads, _) = fake.snapshot();
            assert_eq!(stops, [1, 2, 3, 4, 5, 6, 7, 8, 9]);
            assert_eq!(unloads, [2, 1]);
        });
    }

    fn music_args(name: &str, volume: f64, repeat: bool) -> Vec<HostValue> {
        vec![
            HostValue::String(name.into()),
            HostValue::Float(volume),
            HostValue::Bool(repeat),
        ]
    }

    #[test]
    fn music_refusals_leave_the_music_alone() {
        offered(|_, fake, call| {
            let long = "n".repeat(MAX_NAME + 1);
            for (name, volume, want) in [
                ("missing.ogg", 0.5, NOT_THERE),
                ("big.ogg", 0.5, MUSIC_TOO_BIG),
                ("broken.ogg", 0.5, FAILED),
                ("../up.ogg", 0.5, BAD_PATH),
                (long.as_str(), 0.5, BAD_NAME),
                ("theme.ogg", 1.5, BAD_VOLUME),
                ("theme.ogg", f64::NAN, BAD_VOLUME),
            ] {
                assert_eq!(
                    call("Sound.play_music", music_args(name, volume, true)),
                    Err(want),
                    "{name:?} {volume:?}"
                );
            }
            assert_eq!(
                call("Sound.music_volume", vec![HostValue::Float(-0.5)]),
                Err(BAD_VOLUME)
            );
            assert_eq!(fake.music(), []);
        });
    }

    #[test]
    fn music_takes_no_clip_and_no_stream() {
        offered(|_, fake, call| {
            for want in 0..MAX_CLIPS as u64 {
                assert_eq!(
                    call("Sound.load", vec![HostValue::String("beep.wav".into())]),
                    Ok(HostCall::Done(clip(want)))
                );
            }
            assert_eq!(
                call("Sound.play_music", music_args("theme.ogg", 0.5, true)),
                Ok(HostCall::Done(HostValue::Void))
            );
            for _ in 0..MAX_STREAMS {
                assert!(call("Sound.play", play_args(0, 0.5, 1.0)).is_ok());
            }
            let (_, stops, _, _) = fake.snapshot();
            assert_eq!(stops, Vec::<i32>::new());
            assert_eq!(fake.music(), [Music::Play("theme.ogg".into(), 0.5, true)]);
        });
    }

    #[test]
    fn child_vms_have_no_sound() {
        without_sound(|registry| {
            for function in registry.functions() {
                let args: Vec<HostValue> = function
                    .params
                    .iter()
                    .map(|param| match param {
                        HostType::Float => HostValue::Float(1.0),
                        HostType::Int => HostValue::Int(1),
                        HostType::Bool => HostValue::Bool(true),
                        HostType::Resource(_) => HostValue::Resource(0),
                        _ => HostValue::String(String::new()),
                    })
                    .collect();
                assert_eq!((function.call)(args), Err(NO_SOUND), "{}", function.key);
            }
        });
    }

    const PROGRAM: &[u8] = include_bytes!("../../../../fixtures/android/sound.agcb");

    /// Runs the fixture program over `fake`; `Err` when the VM panicked.
    fn run_fixture(fake: &Fake) -> std::thread::Result<(Result<(), String>, Vec<String>)> {
        let surface = std::sync::Arc::new(Surface::new());
        assert!(surface.begin(0));
        surface.resize(400.0, 800.0, 800.0);
        let log = std::sync::Arc::new(Mutex::new(Vec::new()));
        let result = std::thread::scope(|scope| {
            let ui_surface = std::sync::Arc::clone(&surface);
            scope.spawn(move || {
                while !matches!(ui_surface.take(), Taken::Ended) {
                    std::thread::yield_now();
                }
            });
            let out = std::sync::Arc::clone(&log);
            let running = || {
                crate::run::run(
                    PROGRAM,
                    surface.clone(),
                    None,
                    None,
                    Some(fake),
                    None,
                    None,
                    std::sync::Arc::new(move |line| out.lock().unwrap().push(line.to_string())),
                )
            };
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(running));
            surface.end();
            result
        })?;
        let lines = log.lock().unwrap().clone();
        Ok((result, lines))
    }

    #[test]
    fn a_panic_releases_the_sound() {
        let fake = Fake {
            panics: true,
            ..Fake::new()
        };
        assert!(run_fixture(&fake).is_err());
        let (_, _, unloads, released) = fake.snapshot();
        assert_eq!(unloads, [1, 2]);
        assert!(released);
    }

    #[test]
    fn the_fixture_program_runs_over_the_bridge() {
        let fake = Fake::new();
        let (result, lines) = run_fixture(&fake).unwrap();
        assert_eq!(result, Ok(()));
        assert_eq!(lines, ["streams 1 2", "reloaded", "3"]);
        assert_eq!(
            fake.music(),
            [
                Music::Play("theme.ogg".into(), 0.5, true),
                Music::Volume(0.25),
                Music::Pause(true),
                Music::Pause(false),
                Music::Play("theme.ogg".into(), 1.0, false),
                Music::Stop,
            ]
        );
        let (plays, stops, unloads, released) = fake.snapshot();
        assert_eq!(
            plays,
            [
                (1, 0.5_f32.to_bits(), 1.0_f32.to_bits()),
                (1, 1.0_f32.to_bits(), 2.0_f32.to_bits()),
                (2, 0.25_f32.to_bits(), 0.5_f32.to_bits()),
            ]
        );
        // The second stop of stream 1 reaches the pool (a no-op
        // there); dropping the first clip stops stream 2, and the
        // end of the run stops stream 3 and releases the pool.
        assert_eq!(stops, [1, 1, 2, 3]);
        assert_eq!(unloads, [1, 2]);
        assert!(released);
    }
}
