//! Trial: the calls from the app of iOS (`trial/ios/main.m`).

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::{panic, slice};

use crate::jni::log_line;
use crate::run::run;
use crate::surface::{Event, Surface, Taken};
use crate::vulkan;

static SURFACE: Surface = Surface::new();
/// Frames that Vulkan left, which nobody draws here.
static LEFT: AtomicU32 = AtomicU32::new(0);

/// # Safety
/// `layer` is a `CAMetalLayer` that lives as long as the process, and
/// `program` has `length` bytes. Called once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn micro_start(
    program: *const u8,
    length: usize,
    layer: *mut c_void,
    width: f32,
    height: f32,
    density: f32,
) {
    // SAFETY: as the contract says.
    let program = unsafe { slice::from_raw_parts(program, length) }.to_vec();
    panic::set_hook(Box::new(|info| log_line(&info.to_string())));
    SURFACE.begin(1);
    vulkan::reset();
    SURFACE.resize(width, height, height);
    let pixels = |points: f32| (points * density) as u32;
    let window = vulkan::NativeWindow(layer);
    let queued = vulkan::gpu_window(window, pixels(width), pixels(height), &SURFACE);
    log_line(&format!("ios: window queued {queued}"));
    std::thread::spawn(move || {
        let end = run(
            &program,
            &SURFACE,
            None,
            None,
            None,
            None,
            None,
            Arc::new(log_line),
        );
        log_line(&format!("ios: the program ended: {end:?}"));
        SURFACE.end();
    });
}

/// Once a refresh, on the main thread: what `Screen.java` does.
#[unsafe(no_mangle)]
pub extern "C" fn micro_tick() {
    if let Taken::Frame(_) = SURFACE.take_for_java(|| (vulkan::active(), vulkan::wanted())) {
        SURFACE.painted();
        let left = LEFT.fetch_add(1, Relaxed) + 1;
        if left.is_power_of_two() {
            log_line(&format!("ios: {left} frames not drawn by Vulkan"));
        }
    }
    SURFACE.vulkan_in_front();
}

#[unsafe(no_mangle)]
pub extern "C" fn micro_touch(kind: i32, id: i32, x: f32, y: f32) {
    SURFACE.push(match kind {
        0 => Event::Down(id, x, y),
        1 => Event::Move(id, x, y),
        _ => Event::Up(id, x, y),
    });
}
