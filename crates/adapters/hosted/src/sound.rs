//! The `Sound` host module (`boards/android/sound.agc`) on any target: short
//! clips loaded from bundled assets and played through the `Ops` bridge that an
//! adapter answers, as `Sound.java` with a `SoundPool` or `page/sound.js`. Every
//! call is charged to the limits of `sound.agc` before the bridge is touched, so
//! past a limit nothing is loaded or played. An adapter whose files answer at
//! once uses `Sound::calls`; one that has to wait has only a `Player`, parks the
//! two calls that read a file with `Sound::calls_with`, and ends them later with `loaded` and
//! `music_asked`.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};

use micro_ports::{HostCall, HostFunction, HostRegistry, HostReturn, HostType, HostValue};

use crate::asset::path;
use crate::heap;

/// The longest asset a clip may be loaded from, in bytes. The bridge
/// charges it, and the next two.
pub const MAX_BYTES: usize = 1024 * 1024;
/// The longest clip, in milliseconds.
pub const MAX_MS: i64 = 10_000;
/// The longest asset of a music track, in bytes.
pub const MAX_MUSIC: usize = 8 * 1024 * 1024;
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

/// The bridge to what sounds, apart from the two calls that read a file.
/// `play` gives the pool's stream id (above 0), or 0 when the play did not
/// start.
pub trait Player {
    fn play(&self, sound_id: i32, volume: f32, rate: f32) -> i32;
    fn stop(&self, stream_id: i32);
    fn unload(&self, sound_id: i32);
    fn music_volume(&self, volume: f32);
    fn pause_music(&self, paused: bool);
    fn stop_music(&self);
    /// Releases the pool itself and the music, once the program is over.
    fn release(&self);
}

/// The bridge of an adapter whose files answer at once. `load` gives the pool's sound id (above 0), or
/// -1 when there is no asset under `name`, -2 past the byte cap, -4
/// past the duration cap, -5 when the asset is not a playable sound
/// and -3 for any other failure.
pub trait Ops: Player {
    fn load(&self, name: &str) -> i32;
    /// Asks for the track and returns: 0, or -1, -2 or -3 as `load`.
    fn play_music(&self, name: &str, volume: f32, repeat: bool) -> i32;
}

pub const ARGUMENTS: &str = "unexpected arguments";
pub const TOO_MANY_CLIPS: &str = "at most 16 clips may be loaded at a time";
pub const NOT_THERE: &str = "there is no bundled asset under that name";
pub const TOO_BIG: &str = "a clip is at most 1 MiB";
pub const MUSIC_TOO_BIG: &str = "a music track is at most 8 MiB";
pub const TOO_LONG: &str = "a clip is at most 10 seconds";
pub const NOT_SOUND: &str = "that asset is not a sound the phone can play";
pub const FAILED: &str = "the sound could not do that";
pub const NO_SOUND: &str = "only the first VM has sound";
pub const BAD_VOLUME: &str = "volume is 0.0 to 1.0";
pub const BAD_RATE: &str = "rate is 0.5 to 2.0";
pub const NO_STREAM: &str = "the clip did not start playing";

pub type Call = Result<HostCall, &'static str>;
type Handler<'a> = dyn Fn(Vec<HostValue>) -> Call + 'a;

#[derive(Default)]
struct State {
    /// The clips the program holds, by the id it sees them under:
    /// the pool's sound id for each.
    clips: BTreeMap<u32, i32>,
    /// The newest `MAX_STREAMS` plays, oldest first: the stream id
    /// and the clip it plays.
    streams: VecDeque<(i32, u32)>,
    next_clip: u32,
    /// The loads that were asked and have no answer, which count as clips.
    loading: usize,
}

fn done(value: HostValue) -> Call {
    Ok(HostCall::Done(value))
}

/// `P` is `Ops` where the files answer at once.
pub struct Sound<'a, P: Player + ?Sized = dyn Ops + 'a> {
    player: &'a P,
    state: RefCell<State>,
}

impl<'a> Sound<'a> {
    pub fn new(ops: &'a dyn Ops) -> Self {
        Self::with_player(ops)
    }

    /// The calls, over a bridge that answers each one at once.
    pub fn calls(&self) -> Calls<'_> {
        self.calls_with(
            |name| {
                let sound_id = heap::host_io(|| self.player.load(name));
                self.loaded(sound_id).map(HostCall::Done)
            },
            |name, volume, repeat| {
                let answer = heap::host_io(|| self.player.play_music(name, volume, repeat));
                music_asked(answer).map(HostCall::Done)
            },
        )
    }

    /// Runs `body` with the registry of the module; the VM that uses
    /// it lives inside `body`.
    pub fn with_functions<R>(&self, body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
        body(HostRegistry::new(&self.calls().functions()))
    }
}

impl<'a, P: Player + ?Sized> Sound<'a, P> {
    /// For an adapter that parks the two calls that read a file.
    pub fn with_player(player: &'a P) -> Self {
        Self {
            player,
            state: RefCell::default(),
        }
    }

    fn load(&self, args: &[HostValue], ask: impl Fn(&str) -> Call) -> Call {
        let [HostValue::String(name)] = args else {
            return Err(ARGUMENTS);
        };
        path(name)?;
        {
            let mut state = self.state.borrow_mut();
            if state.clips.len() + state.loading >= MAX_CLIPS {
                return Err(TOO_MANY_CLIPS);
            }
            state.loading += 1;
        }
        ask(name)
    }

    /// What `load` returns, for an answer as that of `Ops::load`. Each load that
    /// was asked has one, also when nobody waits for it any more: `release`
    /// then takes its clip.
    pub fn loaded(&self, sound_id: i32) -> Result<HostValue, &'static str> {
        let mut state = self.state.borrow_mut();
        state.loading = state.loading.saturating_sub(1);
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
        Ok(HostValue::Resource(id.into()))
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
        let stream_id = heap::host_io(|| self.player.play(sound_id, *volume as f32, *rate as f32));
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
                heap::host_io(|| self.player.stop(oldest));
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
        heap::host_io(|| self.player.stop(stream_id));
        self.state
            .borrow_mut()
            .streams
            .retain(|(id, _)| *id != stream_id);
        done(HostValue::Void)
    }

    fn play_music(&self, args: &[HostValue], ask: impl Fn(&str, f32, bool) -> Call) -> Call {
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
        ask(name, *volume as f32, *repeat)
    }

    fn music_volume(&self, args: &[HostValue]) -> Call {
        let [HostValue::Float(volume)] = args else {
            return Err(ARGUMENTS);
        };
        if !(0.0..=1.0).contains(volume) {
            return Err(BAD_VOLUME);
        }
        heap::host_io(|| self.player.music_volume(*volume as f32));
        done(HostValue::Void)
    }

    fn pause_music(&self, args: &[HostValue], paused: bool) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        heap::host_io(|| self.player.pause_music(paused));
        done(HostValue::Void)
    }

    fn stop_music(&self, args: &[HostValue]) -> Call {
        if !args.is_empty() {
            return Err(ARGUMENTS);
        }
        heap::host_io(|| self.player.stop_music());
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
            heap::host_io(|| self.player.stop(stream_id));
        }
        heap::host_io(|| self.player.unload(sound_id));
    }

    /// The calls, with `load` and `play_music` for what is within the limits.
    pub fn calls_with<'c>(
        &'c self,
        load: impl Fn(&str) -> Call + 'c,
        play_music: impl Fn(&str, f32, bool) -> Call + 'c,
    ) -> Calls<'c> {
        Calls([
            Box::new(move |args| self.load(&args, &load)),
            Box::new(|args| self.play(&args)),
            Box::new(|args| self.stop(&args)),
            Box::new(move |args| self.play_music(&args, &play_music)),
            Box::new(|args| self.music_volume(&args)),
            Box::new(|args| self.pause_music(&args, true)),
            Box::new(|args| self.pause_music(&args, false)),
            Box::new(|args| self.stop_music(&args)),
        ])
    }
}

/// A drop, so that the sound also ends when the VM panics.
impl<P: Player + ?Sized> Drop for Sound<'_, P> {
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
        heap::host_io(|| self.player.release());
    }
}

/// What `play_music` returns, for an answer as that of `Ops::play_music`.
pub fn music_asked(answer: i32) -> Result<HostValue, &'static str> {
    match answer {
        0 => Ok(HostValue::Void),
        -1 => Err(NOT_THERE),
        -2 => Err(MUSIC_TOO_BIG),
        _ => Err(FAILED),
    }
}

/// What the functions of a `Sound` do.
pub struct Calls<'a>([Box<Handler<'a>>; 8]);

impl Calls<'_> {
    /// They all fail, for child VMs.
    pub fn without_sound() -> Self {
        Self(std::array::from_fn(|_| {
            Box::new(|_: Vec<HostValue>| Err(NO_SOUND)) as _
        }))
    }

    pub fn functions(&self) -> [HostFunction<'_>; 8] {
        use HostType::{Bool, Float, Int, String, Void};
        const CLIP: HostType = HostType::Resource(CLIP_RESOURCE);
        let [
            load,
            play,
            stop,
            play_music,
            volume,
            pause,
            resume,
            stop_music,
        ] = self.0.each_ref().map(|call| &**call);
        let function = |key, params, returns, call| HostFunction {
            key,
            params,
            returns: HostReturn::Value(returns),
            call,
        };
        [
            function("Sound.load", &[String], CLIP, load),
            function("Sound.play", &[CLIP, Float, Float], Int, play),
            function("Sound.stop", &[Int], Void, stop),
            function("Sound.play_music", &[String, Float, Bool], Void, play_music),
            function("Sound.music_volume", &[Float], Void, volume),
            function("Sound.pause_music", &[], Void, pause),
            function("Sound.resume_music", &[], Void, resume),
            function("Sound.stop_music", &[], Void, stop_music),
        ]
    }
}

/// Runs `body` with a `Sound` registry whose calls all fail, for
/// child VMs.
pub fn without_sound<R>(body: impl FnOnce(HostRegistry<'_>) -> R) -> R {
    body(HostRegistry::new(&Calls::without_sound().functions()))
}
