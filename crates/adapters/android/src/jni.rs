//! The native methods of `Native.java`. They take numbers and direct
//! buffers only. The VM thread is a Java thread, so it may call Java: only
//! `Native.width`, the width of a text, which no native library gives.

use std::ffi::{CStr, c_char, c_void};
use std::sync::Arc;
use std::{panic, ptr, slice};

use crate::canvas::MAX_WORDS;
use crate::run::{failure_frame, run};
use crate::surface::{Event, Surface, Taken, Widget};

static SURFACE: Surface = Surface::new();

/// Places in the JNI function table.
const EXCEPTION_CLEAR: usize = 17;
const GET_STATIC_METHOD_ID: usize = 113;
const CALL_STATIC_FLOAT_METHOD_A: usize = 137;
const EXCEPTION_CHECK: usize = 228;
const GET_DIRECT_BUFFER_ADDRESS: usize = 230;

type Env = *const *const *const c_void;
type Object = *mut c_void;

/// The JNI function at `$place` as the given type.
///
/// Safety: `$env` is the calling thread's JNI environment, and the JNI
/// specification gives that place that signature.
macro_rules! jni {
    ($env:expr, $place:expr, $function:ty) => {
        std::mem::transmute::<*const c_void, $function>(*(*$env).add($place))
    };
}

/// # Safety
/// `env` is the calling thread's JNI environment and `buffer` a live direct
/// `ByteBuffer`.
unsafe fn address(env: Env, buffer: Object) -> *mut u8 {
    type Function = unsafe extern "system" fn(Env, Object) -> *mut c_void;
    // SAFETY: as the function's contract says.
    unsafe { jni!(env, GET_DIRECT_BUFFER_ADDRESS, Function)(env, buffer).cast() }
}

type Clear = unsafe extern "system" fn(Env);

/// An argument of a call into Java.
#[repr(C)]
union Argument {
    int: i32,
    float: f32,
    whole: i64,
}

/// `Native.width`, for the thread and the call of `Native.run` it is made in.
struct Width {
    env: Env,
    class: Object,
    method: *mut c_void,
    text: *mut u8,
    room: usize,
}

impl Width {
    const NAME: &CStr = c"width";
    const SIGNATURE: &CStr = c"(IF)F";

    /// # Safety
    /// `env` is the calling thread's JNI environment, `class` is
    /// `Native.class` and `text` a direct buffer of `room` bytes; all of them
    /// outlive the value.
    unsafe fn new(env: Env, class: Object, text: Object, room: i32) -> Self {
        type Function =
            unsafe extern "system" fn(Env, Object, *const c_char, *const c_char) -> *mut c_void;
        // SAFETY: as the function's contract says; the names end in a zero. A
        // method that is not found leaves an exception, and no other call may
        // be made with it pending.
        let (method, text) = unsafe {
            let find = jni!(env, GET_STATIC_METHOD_ID, Function);
            let method = find(env, class, Self::NAME.as_ptr(), Self::SIGNATURE.as_ptr());
            if method.is_null() {
                jni!(env, EXCEPTION_CLEAR, Clear)(env);
            }
            (method, address(env, text))
        };
        Self {
            env,
            class,
            method,
            text,
            room: usize::try_from(room).unwrap_or(0),
        }
    }

    fn of(&self, size: f32, text: &str) -> Result<f32, &'static str> {
        type Call = unsafe extern "system" fn(Env, Object, *mut c_void, *const Argument) -> f32;
        type Check = unsafe extern "system" fn(Env) -> u8;
        let length = i32::try_from(text.len()).ok();
        let Some(int) = length.filter(|_| text.len() <= self.room) else {
            return Err("a text to measure has more than 64 KiB");
        };
        if self.method.is_null() {
            return Err("the app cannot measure text");
        }
        let mut arguments = [Argument { whole: 0 }, Argument { whole: 0 }];
        arguments[0].int = int;
        arguments[1].float = size;
        // SAFETY: `new` got the environment of this thread (a raw pointer, so
        // the value cannot leave it) and the method's signature; the text
        // fits the buffer, which only this thread uses.
        unsafe {
            ptr::copy_nonoverlapping(text.as_ptr(), self.text, text.len());
            let call = jni!(self.env, CALL_STATIC_FLOAT_METHOD_A, Call);
            let width = call(self.env, self.class, self.method, arguments.as_ptr());
            if jni!(self.env, EXCEPTION_CHECK, Check)(self.env) != 0 {
                jni!(self.env, EXCEPTION_CLEAR, Clear)(self.env);
                return Err("the app could not measure a text");
            }
            Ok(width)
        }
    }
}

/// # Safety
/// As `address`, and the buffer has at least `length` bytes.
unsafe fn copied(env: Env, buffer: Object, length: i32) -> Vec<u8> {
    let length = usize::try_from(length).unwrap_or(0);
    // SAFETY: as the function's contract says; the borrow ends here.
    unsafe { slice::from_raw_parts(address(env, buffer), length) }.to_vec()
}

#[cfg(target_os = "android")]
fn log(line: &str) {
    use std::ffi::{CString, c_char, c_int};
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
    eprintln!("{line}");
}

fn play(program: &[u8], width: &Width) {
    let measure = |size: f32, text: &str| width.of(size, text);
    let running = || run(program, &SURFACE, &measure, log);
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
pub extern "system" fn Java_com_agenticalang_micro_Native_begin(_: Env, _: Object) -> u8 {
    SURFACE.begin().into()
}

/// # Safety
/// Called by the JVM after `begin`, once; `program` is a direct buffer of at
/// least `length` bytes and `text` one of `room` bytes that no other thread
/// uses.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_run(
    env: Env,
    class: Object,
    program: Object,
    length: i32,
    text: Object,
    room: i32,
) {
    panic::set_hook(Box::new(|info| log(&info.to_string())));
    // SAFETY: as the function's contract says; a native method's arguments
    // are alive until it returns.
    let (program, width) = unsafe {
        (
            copied(env, program, length),
            Width::new(env, class, text, room),
        )
    };
    play(&program, &width);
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
    let frame = match SURFACE.take() {
        Taken::Frame(frame) => frame,
        Taken::Nothing => return 0,
        Taken::Ended => return -1,
    };
    let frame = Arc::as_ref(&frame);
    let words = frame.len().min(MAX_WORDS);
    // SAFETY: both sides hold `words` words, and bytes need no alignment.
    unsafe {
        ptr::copy_nonoverlapping(frame.as_ptr().cast::<u8>(), address(env, out), words * 4);
    }
    words as i32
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

/// `kind` is one of the constants of `Native.java`.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_agenticalang_micro_Native_event(
    _: Env,
    _: Object,
    kind: i32,
    x: f32,
    y: f32,
) {
    SURFACE.push(match kind {
        0 => Event::Down(x, y),
        1 => Event::Move(x, y),
        2 => Event::Up(x, y),
        3 => Event::Back,
        4 => Event::Backspace(x as u32),
        _ => Event::Enter,
    });
}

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
