//! The native methods of `Native.java`. They take numbers and direct
//! buffers only.

use std::ffi::c_void;
use std::{panic, ptr, slice};

use crate::canvas::MAX_WORDS;
use crate::run::{failure_frame, run};
use crate::surface::{Event, Surface, Taken, Widget};

static SURFACE: Surface = Surface::new();

type Env = *const *const *const c_void;
type Object = *mut c_void;

/// # Safety
/// `env` is the calling thread's JNI environment and `buffer` a live direct
/// `ByteBuffer`.
unsafe fn address(env: Env, buffer: Object) -> *mut u8 {
    type Function = unsafe extern "system" fn(Env, Object) -> *mut c_void;
    /// Its place in the JNI function table.
    const GET_DIRECT_BUFFER_ADDRESS: usize = 230;
    // SAFETY: as the function's contract says, and the JNI specification
    // gives that place that signature.
    unsafe {
        let function = *(*env).add(GET_DIRECT_BUFFER_ADDRESS);
        std::mem::transmute::<*const c_void, Function>(function)(env, buffer).cast()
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

fn play(program: &[u8]) {
    let running = || run(program, &SURFACE, log);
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
/// least `length` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn Java_com_agenticalang_micro_Native_run(
    env: Env,
    _: Object,
    program: Object,
    length: i32,
) {
    panic::set_hook(Box::new(|info| log(&info.to_string())));
    // SAFETY: as the function's contract says.
    let program = unsafe { copied(env, program, length) };
    play(&program);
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
