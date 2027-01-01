//! The native methods of `Native.java`. They take numbers and direct
//! buffers only.

use std::ffi::{c_char, c_void};
use std::sync::OnceLock;
use std::{panic, ptr, slice};

use micro_hosted::phone::Ops as PhoneOps;
use micro_hosted::sound::{Ops as SoundOps, Player};
use micro_hosted::store::{Op as StoreOp, Ops as StoreOps};

use crate::canvas::Pictures;
use crate::frame::MAX_WORDS;
use crate::gamepad::{Has, Pads};
use crate::letters::Measure;
use crate::net::{Bridge, Op, Sockets};
use crate::run::{failure_frame, run};
use crate::surface::{Event, Surface, Taken, Widget};

static SURFACE: Surface = Surface::new();

type Env = *const *const *const c_void;
type Object = *mut c_void;

// The indices are from the JNI function table. The bridge and its local
// references live only on the Java thread inside Native.run.
macro_rules! jni {
    ($env:expr, $index:literal, $signature:ty) => {
        std::mem::transmute::<*const c_void, $signature>(*(*$env).add($index))
    };
}

struct JavaSockets {
    env: Env,
    object: Object,
    exchange: Object,
    finish: Object,
}

#[repr(C)]
#[derive(Clone, Copy)]
union Argument {
    int: i32,
    long: i64,
    float: f32,
    object: Object,
}

impl JavaSockets {
    unsafe fn new(env: Env, object: Object) -> Self {
        unsafe {
            type GetClass = unsafe extern "system" fn(Env, Object) -> Object;
            type GetMethod =
                unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> Object;
            let class = jni!(env, 31, GetClass)(env, object);
            let signature = c"(IJJLjava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I";
            let exchange =
                jni!(env, 33, GetMethod)(env, class, c"exchange".as_ptr(), signature.as_ptr());
            let finish = jni!(env, 33, GetMethod)(env, class, c"finish".as_ptr(), c"()V".as_ptr());
            Self {
                env,
                object,
                exchange,
                finish,
            }
        }
    }
}

impl Bridge for JavaSockets {
    fn finish(&self) {
        unsafe {
            type Call = unsafe extern "system" fn(Env, Object, Object, *const Argument);
            jni!(self.env, 63, Call)(self.env, self.object, self.finish, ptr::null());
        }
    }

    fn call(&self, op: Op, id: u64, arg: u64, input: &[u8], output: &mut [u8]) -> i32 {
        let env = self.env;
        // Java uses the buffers only during exchange, and only reads input.
        unsafe {
            type Direct = unsafe extern "system" fn(Env, Object, i64) -> Object;
            type Call = unsafe extern "system" fn(Env, Object, Object, *const Argument) -> i32;
            let direct = jni!(env, 229, Direct);
            let delete = jni!(env, 23, unsafe extern "system" fn(Env, Object));
            let check = jni!(env, 228, unsafe extern "system" fn(Env) -> u8);
            let clear = jni!(env, 17, unsafe extern "system" fn(Env));
            let call = jni!(env, 51, Call);
            let from = if input.is_empty() {
                ptr::null_mut()
            } else {
                direct(env, input.as_ptr().cast_mut().cast(), input.len() as i64)
            };
            let to = if output.is_empty() || (!input.is_empty() && from.is_null()) {
                ptr::null_mut()
            } else {
                direct(env, output.as_mut_ptr().cast(), output.len() as i64)
            };
            let mut answer = -6;
            if matches!(op, Op::Close) && check(env) != 0 {
                clear(env);
            }
            if matches!(op, Op::Close) || !to.is_null() && (input.is_empty() || !from.is_null()) {
                let args = [
                    Argument { int: op as i32 },
                    Argument { long: id as i64 },
                    Argument { long: arg as i64 },
                    Argument { object: from },
                    Argument { object: to },
                ];
                answer = call(env, self.object, self.exchange, args.as_ptr());
            }
            if check(env) != 0 {
                clear(env);
                output.fill(0);
                answer = -6;
            }
            delete(env, from);
            delete(env, to);
            answer
        }
    }
}

struct JavaStore {
    env: Env,
    object: Object,
    exchange: Object,
}

impl JavaStore {
    // SAFETY: as `JavaSockets::new`, for `Store.exchange`.
    unsafe fn new(env: Env, object: Object) -> Self {
        unsafe {
            type GetClass = unsafe extern "system" fn(Env, Object) -> Object;
            type GetMethod =
                unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> Object;
            let class = jni!(env, 31, GetClass)(env, object);
            let signature = c"(ILjava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I";
            let exchange =
                jni!(env, 33, GetMethod)(env, class, c"exchange".as_ptr(), signature.as_ptr());
            Self {
                env,
                object,
                exchange,
            }
        }
    }
}

impl StoreOps for JavaStore {
    fn call(&self, op: StoreOp, name: &str, value: &[u8], out: &mut [u8]) -> i32 {
        // Java sees the name length, the name and then the value, and
        // uses the buffers only during exchange.
        let mut input = Vec::with_capacity(4 + name.len() + value.len());
        input.extend_from_slice(&(name.len() as u32).to_le_bytes());
        input.extend_from_slice(name.as_bytes());
        input.extend_from_slice(value);
        let env = self.env;
        // SAFETY: in and out stay alive until the call returns.
        unsafe {
            type Direct = unsafe extern "system" fn(Env, Object, i64) -> Object;
            type Call = unsafe extern "system" fn(Env, Object, Object, *const Argument) -> i32;
            let direct = jni!(env, 229, Direct);
            let delete = jni!(env, 23, unsafe extern "system" fn(Env, Object));
            let check = jni!(env, 228, unsafe extern "system" fn(Env) -> u8);
            let clear = jni!(env, 17, unsafe extern "system" fn(Env));
            let from = direct(env, input.as_mut_ptr().cast(), input.len() as i64);
            // As in `JavaSockets::call`: a failed input buffer leaves an
            // exception pending, and no other JNI call may follow it.
            let to = if out.is_empty() || from.is_null() {
                ptr::null_mut()
            } else {
                direct(env, out.as_mut_ptr().cast(), out.len() as i64)
            };
            let mut answer = -3;
            if !from.is_null() && (out.is_empty() || !to.is_null()) {
                let args = [
                    Argument { int: op as i32 },
                    Argument { object: from },
                    Argument { object: to },
                ];
                answer = jni!(env, 51, Call)(env, self.object, self.exchange, args.as_ptr());
            }
            if check(env) != 0 {
                clear(env);
                answer = -3;
            }
            delete(env, from);
            delete(env, to);
            answer
        }
    }
}

struct JavaSound {
    env: Env,
    object: Object,
    load: Object,
    play: Object,
    stop: Object,
    unload: Object,
    play_music: Object,
    music_volume: Object,
    pause_music: Object,
    stop_music: Object,
    release: Object,
}

impl JavaSound {
    // SAFETY: as `JavaStore::new`, for the methods of `Sound.java`.
    unsafe fn new(env: Env, object: Object) -> Self {
        unsafe {
            type GetClass = unsafe extern "system" fn(Env, Object) -> Object;
            type GetMethod =
                unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> Object;
            let class = jni!(env, 31, GetClass)(env, object);
            let load = jni!(env, 33, GetMethod)(
                env,
                class,
                c"load".as_ptr(),
                c"(Ljava/nio/ByteBuffer;)I".as_ptr(),
            );
            let play = jni!(env, 33, GetMethod)(env, class, c"play".as_ptr(), c"(IFF)I".as_ptr());
            let stop = jni!(env, 33, GetMethod)(env, class, c"stop".as_ptr(), c"(I)V".as_ptr());
            let unload = jni!(env, 33, GetMethod)(env, class, c"unload".as_ptr(), c"(I)V".as_ptr());
            let play_music = jni!(env, 33, GetMethod)(
                env,
                class,
                c"playMusic".as_ptr(),
                c"(Ljava/nio/ByteBuffer;FI)I".as_ptr(),
            );
            let music_volume =
                jni!(env, 33, GetMethod)(env, class, c"musicVolume".as_ptr(), c"(F)V".as_ptr());
            let pause_music =
                jni!(env, 33, GetMethod)(env, class, c"pauseMusic".as_ptr(), c"(I)V".as_ptr());
            let stop_music =
                jni!(env, 33, GetMethod)(env, class, c"stopMusic".as_ptr(), c"()V".as_ptr());
            let release =
                jni!(env, 33, GetMethod)(env, class, c"release".as_ptr(), c"()V".as_ptr());
            Self {
                env,
                object,
                load,
                play,
                stop,
                unload,
                play_music,
                music_volume,
                pause_music,
                stop_music,
                release,
            }
        }
    }

    fn call_int(&self, method: Object, args: &[Argument], fallback: i32) -> i32 {
        answer_of(self.env, self.object, method, args, fallback)
    }

    fn call_void(&self, method: Object, args: &[Argument]) {
        let env = self.env;
        // SAFETY: as `call_int`; a failure here only drops the call.
        unsafe {
            type Call = unsafe extern "system" fn(Env, Object, Object, *const Argument);
            type Check = unsafe extern "system" fn(Env) -> u8;
            type Clear = unsafe extern "system" fn(Env);
            jni!(env, 63, Call)(env, self.object, method, args.as_ptr());
            if jni!(env, 228, Check)(env) != 0 {
                jni!(env, 17, Clear)(env);
            }
        }
    }

    /// Calls a method that takes a name first, then `rest`.
    fn call_named(&self, method: Object, name: &str, rest: &[Argument]) -> i32 {
        // Java sees a little-endian name length, then the name, and
        // uses the buffer only during the call.
        let mut input = Vec::with_capacity(4 + name.len());
        input.extend_from_slice(&(name.len() as u32).to_le_bytes());
        input.extend_from_slice(name.as_bytes());
        let env = self.env;
        // SAFETY: in stays alive until the call returns.
        unsafe {
            type Direct = unsafe extern "system" fn(Env, Object, i64) -> Object;
            type Delete = unsafe extern "system" fn(Env, Object);
            type Check = unsafe extern "system" fn(Env) -> u8;
            type Clear = unsafe extern "system" fn(Env);
            let direct = jni!(env, 229, Direct);
            let from = direct(env, input.as_mut_ptr().cast(), input.len() as i64);
            let mut answer = -3;
            if !from.is_null() {
                let mut args = vec![Argument { object: from }];
                args.extend_from_slice(rest);
                answer = self.call_int(method, &args, -3);
            } else if jni!(env, 228, Check)(env) != 0 {
                jni!(env, 17, Clear)(env);
            }
            jni!(env, 23, Delete)(env, from);
            answer
        }
    }
}

impl Player for JavaSound {
    fn play(&self, sound_id: i32, volume: f32, rate: f32) -> i32 {
        let args = [
            Argument { int: sound_id },
            Argument { float: volume },
            Argument { float: rate },
        ];
        self.call_int(self.play, &args, 0)
    }

    fn stop(&self, stream_id: i32) {
        self.call_void(self.stop, &[Argument { int: stream_id }]);
    }

    fn unload(&self, sound_id: i32) {
        self.call_void(self.unload, &[Argument { int: sound_id }]);
    }

    fn music_volume(&self, volume: f32) {
        self.call_void(self.music_volume, &[Argument { float: volume }]);
    }

    fn pause_music(&self, paused: bool) {
        self.call_void(self.pause_music, &[Argument { int: paused.into() }]);
    }

    fn stop_music(&self) {
        self.call_void(self.stop_music, &[]);
    }

    fn release(&self) {
        self.call_void(self.release, &[]);
    }
}

impl SoundOps for JavaSound {
    fn load(&self, name: &str) -> i32 {
        self.call_named(self.load, name, &[])
    }

    fn play_music(&self, name: &str, volume: f32, repeat: bool) -> i32 {
        let rest = [Argument { float: volume }, Argument { int: repeat.into() }];
        self.call_named(self.play_music, name, &rest)
    }
}

struct JavaPictures {
    env: Env,
    object: Object,
    bounds: Object,
    pixels: Object,
}

impl JavaPictures {
    // SAFETY: as `JavaStore::new`, for the methods of `Pictures.java`.
    unsafe fn new(env: Env, object: Object) -> Self {
        unsafe {
            type GetClass = unsafe extern "system" fn(Env, Object) -> Object;
            type GetMethod =
                unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> Object;
            let class = jni!(env, 31, GetClass)(env, object);
            let bounds = jni!(env, 33, GetMethod)(
                env,
                class,
                c"bounds".as_ptr(),
                c"(Ljava/nio/ByteBuffer;)I".as_ptr(),
            );
            let pixels = jni!(env, 33, GetMethod)(
                env,
                class,
                c"pixels".as_ptr(),
                c"(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)I".as_ptr(),
            );
            Self {
                env,
                object,
                bounds,
                pixels,
            }
        }
    }

    fn named(name: &str) -> Vec<u8> {
        // Java sees a little-endian name length, then the name, and
        // uses the buffer only during the call.
        let mut input = Vec::with_capacity(4 + name.len());
        input.extend_from_slice(&(name.len() as u32).to_le_bytes());
        input.extend_from_slice(name.as_bytes());
        input
    }
}

impl Pictures for JavaPictures {
    fn bounds(&self, name: &str) -> i32 {
        let mut input = Self::named(name);
        let env = self.env;
        // SAFETY: in stays alive until the call returns.
        unsafe {
            type Direct = unsafe extern "system" fn(Env, Object, i64) -> Object;
            type Delete = unsafe extern "system" fn(Env, Object);
            type Check = unsafe extern "system" fn(Env) -> u8;
            type Clear = unsafe extern "system" fn(Env);
            let direct = jni!(env, 229, Direct);
            let from = direct(env, input.as_mut_ptr().cast(), input.len() as i64);
            let mut answer = -3;
            if !from.is_null() {
                let args = [Argument { object: from }];
                answer = self.call(self.bounds, &args, -3);
            } else if jni!(env, 228, Check)(env) != 0 {
                jni!(env, 17, Clear)(env);
            }
            jni!(env, 23, Delete)(env, from);
            answer
        }
    }

    fn pixels(&self, name: &str, out: &mut [u32]) -> i32 {
        let mut input = Self::named(name);
        let env = self.env;
        // SAFETY: in and out stay alive until the call returns.
        unsafe {
            type Direct = unsafe extern "system" fn(Env, Object, i64) -> Object;
            type Delete = unsafe extern "system" fn(Env, Object);
            type Check = unsafe extern "system" fn(Env) -> u8;
            type Clear = unsafe extern "system" fn(Env);
            let direct = jni!(env, 229, Direct);
            let from = direct(env, input.as_mut_ptr().cast(), input.len() as i64);
            let to = if from.is_null() {
                ptr::null_mut()
            } else {
                direct(env, out.as_mut_ptr().cast(), (out.len() * 4) as i64)
            };
            let mut answer = -3;
            if !from.is_null() && !to.is_null() {
                let args = [Argument { object: from }, Argument { object: to }];
                answer = self.call(self.pixels, &args, -3);
            } else if jni!(env, 228, Check)(env) != 0 {
                jni!(env, 17, Clear)(env);
            }
            jni!(env, 23, Delete)(env, from);
            jni!(env, 23, Delete)(env, to);
            answer
        }
    }
}

impl JavaPictures {
    fn call(&self, method: Object, args: &[Argument], fallback: i32) -> i32 {
        answer_of(self.env, self.object, method, args, fallback)
    }
}

/// What a method with an `int` answers, or `fallback` when it threw.
fn answer_of(env: Env, object: Object, method: Object, args: &[Argument], fallback: i32) -> i32 {
    // SAFETY: the arguments live until the call returns, and no
    // exception is left pending when the answer is taken.
    unsafe {
        type Call = unsafe extern "system" fn(Env, Object, Object, *const Argument) -> i32;
        type Check = unsafe extern "system" fn(Env) -> u8;
        type Clear = unsafe extern "system" fn(Env);
        let answer = jni!(env, 51, Call)(env, object, method, args.as_ptr());
        if jni!(env, 228, Check)(env) != 0 {
            jni!(env, 17, Clear)(env);
            return fallback;
        }
        answer
    }
}

/// A direct buffer over `bytes`, or null (with the exception cleared)
/// when the phone could not make one.
fn direct(env: Env, bytes: &mut [u8]) -> Object {
    // SAFETY: the buffer is used only during the call that follows.
    unsafe {
        type Direct = unsafe extern "system" fn(Env, Object, i64) -> Object;
        type Check = unsafe extern "system" fn(Env) -> u8;
        type Clear = unsafe extern "system" fn(Env);
        let buffer = jni!(env, 229, Direct)(env, bytes.as_mut_ptr().cast(), bytes.len() as i64);
        if buffer.is_null() && jni!(env, 228, Check)(env) != 0 {
            jni!(env, 17, Clear)(env);
        }
        buffer
    }
}

fn delete(env: Env, buffer: Object) {
    // SAFETY: `buffer` is a local reference of this thread (or null).
    unsafe {
        type Delete = unsafe extern "system" fn(Env, Object);
        jni!(env, 23, Delete)(env, buffer);
    }
}

/// `Letters.java`, for the render thread, which Java did not start.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
struct JavaLetters {
    machine: Env,
    object: Object,
    measure: Object,
    pixels: Object,
}

// SAFETY: the machine is that of the process, the reference is a global one,
// and only the render thread calls its methods.
unsafe impl Send for JavaLetters {}
// SAFETY: as above.
unsafe impl Sync for JavaLetters {}

static LETTERS: OnceLock<Option<JavaLetters>> = OnceLock::new();

#[cfg_attr(not(target_os = "android"), allow(dead_code))]
impl JavaLetters {
    // SAFETY: `object` is a `Letters` of the calling Java thread.
    unsafe fn new(env: Env, object: Object) -> Option<Self> {
        // SAFETY: as this function.
        unsafe {
            type GetClass = unsafe extern "system" fn(Env, Object) -> Object;
            type GetMethod =
                unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> Object;
            type GetMachine = unsafe extern "system" fn(Env, *mut Env) -> i32;
            type Global = unsafe extern "system" fn(Env, Object) -> Object;
            let class = jni!(env, 31, GetClass)(env, object);
            let measure = c"(Ljava/nio/ByteBuffer;FILjava/nio/ByteBuffer;)I";
            let measure =
                jni!(env, 33, GetMethod)(env, class, c"measure".as_ptr(), measure.as_ptr());
            let pixels = c"(Ljava/nio/ByteBuffer;)I";
            let pixels = jni!(env, 33, GetMethod)(env, class, c"pixels".as_ptr(), pixels.as_ptr());
            let mut machine = ptr::null();
            if jni!(env, 219, GetMachine)(env, &mut machine) != 0 {
                return None;
            }
            Some(Self {
                machine,
                object: jni!(env, 21, Global)(env, object),
                measure,
                pixels,
            })
        }
    }
}

/// `Letters.java` on this thread, which leaves Java when it drops.
struct Pen {
    env: Env,
    java: &'static JavaLetters,
}

/// `None` when Java gave no `Letters`, or takes no other thread.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn pen() -> Option<Box<dyn crate::letters::Pen>> {
    #[repr(C)]
    struct Thread {
        version: i32,
        name: *const c_char,
        group: Object,
    }
    type Attach = unsafe extern "system" fn(Env, *mut Env, *const Thread) -> i32;
    let java = LETTERS.get()?.as_ref()?;
    // With no name, Java gives the thread one of its own.
    let thread = Thread {
        version: 0x0001_0006,
        name: c"agentica-vulkan".as_ptr(),
        group: ptr::null_mut(),
    };
    let mut env = ptr::null();
    // SAFETY: the machine lives as long as the process.
    let attached = unsafe { jni!(java.machine, 4, Attach)(java.machine, &mut env, &thread) };
    (attached == 0).then(|| Box::new(Pen { env, java }) as _)
}

impl Drop for Pen {
    fn drop(&mut self) {
        type Detach = unsafe extern "system" fn(Env) -> i32;
        let machine = self.java.machine;
        // SAFETY: `pen` attached this thread, and `env` goes with this.
        unsafe { jni!(machine, 5, Detach)(machine) };
    }
}

impl crate::letters::Pen for Pen {
    fn measure(&self, text: &str, size: f32, color: u32) -> Option<Measure> {
        let mut text = text.as_bytes().to_vec();
        let mut out = [0; 20];
        let from = direct(self.env, &mut text);
        let to = direct(self.env, &mut out);
        let mut answer = -1;
        if !from.is_null() && !to.is_null() {
            let args = [
                Argument { object: from },
                // `CallIntMethodA` takes a float as it is.
                Argument { float: size },
                Argument { int: color as i32 },
                Argument { object: to },
            ];
            answer = answer_of(self.env, self.java.object, self.java.measure, &args, -1);
        }
        delete(self.env, from);
        delete(self.env, to);
        let word = |at: usize| i32::from_ne_bytes([out[at], out[at + 1], out[at + 2], out[at + 3]]);
        (answer == 0).then_some(Measure {
            left: word(0),
            top: word(4),
            width: usize::try_from(word(8)).ok()?,
            height: usize::try_from(word(12)).ok()?,
            advance: f32::from_bits(word(16) as u32),
        })
    }

    fn pixels(&self, out: &mut [u32]) -> bool {
        let length = size_of_val(out);
        // SAFETY: any bytes are pixels, and `out` is not used meanwhile.
        let bytes = unsafe { slice::from_raw_parts_mut(out.as_mut_ptr().cast::<u8>(), length) };
        let to = direct(self.env, bytes);
        let mut answer = -1;
        if !to.is_null() {
            let args = [Argument { object: to }];
            answer = answer_of(self.env, self.java.object, self.java.pixels, &args, -1);
        }
        delete(self.env, to);
        answer == 0
    }
}

struct JavaExtras {
    env: Env,
    object: Object,
    open_url: Object,
    share_text: Object,
    clipboard_set: Object,
    clipboard_get: Object,
    language: Object,
    vibrate: Object,
    sensors: Object,
    release: Object,
}

impl JavaExtras {
    // SAFETY: as `JavaSound::new`, for the methods of `Extras.java`.
    unsafe fn new(env: Env, object: Object) -> Self {
        unsafe {
            type GetClass = unsafe extern "system" fn(Env, Object) -> Object;
            type GetMethod =
                unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> Object;
            let class = jni!(env, 31, GetClass)(env, object);
            let text = c"(Ljava/nio/ByteBuffer;)V";
            let open_url = jni!(env, 33, GetMethod)(env, class, c"openUrl".as_ptr(), text.as_ptr());
            let share_text =
                jni!(env, 33, GetMethod)(env, class, c"shareText".as_ptr(), text.as_ptr());
            let clipboard_set =
                jni!(env, 33, GetMethod)(env, class, c"clipboardSet".as_ptr(), text.as_ptr());
            let clipboard_get = jni!(env, 33, GetMethod)(
                env,
                class,
                c"clipboardGet".as_ptr(),
                c"(Ljava/nio/ByteBuffer;)I".as_ptr(),
            );
            let language = jni!(env, 33, GetMethod)(
                env,
                class,
                c"language".as_ptr(),
                c"(Ljava/nio/ByteBuffer;)I".as_ptr(),
            );
            let vibrate =
                jni!(env, 33, GetMethod)(env, class, c"vibrate".as_ptr(), c"(J)V".as_ptr());
            let sensors =
                jni!(env, 33, GetMethod)(env, class, c"sensors".as_ptr(), c"(I)V".as_ptr());
            let release =
                jni!(env, 33, GetMethod)(env, class, c"release".as_ptr(), c"()V".as_ptr());
            Self {
                env,
                object,
                open_url,
                share_text,
                clipboard_set,
                clipboard_get,
                language,
                vibrate,
                sensors,
                release,
            }
        }
    }

    fn call_void(&self, method: Object, args: &[Argument]) {
        let env = self.env;
        // SAFETY: as `JavaSound::call_void`.
        unsafe {
            type Call = unsafe extern "system" fn(Env, Object, Object, *const Argument);
            type Check = unsafe extern "system" fn(Env) -> u8;
            type Clear = unsafe extern "system" fn(Env);
            jni!(env, 63, Call)(env, self.object, method, args.as_ptr());
            if jni!(env, 228, Check)(env) != 0 {
                jni!(env, 17, Clear)(env);
            }
        }
    }

    fn call_read(&self, method: Object, out: &mut [u8]) -> i32 {
        let buffer = direct(self.env, out);
        let mut answer = -1;
        if !buffer.is_null() {
            let args = [Argument { object: buffer }];
            answer = answer_of(self.env, self.object, method, &args, -1);
        }
        delete(self.env, buffer);
        answer
    }

    fn call_text(&self, method: Object, text: &str) {
        let mut bytes = text.as_bytes().to_vec();
        let buffer = direct(self.env, &mut bytes);
        if !buffer.is_null() {
            self.call_void(method, &[Argument { object: buffer }]);
        }
        delete(self.env, buffer);
    }
}

impl PhoneOps for JavaExtras {
    fn open_url(&self, url: &str) {
        self.call_text(self.open_url, url);
    }

    fn share_text(&self, text: &str) {
        self.call_text(self.share_text, text);
    }

    fn clipboard_set(&self, text: &str) {
        self.call_text(self.clipboard_set, text);
    }

    fn clipboard_get(&self, out: &mut [u8]) -> i32 {
        self.call_read(self.clipboard_get, out)
    }

    fn language(&self, out: &mut [u8]) -> i32 {
        self.call_read(self.language, out)
    }

    fn vibrate(&self, ms: i64) {
        self.call_void(self.vibrate, &[Argument { long: ms }]);
    }

    fn sensors(&self, on: bool) {
        self.call_void(self.sensors, &[Argument { int: i32::from(on) }]);
    }

    fn release(&self) {
        self.call_void(self.release, &[]);
    }
}

/// # Safety
/// `env` is the calling thread's JNI environment and `buffer` a live direct
/// `ByteBuffer`.
unsafe fn address(env: Env, buffer: Object) -> *mut u8 {
    type Address = unsafe extern "system" fn(Env, Object) -> *mut u8;
    unsafe { jni!(env, 230, Address)(env, buffer) }
}

/// # Safety
/// As `address`, and the buffer has at least `length` bytes.
unsafe fn copied(env: Env, buffer: Object, length: i32) -> Vec<u8> {
    let length = usize::try_from(length).unwrap_or(0);
    // SAFETY: as the function's contract says; the borrow ends here.
    unsafe { slice::from_raw_parts(address(env, buffer), length) }.to_vec()
}

/// What `adb shell setprop` asks of a test build: `debug.agentica.profile`
/// (`profile.rs`) and `debug.agentica.fault` (`App::faults`).
#[cfg(all(any(feature = "profile", feature = "faults"), target_os = "android"))]
pub fn property(name: &std::ffi::CStr) -> String {
    use std::ffi::{CStr, c_int};
    unsafe extern "C" {
        fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
    }
    // PROP_VALUE_MAX, with the zero byte.
    let mut value = [0; 92];
    // SAFETY: the name ends in a zero byte, and the call writes a text of at
    // most PROP_VALUE_MAX bytes that ends in one, or nothing.
    unsafe {
        __system_property_get(name.as_ptr(), value.as_mut_ptr());
        CStr::from_ptr(value.as_ptr())
            .to_string_lossy()
            .into_owned()
    }
}

#[cfg(all(feature = "profile", not(target_os = "android")))]
pub fn property(_: &std::ffi::CStr) -> String {
    String::new()
}

#[cfg(target_os = "android")]
fn log(line: &str) {
    use std::ffi::{CString, c_int};
    #[link(name = "log")]
    unsafe extern "C" {
        fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
    }
    const INFO: c_int = 4;
    let Ok(line) = CString::new(line.replace('\0', "")) else {
        return;
    };
    // SAFETY: both strings end in a zero byte and outlive the call.
    unsafe {
        __android_log_write(INFO, c"agentica".as_ptr(), line.as_ptr());
    }
}

#[cfg(not(target_os = "android"))]
fn log(line: &str) {
    println!("{line}");
}

fn play(
    program: &[u8],
    net: JavaSockets,
    store: JavaStore,
    sound: JavaSound,
    pictures: JavaPictures,
    extras: JavaExtras,
) {
    let running = || {
        let sockets = Sockets::new(&SURFACE, net);
        run(
            program,
            &SURFACE,
            Some(&sockets),
            Some(&store as &dyn StoreOps),
            Some(&sound as &dyn SoundOps),
            Some(&pictures as &dyn Pictures),
            Some(&extras as &dyn PhoneOps),
            std::sync::Arc::new(log),
        )
    };
    let result = panic::catch_unwind(panic::AssertUnwindSafe(running))
        .unwrap_or_else(|_| Err("the VM panicked: please report it".into()));
    match result {
        Ok(()) => SURFACE.end(),
        Err(message) => {
            log(&message);
            SURFACE.wait_visible();
            SURFACE.fail(failure_frame(&message, SURFACE.full_size()));
        }
    }
}

/// 1 when the caller is to call `run`, 0 when a program runs already.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_begin(
    _: Env,
    _: Object,
    session: i64,
) -> u8 {
    let new = SURFACE.begin(session as u64);
    // A program that goes on in a new activity keeps its renderer, which gets
    // the new window.
    if new {
        micro_vulkan::reset();
    }
    new.into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_news(
    _: Env,
    _: Object,
    session: i64,
    id: i64,
) {
    SURFACE.net_news(session as u64, id as u64);
}

/// # Safety
/// Called by the JVM after `begin`, once; `program` is a direct buffer of at
/// least `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_run(
    env: Env,
    _: Object,
    program: Object,
    length: i32,
    net: Object,
    store: Object,
    sound: Object,
    pictures: Object,
    extras: Object,
) {
    panic::set_hook(Box::new(|info| log(&info.to_string())));
    // SAFETY: as the function's contract says.
    let program = unsafe { copied(env, program, length) };
    // SAFETY: net, store, sound, pictures and extras are local references
    // on this Java thread.
    play(
        &program,
        unsafe { JavaSockets::new(env, net) },
        unsafe { JavaStore::new(env, store) },
        unsafe { JavaSound::new(env, sound) },
        unsafe { JavaPictures::new(env, pictures) },
        unsafe { JavaExtras::new(env, extras) },
    );
}

/// Copies the next frame into `out` and returns its words, 0 when there is
/// none, or -1 when the program is over.
///
/// # Safety
/// Called by the JVM; `out` is a direct buffer of `MAX_WORDS` words.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_frame(
    env: Env,
    _: Object,
    out: Object,
) -> i32 {
    if micro_vulkan::active() && !micro_vulkan::alive() {
        // The render thread is gone; hand the screen back to Java.
        micro_vulkan::set_enabled(false);
    }
    let frame = match SURFACE.take_for_java(|| (micro_vulkan::active(), micro_vulkan::wanted())) {
        Taken::Frame(frame) => frame,
        Taken::Nothing => return 0,
        Taken::Ended => return -1,
    };
    let frame = &frame.words;
    let words = frame.len().min(MAX_WORDS);
    // SAFETY: both sides hold `words` words, and bytes need no alignment.
    unsafe {
        ptr::copy_nonoverlapping(frame.as_ptr().cast::<u8>(), address(env, out), words * 4);
    }
    words as i32
}

/// Copies the colors of an image of the frame on the screen into `out`;
/// `false` when that frame has none with this id and size.
///
/// # Safety
/// Called by the JVM; `out` is a direct buffer of at least `pixels` words.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_image(
    env: Env,
    _: Object,
    id: i32,
    out: Object,
    pixels: i32,
) -> u8 {
    let Some(image) = SURFACE.image(id as u32) else {
        return 0;
    };
    let from = &image.pixels;
    if usize::try_from(pixels) != Ok(from.len()) {
        return 0;
    }
    // SAFETY: both sides hold `pixels` words, and bytes need no alignment.
    unsafe {
        ptr::copy_nonoverlapping(
            from.as_ptr().cast::<u8>(),
            address(env, out),
            from.len() * 4,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_resize(
    _: Env,
    _: Object,
    width: f32,
    height: f32,
    full: f32,
) {
    SURFACE.resize(width, height, full);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_pause(_: Env, _: Object, paused: u8) {
    SURFACE.pause(paused != 0);
}

#[cfg(target_os = "android")]
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_fromSurface(env: Env, surface: Object) -> *mut c_void;
    fn ANativeWindow_release(window: *mut c_void);
}

/// The surface of a `SurfaceView`, owned.
#[cfg(target_os = "android")]
struct NativeWindow(*mut c_void);

#[cfg(target_os = "android")]
impl Drop for NativeWindow {
    fn drop(&mut self) {
        // SAFETY: the pointer is of `ANativeWindow_fromSurface`, not null, and
        // it is released once, here.
        unsafe { ANativeWindow_release(self.0) };
    }
}

// SAFETY: an `ANativeWindow` is a reference that any thread may use.
#[cfg(target_os = "android")]
unsafe impl Send for NativeWindow {}

// SAFETY: this holds the window until it drops.
#[cfg(target_os = "android")]
unsafe impl micro_vulkan::Window for NativeWindow {
    fn handle(&self) -> *mut c_void {
        self.0
    }
}

#[cfg(target_os = "android")]
const APP: micro_vulkan::App = micro_vulkan::App {
    log,
    pen,
    refused: micro_canvas::gpu::Refused::EndsFrame,
    #[cfg(feature = "faults")]
    faults: || property(c"debug.agentica.fault"),
};

/// The program goes on with Java, from its last frame.
#[cfg(target_os = "android")]
fn no_window() {
    if micro_vulkan::wanted() {
        micro_vulkan::set_enabled(false);
        SURFACE.show_again();
    }
}

/// # Safety
/// Called by the JVM with the SurfaceView's surface, its pixel size and a
/// `Letters`, of which the process keeps the first.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_gpuSurface(
    env: Env,
    _: Object,
    surface: Object,
    width: i32,
    height: i32,
    letters: Object,
) {
    #[cfg(target_os = "android")]
    {
        // SAFETY: as the function's contract says.
        LETTERS.get_or_init(|| unsafe { JavaLetters::new(env, letters) });
        // SAFETY: `surface` is the live Surface the JVM just handed over.
        // Ownership of the window moves to the renderer, which releases
        // it after its teardown; if it is never queued, it is released
        // unused as the handle drops.
        let window = unsafe { ANativeWindow_fromSurface(env, surface) };
        if window.is_null() {
            log("vulkan: Canvas fallback: no native window");
            no_window();
            return;
        }
        let queued = micro_vulkan::gpu_window(
            Box::new(NativeWindow(window)),
            width.max(0) as u32,
            height.max(0) as u32,
            &SURFACE,
            APP,
        );
        if !queued {
            no_window();
        }
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (env, surface, width, height, letters);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_gpuSize(
    _: Env,
    _: Object,
    width: i32,
    height: i32,
) {
    #[cfg(target_os = "android")]
    micro_vulkan::gpu_resize(width.max(0) as u32, height.max(0) as u32);
    #[cfg(not(target_os = "android"))]
    {
        let _ = (width, height);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_gpuGone(_: Env, _: Object) {
    #[cfg(target_os = "android")]
    {
        // The renderer owns the window and releases it after teardown,
        // even if the bounded ack wait here times out.
        SURFACE.vulkan_leaves();
        micro_vulkan::gpu_gone();
        SURFACE.vulkan_gone();
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_gpuActive(_: Env, _: Object) -> u8 {
    SURFACE.vulkan_in_front().into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_painting(_: Env, _: Object) -> u8 {
    SURFACE.painting().into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_painted(_: Env, _: Object) {
    SURFACE.painted();
}

/// `kind` is one of the constants of `Native.java`. For a touch, `pointer`
/// is the id Android gives the finger; for the other kinds it is unused
/// and `x` is how many for a backspace.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_event(
    _: Env,
    _: Object,
    kind: i32,
    pointer: i32,
    x: f32,
    y: f32,
) {
    SURFACE.push(match kind {
        0 => Event::Down(pointer, x, y),
        1 => Event::Move(pointer, x, y),
        2 => Event::Up(pointer, x, y),
        3 => Event::Back,
        4 => Event::Backspace(x as u32),
        _ => Event::Enter,
    });
}

// GPU surface lifecycle (the Vulkan renderer, `micro-vulkan`; `Native.java`
// has the same signatures). A SurfaceView under the shapes screen and the
// widgets gives its surface:
//   gpuSurface(surface, w, h, letters)  ANativeWindow_fromSurface; ownership
//     moves to the render thread, which releases it after teardown. On
//     a null window the Java painter stays the fallback.
//   gpuSize(w, h)     the SurfaceView's pixel size changed; rebuild the
//     swapchain there.
//   gpuGone()         bounded wait for the device to go idle and the
//     swapchain to be destroyed; the renderer then releases the window
//     itself, never this side on a timeout.
//   gpuActive()       whether the user has to see the surface: a frame of
//     Vulkan is there and no later one of Java. Asked once a refresh.
//   painting()        whether Vulkan waits for the view to show the frame that
//     Java just took: `painted()` says that it does.

/// # Safety
/// Called by the JVM; `text` is a direct buffer of at least `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_widget(
    env: Env,
    _: Object,
    tree: i32,
    number: i32,
    serial: i32,
    value: i32,
    text: Object,
    length: i32,
) {
    // SAFETY: as the function's contract says.
    let text = unsafe { copied(env, text, length) };
    SURFACE.push(Event::Widget(Widget {
        tree,
        number,
        serial,
        value,
        text: String::from_utf8_lossy(&text).into_owned(),
    }));
}

/// # Safety
/// Called by the JVM; `text` is a direct buffer of at least `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_text(
    env: Env,
    _: Object,
    text: Object,
    length: i32,
) {
    // SAFETY: as the function's contract says.
    let text = unsafe { copied(env, text, length) };
    if !SURFACE.push_text(&String::from_utf8_lossy(&text)) {
        log("the end of a long text was dropped");
    }
}

/// 1 when the program asks for the keyboard, 0 when it asks to hide it and
/// -1 when it has not asked since the last call.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_keyboard(_: Env, _: Object) -> i32 {
    SURFACE.keyboard_asked().map_or(-1, i32::from)
}

/// A sensor reading from `Extras.java`: `kind` 0 is the accelerometer, 1
/// the gyroscope, then the three axes as the phone gives them.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_sensor(
    _: Env,
    _: Object,
    kind: i32,
    x: f32,
    y: f32,
    z: f32,
) {
    SURFACE.push_sensor(kind, x, y, z);
}

/// The controllers that are connected now, from `Gamepads.java`.
///
/// # Safety
/// Called by the JVM; `devices` is a direct buffer of at least `count` numbers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_pads(
    env: Env,
    _: Object,
    devices: Object,
    count: i32,
) {
    // SAFETY: as the function's contract says.
    let bytes = unsafe { copied(env, devices, count.saturating_mul(4)) };
    let (numbers, _) = bytes.as_chunks();
    let devices: Vec<i32> = numbers.iter().map(|n| i32::from_ne_bytes(*n)).collect();
    SURFACE.pads(|pads| pads.connect(&devices));
}

/// Whether the key is a button of `Gamepad`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_padKey(
    _: Env,
    _: Object,
    device: i32,
    code: i32,
    down: u8,
    repeated: u8,
) -> u8 {
    SURFACE
        .pads(|pads| pads.key(device, code, down != 0, repeated != 0))
        .into()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_padMoved(
    _: Env,
    _: Object,
    device: i32,
    x: f32,
    y: f32,
    z: f32,
    rz: f32,
    rx: f32,
    ry: f32,
    left: f32,
    right: f32,
    brake: f32,
    gas: f32,
    hat_x: f32,
    hat_y: f32,
    has_triggers: u8,
    has_rx_ry: u8,
) {
    let axes = [x, y, z, rz, rx, ry, left, right, brake, gas, hat_x, hat_y];
    let has = Has {
        triggers: has_triggers != 0,
        rx_ry: has_rx_ry != 0,
    };
    SURFACE.pads(|pads| pads.moved(device, axes, has));
}

/// The window lost the focus, so Android tells it no more of what is down, or
/// the widgets gave way to shapes.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_padsLetGo(_: Env, _: Object) {
    SURFACE.pads(Pads::let_go);
}
